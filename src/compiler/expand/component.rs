use crate::ast::{
    ChildrenDirective, ComponentBodyItem, ComponentDef, DistanceUnit, ElementNode, EnvBinding,
    Expr, Ident, LetBinding, LetValue, Literal, MemberAccessExpr, ParamDef, Symbol,
};
use crate::compiler::error::CompileError;
use crate::compiler::eval::eval_expr;
use crate::compiler::expand::aggregation::{
    get_agg_emitted_count, reset_agg_emitted_count, resolve_and_filter_component_aggregations,
};
use crate::compiler::expand::builtins::clip::default_inherited_clip_expr;
use crate::compiler::expand::builtins::pagination::{
    merge_pagination_specs, resolve_pagination_node_id, resolve_pagination_spec_from_node,
};
use crate::compiler::expand::builtins::{
    eval_or_defer_assert_directive, insert_default_spatial_aliases,
};
use crate::compiler::expand::children::{
    collect_consumer_children, count_consumer_children, expand_block_consumer_children,
    expand_caller_slot_envs, expand_span_consumer_children,
};
use crate::compiler::expand::context::{
    ConsumerChildEntry, ElementContext, EnvEntry, InstanceContext, LexicalBinding, ScopeContext,
    SelfTarget,
};
use crate::compiler::expand::expand_element;
use crate::compiler::expand::rewrite::{
    default_expr_for_state_with_enums, expr_has_scope_ref, extract_event_binding,
    populate_const_env_for_cond, resolve_forward_refs_in_range, resolve_forward_scope_refs,
    rewrite_expr, try_preresolve_expr_binding,
};
use crate::compiler::expand::schema::{ComponentSchema, PortMask};
use crate::compiler::expand::text_flow::{
    finalize_inline_box_component_ports, finalize_span_component_ports, is_non_flow_decl_name,
    is_non_layout_pagination_directive,
};
use crate::compiler::expand::typecheck::{
    coerce_typed_binding_expr, resolve_ident_or_member_to_literal,
    validate_and_coerce_component_param_types, validate_node_type_annotation,
};
use crate::compiler::expanded::{ExpandedDocument, NodeId};
use crate::compiler::text::{InlineBoxSpan, TextSpan};
use std::cell::RefCell;
use std::collections::HashMap;

/// Stateful orchestrator for expanding a single user-defined component instance.
struct ComponentExpander<'a> {
    ctx: &'a InstanceContext<'a>,
    instance: &'a ElementNode,
    comp_def: &'a ComponentDef,
    registry: &'a HashMap<String, Vec<ComponentDef>>,
    doc: &'a mut ExpandedDocument,
    lexical_scope: &'a RefCell<HashMap<Symbol, LexicalBinding>>,
    caller_env_scope: &'a HashMap<String, EnvEntry>,
    node_fonts: &'a mut HashMap<NodeId, NodeId>,

    schema: &'a ComponentSchema,
    templates: &'a super::schema::CompiledComponentTemplates,
    preverified_ports: PortMask,
    has_node_arg_on_value_param: bool,
    comp_scope_ports: std::borrow::Cow<'a, [String]>,
    is_single_text_context: bool,
    comp_ports: HashMap<String, Expr>,
    already_rewritten_ports: PortMask,
    default_self_handlers: HashMap<String, crate::component::EventHandlerBinding>,
    instantiated_children_ids: &'a RefCell<Vec<NodeId>>,
    num_consumer_children: usize,
    internal_scope_ports: std::borrow::Cow<'a, [String]>,

    consumer_child_entries: Vec<ConsumerChildEntry<'a>>,
    local_scope: RefCell<HashMap<Symbol, LexicalBinding>>,
    init_scope_len: usize,
    scope_mutated_in_body: bool,
    body_agg_count: u32,
    internal_body_env_scope: HashMap<String, EnvEntry>,
    children_env_scope: HashMap<String, EnvEntry>,
    children_env_scope_dirty: bool,
    caller_slot_envs_expanded: bool,
    all_children_ids: Vec<NodeId>,
    last_child_id: Option<NodeId>,
    start_node_idx: usize,
    start_local_bindings_idx: usize,
    span_full_text: Option<String>,
    span_text_spans: Vec<TextSpan>,
    span_inline_boxes: Vec<InlineBoxSpan>,
    span_inline_ports: Vec<(String, Expr)>,
    span_children_expanded: bool,
    body_pagination_node_id: Option<NodeId>,
    body_in_unbreakable_flow_container: Option<&'a str>,
}

impl<'a> ComponentExpander<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        ctx: &'a InstanceContext<'a>,
        instance: &'a ElementNode,
        comp_def: &'a ComponentDef,
        registry: &'a HashMap<String, Vec<ComponentDef>>,
        doc: &'a mut ExpandedDocument,
        lexical_scope: &'a RefCell<HashMap<Symbol, LexicalBinding>>,
        caller_env_scope: &'a HashMap<String, EnvEntry>,
        node_fonts: &'a mut HashMap<NodeId, NodeId>,
        instantiated_children_ids: &'a RefCell<Vec<NodeId>>,
    ) -> Result<Box<Self>, CompileError> {
        let schema = ComponentSchema::for_def(comp_def)?;
        schema.validate_caller_ports(comp_def, instance)?;
        let templates =
            schema.ensure_templates(comp_def, ctx.enums, registry, &ctx.top_level_scope.borrow());
        reset_agg_emitted_count(ctx.comp_node_id);
        let is_single_text_context = schema.is_single_text_context(comp_def, registry);
        if schema.is_span_def {
            doc.get_node_mut(ctx.comp_node_id).unwrap().is_span = true;
        }
        if schema.is_inline_box_def {
            doc.get_node_mut(ctx.comp_node_id).unwrap().is_inline_box = true;
        }
        doc.get_node_mut(ctx.comp_node_id).unwrap().port_types =
            std::sync::Arc::clone(&schema.static_port_types);

        let mut has_node_arg_on_value_param = false;
        if !templates.inlined_caller_exprs.is_empty() {
            let scope_ref = ctx.top_level_scope.borrow();
            for (sym, expected_span) in &templates.inlined_caller_exprs {
                let matches_expected = matches!(
                    scope_ref.get(sym),
                    Some(LexicalBinding::Expr(Expr::ExprDef(d))) if d.span == *expected_span
                );
                if !matches_expected {
                    has_node_arg_on_value_param = true;
                    break;
                }
            }
        }
        let preverified_ports = if has_node_arg_on_value_param {
            PortMask::default()
        } else {
            templates.preverified_template_mask.clone()
        };
        // Populate `state_vars` on the component node upfront so structural `\match`es in the body
        // can recognize component-local `\state` scrutinees and their declared types immediately.
        if !schema.state_var_types.is_empty() {
            if let Some(comp_node) = doc.get_node_mut(ctx.comp_node_id) {
                comp_node.state_vars = std::sync::Arc::clone(&schema.state_var_types);
            }
        }

        let comp_ports = HashMap::with_capacity(schema.port_table.len());
        let already_rewritten_ports = PortMask::default();

        let num_consumer_children = count_consumer_children(
            ctx,
            instance.content.as_ref(),
            schema.is_span_def || is_single_text_context,
            ctx.consumer_children.map_or(0, |c| {
                if schema.is_span_def || is_single_text_context {
                    c.len()
                } else {
                    c.iter()
                        .filter(|e| !is_non_layout_pagination_directive(e.elem.name.as_str()))
                        .count()
                }
            }),
            lexical_scope,
            caller_env_scope,
            doc,
            node_fonts,
            registry,
        );

        Ok(Box::new(Self {
            ctx,
            instance,
            comp_def,
            registry,
            doc,
            lexical_scope,
            caller_env_scope,
            node_fonts,
            schema,
            templates,
            preverified_ports,
            has_node_arg_on_value_param,
            comp_scope_ports: std::borrow::Cow::Borrowed(&schema.comp_scope_ports),
            is_single_text_context,
            comp_ports,
            already_rewritten_ports,
            default_self_handlers: HashMap::new(),
            instantiated_children_ids,
            num_consumer_children,
            internal_scope_ports: std::borrow::Cow::Borrowed(&schema.internal_scope_ports),
            consumer_child_entries: Vec::new(),
            local_scope: RefCell::new(HashMap::new()),
            init_scope_len: 0,
            scope_mutated_in_body: false,
            body_agg_count: 0,
            internal_body_env_scope: HashMap::new(),
            children_env_scope: HashMap::new(),
            children_env_scope_dirty: true,
            caller_slot_envs_expanded: false,
            all_children_ids: Vec::new(),
            last_child_id: None,
            start_node_idx: 0,
            start_local_bindings_idx: 0,
            span_full_text: None,
            span_text_spans: Vec::new(),
            span_inline_boxes: Vec::new(),
            span_inline_ports: Vec::new(),
            span_children_expanded: false,
            body_pagination_node_id: None,
            body_in_unbreakable_flow_container: ctx.in_unbreakable_flow_container,
        }))
    }

    fn pre_resolve_explicit_font_port(&mut self) {
        let Some(font_port) = self
            .instance
            .ports
            .iter()
            .find(|p| p.name.as_str() == "font")
        else {
            return;
        };
        if matches!(&font_port.expr, Expr::Node(_)) {
            return;
        }
        let empty_children: [NodeId; 0] = [];
        let caller_scope_borrow = self.lexical_scope.borrow();
        let caller_inst_borrow = self
            .ctx
            .enclosing_instantiated_children
            .map(|c| c.borrow());
        let caller_child_ids: &[NodeId] = match &caller_inst_borrow {
            Some(b) => b.as_slice(),
            None => &empty_children,
        };
        let caller_scope_ctx = ScopeContext::from_instance(
            self.ctx,
            &self.doc.nodes,
            &caller_scope_borrow,
            self.caller_env_scope,
            self.node_fonts,
            caller_child_ids,
        );
        if let Ok(Expr::Ident(id)) = rewrite_expr(&font_port.expr, &caller_scope_ctx) {
            if let Some(fid) = id.node_id() {
                self.node_fonts.insert(self.ctx.comp_node_id, fid);
                self.doc.get_node_mut(self.ctx.comp_node_id).unwrap().font = Some(fid);
            }
        }
    }

    fn expand_explicit_caller_ports(&mut self) -> Result<HashMap<String, Expr>, CompileError> {
        let ctx = self.ctx;
        let empty_children: [NodeId; 0] = [];
        let mut explicit_ports = HashMap::new();

        for port in &self.instance.ports {
            let name = port.name.as_str().to_string();
            let is_handler_param = self.schema.handler_param_names.contains(&name);
            let expr = match &port.expr {
                Expr::Node(inline_elem)
                    if !super::is_value_node_name(inline_elem.name.as_str()) =>
                {
                    let child_ctx = ElementContext {
                        parent_id: Some(ctx.comp_node_id),
                        parent_name: Some(self.comp_def.name.as_str()),
                        prev_sibling_id: ctx.prev_sibling_id,
                        has_next_sibling: false,
                        parent_ports: &self.comp_scope_ports,
                        lexical_scope: self.lexical_scope,
                        top_level_scope: ctx.top_level_scope,
                        env_scope: self.caller_env_scope,
                        enclosing_component_id: ctx.enclosing_component_id,
                        enclosing_num_children: ctx.enclosing_num_children,
                        enclosing_instantiated_children: ctx.enclosing_instantiated_children,
                        shadowed_ports: ctx.shadowed_ports,
                        is_let: false,
                        ambient_authored_ports: None,
                        enums: ctx.enums,
                        active_scope_id: ctx.active_scope_id,
                        consumer_children: None,
                        in_paged_flow: false,
                        in_page_template: ctx.in_page_template,
                        in_unbreakable_flow_container: ctx.in_unbreakable_flow_container,
                        enclosing_comp_ports: None,
                    };
                    let child_id = expand_element(
                        inline_elem,
                        &child_ctx,
                        self.registry,
                        self.doc,
                        self.node_fonts,
                    )?;
                    if name == "font" && inline_elem.name.as_str() == "Font" {
                        self.node_fonts.insert(ctx.comp_node_id, child_id);
                        self.doc.get_node_mut(ctx.comp_node_id).unwrap().font = Some(child_id);
                    }
                    Expr::Ident(Ident::from_node(child_id, inline_elem.span))
                }
                other => {
                    let caller_scope_borrow = self.lexical_scope.borrow();
                    let caller_inst_borrow =
                        ctx.enclosing_instantiated_children.map(|c| c.borrow());
                    let caller_child_ids: &[NodeId] = match &caller_inst_borrow {
                        Some(b) => b.as_slice(),
                        None => &empty_children,
                    };
                    let caller_scope_ctx = ScopeContext::from_instance(
                        ctx,
                        &self.doc.nodes,
                        &caller_scope_borrow,
                        self.caller_env_scope,
                        self.node_fonts,
                        caller_child_ids,
                    )
                    .as_event_port(name.starts_with("on_") || is_handler_param);
                    let param_ty = self
                        .comp_def
                        .params
                        .iter()
                        .find(|p| p.name.as_str() == name)
                        .and_then(|p| p.type_annotation.as_ref());
                    let pre = super::typecheck::pre_coerce_ast_for_type(other, param_ty);
                    rewrite_expr(&pre, &caller_scope_ctx)?
                }
            };
            explicit_ports.insert(name, expr);
        }

        Ok(explicit_ports)
    }

    fn resolve_param_default_expr(
        &mut self,
        param_name: &str,
        default_expr: &Expr,
    ) -> Result<Expr, CompileError> {
        let ctx = self.ctx;
        match default_expr {
            Expr::Node(inline_elem)
                if !super::is_value_node_name(inline_elem.name.as_str()) =>
            {
                let param_scope_storage;
                let effective_lex = if self.comp_ports.is_empty() {
                    ctx.top_level_scope
                } else {
                    let mut cloned = ctx.top_level_scope.borrow().clone();
                    for k in self.comp_ports.keys() {
                        cloned.insert(
                            Symbol::new(k),
                            LexicalBinding::Member {
                                node_id: ctx.comp_node_id,
                                member: Ident::new(k, inline_elem.span),
                                is_state: false,
                            },
                        );
                    }
                    param_scope_storage = RefCell::new(cloned);
                    &param_scope_storage
                };
                let child_ctx = ElementContext {
                    parent_id: Some(ctx.comp_node_id),
                    parent_name: Some(self.comp_def.name.as_str()),
                    prev_sibling_id: ctx.prev_sibling_id,
                    has_next_sibling: false,
                    parent_ports: &self.comp_scope_ports,
                    lexical_scope: effective_lex,
                    top_level_scope: ctx.top_level_scope,
                    env_scope: self.caller_env_scope,
                    enclosing_component_id: Some(ctx.comp_node_id),
                    enclosing_num_children: self.num_consumer_children,
                    enclosing_instantiated_children: Some(self.instantiated_children_ids),
                    shadowed_ports: Some(&self.schema.comp_shadowed_ports),
                    is_let: false,
                    ambient_authored_ports: None,
                    enums: ctx.enums,
                    active_scope_id: ctx.active_scope_id,
                    consumer_children: None,
                    in_paged_flow: false,
                    in_page_template: ctx.in_page_template,
                    in_unbreakable_flow_container: ctx.in_unbreakable_flow_container,
                    enclosing_comp_ports: Some(&self.comp_ports),
                };
                let child_id = expand_element(
                    inline_elem,
                    &child_ctx,
                    self.registry,
                    self.doc,
                    self.node_fonts,
                )?;
                if param_name == "font" && inline_elem.name.as_str() == "Font" {
                    self.node_fonts.insert(ctx.comp_node_id, child_id);
                    self.doc.get_node_mut(ctx.comp_node_id).unwrap().font = Some(child_id);
                }
                Ok(Expr::Ident(Ident::from_node(child_id, inline_elem.span)))
            }
            other => {
                let param_ty = self
                    .comp_def
                    .params
                    .iter()
                    .find(|p| p.name.as_str() == param_name)
                    .and_then(|p| p.type_annotation.as_ref());
                Ok(super::typecheck::pre_coerce_ast_for_type(other, param_ty).into_owned())
            }
        }
    }

    fn apply_inline_box_origin_defaults(&mut self, parent_is_text_or_span: bool) {
        let ctx = self.ctx;
        let span = self.instance.span;
        for (port_name, edge_name) in [("x", "left"), ("y", "top")] {
            if !self.comp_ports.contains_key(port_name)
                && !self.schema.declared_aliases.contains_key(port_name)
            {
                if !parent_is_text_or_span && self.schema.param_names.contains(port_name) {
                    continue;
                }
                let default_expr = if !parent_is_text_or_span {
                    if let Some(pid) = ctx.parent_id {
                        if !pid.is_window()
                            && (ctx.parent_ports.contains(&edge_name.to_string())
                                || ctx.parent_ports.contains(&port_name.to_string()))
                        {
                            let member = if ctx.parent_ports.contains(&edge_name.to_string()) {
                                edge_name
                            } else {
                                port_name
                            };
                            Expr::MemberAccess(MemberAccessExpr {
                                target: std::sync::Arc::new(Expr::Ident(Ident::from_node(pid, span))),
                                member: Ident::new(member, span),
                                span,
                            })
                        } else {
                            Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, span))
                        }
                    } else {
                        Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, span))
                    }
                } else {
                    Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, span))
                };
                self.already_rewritten_ports
                    .insert(&self.schema.port_table, port_name);
                self.comp_ports.insert(port_name.to_string(), default_expr);
            }
        }
    }

    fn record_resolved_component_font(&mut self) {
        let Some(font_expr) = self.comp_ports.get("font").cloned() else {
            return;
        };
        let empty_children: [NodeId; 0] = [];
        let resolved_font_expr = if let Expr::Ident(id) = &font_expr {
            if id.node_id().is_some() {
                Some(font_expr)
            } else {
                let top_scope_borrow = self.ctx.top_level_scope.borrow();
                let temp_ctx = ScopeContext::from_instance(
                    self.ctx,
                    &self.doc.nodes,
                    &top_scope_borrow,
                    self.caller_env_scope,
                    self.node_fonts,
                    &empty_children,
                )
                .with_children(&empty_children, self.num_consumer_children)
                .with_shadowed_ports(Some(&self.schema.comp_shadowed_ports))
                .with_self_target(SelfTarget::ComponentDirective(self.ctx.comp_node_id));
                rewrite_expr(&font_expr, &temp_ctx).ok()
            }
        } else {
            let top_scope_borrow = self.ctx.top_level_scope.borrow();
            let temp_ctx = ScopeContext::from_instance(
                self.ctx,
                &self.doc.nodes,
                &top_scope_borrow,
                self.caller_env_scope,
                self.node_fonts,
                &empty_children,
            )
            .with_children(&empty_children, self.num_consumer_children)
            .with_shadowed_ports(Some(&self.schema.comp_shadowed_ports))
            .with_self_target(SelfTarget::ComponentDirective(self.ctx.comp_node_id));
            rewrite_expr(&font_expr, &temp_ctx).ok()
        };
        if let Some(Expr::Ident(id)) = resolved_font_expr {
            if let Some(fid) = id.node_id() {
                self.comp_ports.insert("font".to_string(), Expr::Ident(id));
                self.node_fonts.insert(self.ctx.comp_node_id, fid);
                self.doc.get_node_mut(self.ctx.comp_node_id).unwrap().font = Some(fid);
            }
        }
    }

    /// Resolves caller arguments, environment bindings, and component parameter defaults (4-Tier Precedence).
    fn resolve_parameters(&mut self) -> Result<(), CompileError> {
        self.pre_resolve_explicit_font_port();
        let mut explicit_ports = self.expand_explicit_caller_ports()?;
        let comp_def = self.comp_def;

        // Resolve parameters according to 4-Tier Precedence
        for param in &comp_def.params {
            if param.name.as_str() == "parent" {
                return Err(CompileError::ReservedPort {
                    node: comp_def.name.as_str().to_string(),
                    port: "parent".to_string(),
                    span: param.name.span,
                });
            }
            let name = param.name.as_str().to_string();

            // Tier 4: Explicit caller argument
            if let Some(explicit_expr) = explicit_ports.remove(&name) {
                let explicit_expr =
                    coerce_typed_binding_expr(explicit_expr, param.type_annotation.as_ref());
                self.already_rewritten_ports
                    .insert(&self.schema.port_table, &name);
                self.preverified_ports
                    .remove(&self.schema.port_table, &name);
                if let Expr::Ident(id) = &explicit_expr {
                    if id.node_id().is_some()
                        && self.schema.template_self_ports.contains(&param.name.name)
                    {
                        self.has_node_arg_on_value_param = true;
                    }
                }
                self.comp_ports.insert(name, explicit_expr);
            }
            // Tier 2: Lexical Environment (caller_env_scope) - only for env parameters
            else if param.is_env {
                if let Some(EnvEntry::Bound(env_expr)) = self.caller_env_scope.get(&name) {
                    if super::rewrite::has_any_pending_fwd_refs()
                        && super::rewrite::expr_has_unresolved_ident(env_expr)
                    {
                        super::rewrite::record_pending_fwd_node(self.ctx.comp_node_id);
                    }
                    let env_expr = coerce_typed_binding_expr(
                        env_expr.clone(),
                        param.type_annotation.as_ref(),
                    );
                    self.already_rewritten_ports
                        .insert(&self.schema.port_table, &name);
                    self.preverified_ports
                        .remove(&self.schema.port_table, &name);
                    if let Expr::Ident(id) = &env_expr {
                        if id.node_id().is_some()
                            && self.schema.template_self_ports.contains(&param.name.name)
                        {
                            self.has_node_arg_on_value_param = true;
                        }
                    }
                    self.comp_ports.insert(name, env_expr);
                } else if let Some(default_expr) = &param.default_edge {
                    self.resolve_and_insert_param_default(param, name, default_expr)?;
                }
            }
            // Tier 1: Component Signature Default (for non-env parameters)
            else if let Some(default_expr) = &param.default_edge {
                self.resolve_and_insert_param_default(param, name, default_expr)?;
            }
        }

        let parent_is_text_or_span = self
            .ctx
            .parent_id
            .and_then(|pid| self.doc.get_node(pid))
            .is_some_and(|p| p.name == "Text" || p.is_span);
        for (name, expr) in explicit_ports {
            if name != "clip" && name != "pagination" && !name.starts_with("on_") {
                let port_span = self
                    .instance
                    .ports
                    .iter()
                    .find(|p| p.name.as_str() == name)
                    .map(|p| p.name.span)
                    .unwrap_or(self.instance.span);
                return Err(CompileError::Custom {
                    message: format!(
                        "Node '{}' does not accept property '{}'",
                        comp_def.name.as_str(),
                        name
                    ),
                    span: port_span,
                });
            }
            if !self.comp_scope_ports.contains(&name) {
                self.comp_scope_ports.to_mut().push(name.clone());
            }
            self.already_rewritten_ports
                .insert(&self.schema.port_table, &name);
            self.preverified_ports
                .remove(&self.schema.port_table, &name);
            self.comp_ports.insert(name, expr);
        }

        if self.schema.is_inline_box_def {
            self.apply_inline_box_origin_defaults(parent_is_text_or_span);
        }

        if matches!(self.comp_scope_ports, std::borrow::Cow::Owned(_)) {
            let has_port_or_alias = |k: &str| {
                self.comp_ports.contains_key(k)
                    || self.schema.declared_aliases.contains_key(k)
                    || self.schema.declared_lets.contains_key(k)
                    || self.schema.declared_states.contains_key(k)
                    || self.schema.declared_envs.contains_key(k)
            };
            if has_port_or_alias("x") && !self.comp_scope_ports.iter().any(|p| p == "left") {
                self.comp_scope_ports.to_mut().push("left".to_string());
            }
            if has_port_or_alias("y") && !self.comp_scope_ports.iter().any(|p| p == "top") {
                self.comp_scope_ports.to_mut().push("top".to_string());
            }
            if (has_port_or_alias("x") || has_port_or_alias("left"))
                && has_port_or_alias("width")
                && !self.comp_scope_ports.iter().any(|p| p == "right")
            {
                self.comp_scope_ports.to_mut().push("right".to_string());
            }
            if (has_port_or_alias("y") || has_port_or_alias("top"))
                && has_port_or_alias("height")
                && !self.comp_scope_ports.iter().any(|p| p == "bottom")
            {
                self.comp_scope_ports.to_mut().push("bottom".to_string());
            }
        }

        self.record_resolved_component_font();

        // Default clip port if not explicitly declared
        if !self.comp_ports.contains_key("clip") {
            let default_clip = default_inherited_clip_expr(
                self.ctx.comp_node_id,
                self.ctx.parent_id,
                self.caller_env_scope,
                self.instance.span,
            );
            self.already_rewritten_ports
                .insert(&self.schema.port_table, "clip");
            self.comp_ports.insert("clip".to_string(), default_clip);
        }

        // Validate that all required parameters (parameters without defaults) have been supplied
        for req_name in self.schema.overload_params.iter() {
            if !self.comp_ports.contains_key(req_name) {
                return Err(CompileError::MissingPort {
                    node: comp_def.name.as_str().to_string(),
                    port: req_name.clone(),
                    span: self.instance.span,
                });
            }
        }

        if let std::borrow::Cow::Owned(ref scope_ports) = self.comp_scope_ports {
            let mut internal = scope_ports.clone();
            for let_name in self.schema.declared_lets.keys() {
                if !internal.contains(let_name) {
                    internal.push(let_name.clone());
                }
            }
            self.internal_scope_ports = std::borrow::Cow::Owned(internal);
        }

        self.body_in_unbreakable_flow_container = if self.ctx.in_paged_flow
            && !compute_initial_component_breakable(&self.comp_ports, comp_def, self.doc)
        {
            Some(comp_def.name.as_str())
        } else {
            self.ctx.in_unbreakable_flow_container
        };

        self.instantiate_pre_body_templates();

        Ok(())
    }

    fn resolve_and_insert_param_default(
        &mut self,
        param: &ParamDef,
        name: String,
        default_expr: &Expr,
    ) -> Result<(), CompileError> {
        match self.templates.param_defaults.get(&param.name.name) {
            Some(super::schema::CompiledParamDefault::Constant { expr }) => {
                self.already_rewritten_ports
                    .insert(&self.schema.port_table, &name);
                self.comp_ports.insert(name, expr.clone());
                Ok(())
            }
            Some(super::schema::CompiledParamDefault::Template(tmpl)) => {
                if !self.has_node_arg_on_value_param {
                    if let Some(slot) = tmpl.slot {
                        self.already_rewritten_ports.insert_slot(slot);
                    } else {
                        self.already_rewritten_ports
                            .insert(&self.schema.port_table, &name);
                    }
                    self.comp_ports.insert(name, tmpl.expr.clone());
                } else {
                    self.comp_ports.insert(name, default_expr.clone());
                }
                Ok(())
            }
            None => {
                self.preverified_ports
                    .remove(&self.schema.port_table, &name);
                let resolved = self.resolve_param_default_expr(&name, default_expr)?;
                if matches!(
                    default_expr,
                    Expr::Node(elem) if !super::is_value_node_name(elem.name.as_str())
                ) {
                    self.already_rewritten_ports
                        .insert(&self.schema.port_table, &name);
                }
                self.comp_ports.insert(name, resolved);
                Ok(())
            }
        }
    }

    fn instantiate_pre_body_templates(&mut self) {
        let port_table = &self.schema.port_table;

        // 1. If a later parameter received a node argument on a value parameter, revert any
        // earlier parameter default templates that were inserted before `has_node_arg_on_value_param` was set.
        if self.has_node_arg_on_value_param {
            self.preverified_ports = PortMask::default();
            for param in &self.comp_def.params {
                if let (
                    Some(default_expr),
                    Some(super::schema::CompiledParamDefault::Template(tmpl)),
                ) = (
                    &param.default_edge,
                    self.templates.param_defaults.get(&param.name.name),
                ) {
                    let used_default = !self
                        .instance
                        .ports
                        .iter()
                        .any(|p| p.name.name == param.name.name)
                        && !(param.is_env
                            && matches!(
                                self.caller_env_scope.get(param.name.as_str()),
                                Some(EnvEntry::Bound(_))
                            ));
                    if used_default {
                        self.already_rewritten_ports.remove(port_table, &tmpl.name);
                        self.comp_ports
                            .insert(tmpl.name.clone(), default_expr.clone());
                    }
                }
            }
        }

        // 2. State templates & fallback state expressions
        if !self.has_node_arg_on_value_param {
            for tmpl in &self.templates.state_templates {
                if let Some(slot) = tmpl.slot {
                    self.already_rewritten_ports.insert_slot(slot);
                } else {
                    self.already_rewritten_ports.insert(port_table, &tmpl.name);
                }
                self.comp_ports.insert(tmpl.name.clone(), tmpl.expr.clone());
            }
        }
        if self.templates.state_templates.len() < self.schema.declared_states.len()
            || self.has_node_arg_on_value_param
        {
            for (state_name, s) in &self.schema.declared_states {
                if !self.comp_ports.contains_key(state_name) {
                    let default_expr = default_expr_for_state_with_enums(s, self.ctx.enums);
                    self.comp_ports.insert(state_name.clone(), default_expr);
                }
            }
        }

        // 3. Topologically ordered let templates & fallback let expressions
        if !self.has_node_arg_on_value_param {
            for tmpl in &self.templates.let_templates {
                if let Some(slot) = tmpl.slot {
                    self.already_rewritten_ports.insert_slot(slot);
                } else {
                    self.already_rewritten_ports.insert(port_table, &tmpl.name);
                }
                self.comp_ports.insert(tmpl.name.clone(), tmpl.expr.clone());
            }
        }
        if self.templates.let_templates.len() < self.schema.declared_lets.len()
            || self.has_node_arg_on_value_param
        {
            for (let_name, l) in &self.schema.declared_lets {
                if !self.schema.comp_shadowed_ports.contains(let_name)
                    && !self.comp_ports.contains_key(let_name)
                {
                    if let Some(LetValue::Expr(raw_expr)) = &l.value {
                        self.comp_ports.insert(let_name.clone(), raw_expr.clone());
                    }
                }
            }
        }

        // 4. Fallback env expressions (env_templates are instantiated in rewrite_and_alias_ports)
        if self.templates.env_templates.len() < self.schema.declared_envs.len()
            || self.has_node_arg_on_value_param
        {
            for (env_name, e) in &self.schema.declared_envs {
                if !self.schema.comp_shadowed_ports.contains(env_name)
                    && !self
                        .templates
                        .env_templates
                        .iter()
                        .any(|t| t.name == *env_name)
                {
                    if let Some(raw_expr) = &e.value {
                        if !matches!(
                            raw_expr,
                            Expr::Node(elem) if !super::is_value_node_name(elem.name.as_str())
                        ) {
                            self.comp_ports.insert(env_name.clone(), raw_expr.clone());
                        }
                    }
                }
            }
        }
    }

    /// Collects and normalizes consumer children passed to this component instance.
    fn collect_consumer_children(&mut self) -> Result<(), CompileError> {
        self.consumer_child_entries = collect_consumer_children(
            self.ctx,
            self.instance,
            self.comp_def,
            &self.comp_scope_ports,
            self.schema.is_span_def,
            self.is_single_text_context,
            self.lexical_scope,
            self.caller_env_scope,
            self.instantiated_children_ids,
            self.registry,
            self.doc,
            self.node_fonts,
        )?;
        debug_assert_eq!(
            self.num_consumer_children,
            if self.schema.is_span_def || self.is_single_text_context {
                self.consumer_child_entries.len()
            } else {
                self.consumer_child_entries
                    .iter()
                    .filter(|e| !is_non_layout_pagination_directive(e.elem.name.as_str()))
                    .count()
            }
        );
        Ok(())
    }

    fn init_local_lexical_scope(
        &mut self,
    ) -> Result<HashMap<Symbol, LexicalBinding>, CompileError> {
        let ctx = self.ctx;
        let instance = self.instance;
        let comp_def = self.comp_def;
        let empty_children: [NodeId; 0] = [];

        let mut local_scope: HashMap<Symbol, LexicalBinding> =
            ctx.top_level_scope.borrow().clone();
        local_scope.reserve(
            self.comp_scope_ports.len() + self.schema.all_lets.len() + self.schema.all_envs.len(),
        );
        let mut populated_mask = PortMask::default();
        for param in &comp_def.params {
            let name = param.name.as_str();
            let name_sym = param.name.name;
            populated_mask.insert(&self.schema.port_table, name);
            let is_handler_param = self.schema.handler_param_names.contains(name);
            let is_expr_param = self.schema.expr_param_names.contains(name)
                || matches!(self.comp_ports.get(name), Some(Expr::ExprDef(_)));
            if name.starts_with("on_") || is_handler_param || is_expr_param {
                continue;
            }
            if let Some(Expr::Ident(id)) = self.comp_ports.get(name) {
                if let Some(node_id) = id.node_id() {
                    local_scope.insert(name_sym, LexicalBinding::Node(node_id));
                    continue;
                }
            }
            local_scope.insert(
                name_sym,
                LexicalBinding::Member {
                    node_id: ctx.comp_node_id,
                    member: param.name,
                    is_state: false,
                },
            );
        }
        for (let_name, let_binding) in &self.schema.declared_lets {
            if !self.schema.comp_shadowed_ports.contains(let_name) {
                populated_mask.insert(&self.schema.port_table, let_name);
                local_scope.insert(
                    let_binding.name.name,
                    LexicalBinding::Member {
                        node_id: ctx.comp_node_id,
                        member: let_binding.name,
                        is_state: false,
                    },
                );
            }
        }
        for port_name in self.comp_scope_ports.iter() {
            if !populated_mask.contains(&self.schema.port_table, port_name) {
                let port_sym = Symbol::new(port_name);
                let is_state = self.schema.declared_state_names.contains(port_name);
                local_scope.insert(
                    port_sym,
                    LexicalBinding::Member {
                        node_id: ctx.comp_node_id,
                        member: Ident::from_symbol(port_sym, instance.span),
                        is_state,
                    },
                );
            }
        }
        for param in &comp_def.params {
            let name = param.name.as_str();
            let name_sym = param.name.name;
            let is_handler_param = self.schema.handler_param_names.contains(name);
            if name.starts_with("on_") || is_handler_param {
                if let Some(expr) = self.comp_ports.get(name).cloned() {
                    let event_default_ctx = ScopeContext::from_instance(
                        ctx,
                        &self.doc.nodes,
                        &local_scope,
                        self.caller_env_scope,
                        self.node_fonts,
                        &empty_children,
                    )
                    .with_children(&empty_children, self.num_consumer_children)
                    .with_shadowed_ports(None)
                    .with_enclosing_component(Some(ctx.comp_node_id))
                    .with_self_target(SelfTarget::ComponentDirective(ctx.comp_node_id))
                    .with_comp_state(
                        Some(&self.comp_ports),
                        Some(&self.schema.declared_state_names),
                    )
                    .as_event_port(true);
                    if !self
                        .already_rewritten_ports
                        .contains(&self.schema.port_table, name)
                    {
                        let rewritten = rewrite_expr(&expr, &event_default_ctx)?;
                        self.already_rewritten_ports
                            .insert(&self.schema.port_table, name);
                        self.comp_ports.insert(name.to_string(), rewritten.clone());
                        local_scope.insert(name_sym, LexicalBinding::Expr(rewritten));
                    } else {
                        if let Some(default_expr) = &param.default_edge {
                            if let Ok(rewritten_default) =
                                rewrite_expr(default_expr, &event_default_ctx)
                            {
                                if let Some(default_binding) =
                                    extract_event_binding(name, &rewritten_default)
                                {
                                    if default_binding.target
                                        == crate::component::EventHandlerTarget::Component(
                                            ctx.comp_node_id,
                                        )
                                    {
                                        self.default_self_handlers
                                            .insert(name.to_string(), default_binding);
                                    }
                                }
                            }
                        }
                        local_scope.insert(name_sym, LexicalBinding::Expr(expr));
                    }
                }
            } else if self.schema.expr_param_names.contains(name)
                || matches!(self.comp_ports.get(name), Some(Expr::ExprDef(_)))
            {
                if let Some(expr) = self.comp_ports.get(name).cloned() {
                    if !self
                        .already_rewritten_ports
                        .contains(&self.schema.port_table, name)
                    {
                        let expr_default_ctx = ScopeContext::from_instance(
                            ctx,
                            &self.doc.nodes,
                            &local_scope,
                            self.caller_env_scope,
                            self.node_fonts,
                            &empty_children,
                        )
                        .with_children(&empty_children, self.num_consumer_children)
                        .with_shadowed_ports(None)
                        .with_enclosing_component(Some(ctx.comp_node_id))
                        .with_self_target(SelfTarget::ComponentDirective(ctx.comp_node_id))
                        .with_comp_state(
                            Some(&self.comp_ports),
                            Some(&self.schema.declared_state_names),
                        );
                        let rewritten = rewrite_expr(&expr, &expr_default_ctx)?;
                        self.already_rewritten_ports
                            .insert(&self.schema.port_table, name);
                        self.comp_ports.insert(name.to_string(), rewritten.clone());
                        if matches!(rewritten, Expr::ExprDef(_)) {
                            self.doc
                                .get_node_mut(ctx.comp_node_id)
                                .unwrap()
                                .ports
                                .insert(name.to_string(), rewritten.clone());
                        }
                        local_scope.insert(name_sym, LexicalBinding::Expr(rewritten));
                    } else {
                        if matches!(expr, Expr::ExprDef(_)) {
                            self.doc
                                .get_node_mut(ctx.comp_node_id)
                                .unwrap()
                                .ports
                                .insert(name.to_string(), expr.clone());
                        }
                        local_scope.insert(name_sym, LexicalBinding::Expr(expr));
                    }
                }
            }
        }
        Ok(local_scope)
    }

    fn resolve_env_param_bound_expr(&self, param: &ParamDef) -> Expr {
        let span = self.instance.span;
        let comp_node_id = self.ctx.comp_node_id;
        if param.name.name == Symbol::FONT {
            if let Some(&fid) = self.node_fonts.get(&comp_node_id) {
                return Expr::Ident(Ident::from_node(fid, span));
            }
        } else if let Some(Expr::Ident(id)) = self.comp_ports.get(param.name.as_str()) {
            if id.node_id().is_some() {
                return Expr::Ident(*id);
            }
        }
        Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(Expr::Ident(Ident::from_node(comp_node_id, span))),
            member: param.name,
            span,
        })
    }

    /// Initializes the component's local lexical scope, internal body environment scope,
    /// and children environment scope, then runs fixed-point pre-resolution on `\let` and `\env` expressions.
    fn init_scopes_and_preresolve(&mut self) -> Result<(), CompileError> {
        let ctx = self.ctx;
        let instance = self.instance;
        let comp_def = self.comp_def;
        let empty_children: [NodeId; 0] = [];

        let mut local_scope = self.init_local_lexical_scope()?;

        let self_clip_entry = EnvEntry::Bound(Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(Expr::Ident(Ident::from_node(
                ctx.comp_node_id,
                instance.span,
            ))),
            member: Ident::new("clip", instance.span),
            span: instance.span,
        }));

        let mut internal_body_env_scope: HashMap<String, EnvEntry> = HashMap::new();
        internal_body_env_scope.insert("clip".to_string(), self_clip_entry.clone());

        let mut children_env_scope = self.caller_env_scope.clone();
        children_env_scope.insert("clip".to_string(), self_clip_entry);

        for param in &comp_def.params {
            if param.is_env {
                let bound_entry = EnvEntry::Bound(self.resolve_env_param_bound_expr(param));
                internal_body_env_scope
                    .insert(param.name.as_str().to_string(), bound_entry.clone());
                children_env_scope.insert(param.name.as_str().to_string(), bound_entry);
            }
        }
        if self.schema.is_inline_box_def {
            for inherited_env in ["font", "text_bounds"] {
                if !internal_body_env_scope.contains_key(inherited_env) {
                    if let Some(entry) = self.caller_env_scope.get(inherited_env) {
                        internal_body_env_scope.insert(inherited_env.to_string(), entry.clone());
                    }
                }
            }
        }

        // Pre-register uninitialized let and env in component body
        for l in &self.schema.all_lets {
            let is_env_param_shadow = self.schema.env_param_names.contains(l.name.as_str());
            if l.value.is_none() || is_env_param_shadow {
                children_env_scope.insert(l.name.as_str().to_string(), EnvEntry::Tombstone);
                internal_body_env_scope.insert(l.name.as_str().to_string(), EnvEntry::Tombstone);
            }
            if l.value.is_none() {
                local_scope.insert(l.name.name, LexicalBinding::Uninitialized);
            }
        }
        for e in &self.schema.all_envs {
            if e.value.is_none() {
                local_scope.insert(e.name.name, LexicalBinding::Uninitialized);
                children_env_scope.insert(e.name.as_str().to_string(), EnvEntry::Tombstone);
                internal_body_env_scope
                    .insert(e.name.as_str().to_string(), EnvEntry::Tombstone);
            }
        }

        // Pre-resolve let and env expressions in component body so their declaration order does not matter
        if !self.schema.shadowed_expr_lets.is_empty() || !self.schema.all_envs.is_empty() {
            let max_passes = if self.schema.has_interdependent_lets_or_envs {
                20
            } else {
                1
            };
            let mut changed = true;
            let mut passes = 0;
            while changed && passes < max_passes {
                changed = false;
                passes += 1;
                for let_binding in &self.schema.shadowed_expr_lets {
                    if let Some(LetValue::Expr(raw_expr)) = &let_binding.value {
                        let is_event_let = let_binding.name.as_str().starts_with("on_")
                            || let_binding
                                .type_annotation
                                .as_ref()
                                .is_some_and(|t| t.name.name == Symbol::TYPE_HANDLER);
                        let rewritten_res = {
                            let scope_ctx = ScopeContext::from_instance(
                                ctx,
                                &self.doc.nodes,
                                &local_scope,
                                &internal_body_env_scope,
                                self.node_fonts,
                                &empty_children,
                            )
                            .with_children(&empty_children, self.num_consumer_children)
                            .with_shadowed_ports(Some(&self.schema.comp_shadowed_ports))
                            .with_enclosing_component(Some(ctx.comp_node_id))
                            .with_self_target(SelfTarget::ComponentDirective(ctx.comp_node_id))
                            .with_comp_state(
                                Some(&self.comp_ports),
                                Some(&self.schema.declared_state_names),
                            )
                            .as_event_port(is_event_let);
                            rewrite_expr(raw_expr, &scope_ctx)
                        };
                        if let Some(rewritten) = try_preresolve_expr_binding(
                            &mut local_scope,
                            let_binding.name.name,
                            rewritten_res,
                            let_binding.type_annotation.as_ref(),
                        ) {
                            if !self
                                .schema
                                .comp_shadowed_ports
                                .contains(let_binding.name.as_str())
                                && matches!(rewritten, Expr::ExprDef(_))
                            {
                                self.doc
                                    .get_node_mut(ctx.comp_node_id)
                                    .unwrap()
                                    .ports
                                    .insert(
                                        let_binding.name.as_str().to_string(),
                                        rewritten.clone(),
                                    );
                                self.comp_ports
                                    .insert(let_binding.name.as_str().to_string(), rewritten);
                                self.already_rewritten_ports
                                    .insert(&self.schema.port_table, let_binding.name.as_str());
                            }
                            changed = true;
                        }
                    }
                }
                for env_binding in &self.schema.all_envs {
                    if env_binding.value.is_none() {
                        local_scope.insert(
                            env_binding.name.name,
                            LexicalBinding::Uninitialized,
                        );
                    } else if let Some(raw_expr) = &env_binding.value {
                        if !matches!(
                            raw_expr,
                            Expr::Node(elem) if !super::is_value_node_name(elem.name.as_str())
                        ) {
                            let rewritten_res = {
                                let scope_ctx = ScopeContext::from_instance(
                                    ctx,
                                    &self.doc.nodes,
                                    &local_scope,
                                    &internal_body_env_scope,
                                    self.node_fonts,
                                    &empty_children,
                                )
                                .with_children(&empty_children, self.num_consumer_children)
                                .with_shadowed_ports(Some(&self.schema.comp_shadowed_ports))
                                .with_enclosing_component(Some(ctx.comp_node_id))
                                .with_self_target(SelfTarget::ComponentDirective(ctx.comp_node_id));
                                rewrite_expr(raw_expr, &scope_ctx)
                            };
                            if try_preresolve_expr_binding(
                                &mut local_scope,
                                env_binding.name.name,
                                rewritten_res,
                                env_binding.type_annotation.as_ref(),
                            )
                            .is_some()
                            {
                                changed = true;
                            }
                        }
                    }
                }
            }
        }

        self.init_scope_len = local_scope.len();
        self.local_scope = RefCell::new(local_scope);
        self.internal_body_env_scope = internal_body_env_scope;
        self.children_env_scope = children_env_scope;
        self.children_env_scope_dirty = true;
        Ok(())
    }

    fn ensure_caller_slot_envs_expanded(&mut self) -> Result<(), CompileError> {
        if self.caller_slot_envs_expanded {
            return Ok(());
        }
        self.caller_slot_envs_expanded = true;
        let has_slot_let_or_env = self.instance.content.as_ref().is_some_and(|slot| {
            slot.items
                .iter()
                .any(|it| matches!(it, crate::ast::ContentItem::Let(_) | crate::ast::ContentItem::Env(_)))
        });
        if !has_slot_let_or_env {
            return Ok(());
        }
        let body_ctx = InstanceContext {
            comp_node_id: self.ctx.comp_node_id,
            parent_id: self.ctx.parent_id,
            parent_name: self.ctx.parent_name,
            prev_sibling_id: self.ctx.prev_sibling_id,
            has_next_sibling: self.ctx.has_next_sibling,
            parent_ports: self.ctx.parent_ports,
            top_level_scope: self.ctx.top_level_scope,
            ambient_authored_ports: self.ctx.ambient_authored_ports,
            enclosing_component_id: self.ctx.enclosing_component_id,
            enclosing_num_children: self.ctx.enclosing_num_children,
            enclosing_instantiated_children: self.ctx.enclosing_instantiated_children,
            shadowed_ports: self.ctx.shadowed_ports,
            enums: self.ctx.enums,
            active_scope_id: self.ctx.active_scope_id,
            consumer_children: self.ctx.consumer_children,
            in_page_template: self.ctx.in_page_template,
            in_paged_flow: self.ctx.in_paged_flow,
            in_unbreakable_flow_container: self.body_in_unbreakable_flow_container,
        };
        expand_caller_slot_envs(
            &body_ctx,
            self.instance,
            self.comp_def,
            &self.comp_scope_ports,
            self.lexical_scope,
            &mut self.children_env_scope,
            self.registry,
            self.doc,
            self.node_fonts,
            &mut self.all_children_ids,
        )?;
        self.children_env_scope_dirty = true;
        Ok(())
    }

    fn sync_consumer_children_env_scope(&mut self) -> Result<(), CompileError> {
        self.ensure_caller_slot_envs_expanded()?;
        if !self.children_env_scope_dirty || self.consumer_child_entries.is_empty() {
            return Ok(());
        }
        self.children_env_scope_dirty = false;
        for entry in &mut self.consumer_child_entries {
            for (k, v) in &self.children_env_scope {
                entry.caller_env_scope.insert(k.clone(), v.clone());
            }
        }
        Ok(())
    }

    fn expand_body_let(&mut self, let_binding: &LetBinding) -> Result<(), CompileError> {
        let ctx = self.ctx;
        let comp_def = self.comp_def;
        let is_env_param_shadow = self
            .schema
            .env_param_names
            .contains(let_binding.name.as_str());

        if let_binding.value.is_none() || is_env_param_shadow {
            // Shield/Swallower pattern or Firewall Tombstone
            self.children_env_scope
                .insert(let_binding.name.as_str().to_string(), EnvEntry::Tombstone);
            self.children_env_scope_dirty = true;
            self.internal_body_env_scope
                .insert(let_binding.name.as_str().to_string(), EnvEntry::Tombstone);
        }

        if let Some(LetValue::Node(elem)) = &let_binding.value {
            validate_node_type_annotation(
                elem.name.as_str(),
                elem.span,
                let_binding.type_annotation.as_ref(),
                ctx.enums,
                self.registry,
            )?;
            let node_id = NodeId(self.doc.nodes.len());
            self.local_scope.borrow_mut().insert(
                let_binding.name.name,
                LexicalBinding::Node(node_id),
            );
            self.scope_mutated_in_body = true;
            self.sync_consumer_children_env_scope()?;
            let elem_ctx = ElementContext {
                parent_id: Some(ctx.comp_node_id),
                parent_name: Some(comp_def.name.as_str()),
                prev_sibling_id: None,
                has_next_sibling: false,
                parent_ports: &self.internal_scope_ports,
                lexical_scope: &self.local_scope,
                top_level_scope: ctx.top_level_scope,
                env_scope: &self.internal_body_env_scope,
                enclosing_component_id: Some(ctx.comp_node_id),
                enclosing_num_children: self.num_consumer_children,
                enclosing_instantiated_children: Some(self.instantiated_children_ids),
                shadowed_ports: Some(&self.schema.comp_shadowed_ports),
                is_let: true,
                ambient_authored_ports: None,
                enums: ctx.enums,
                active_scope_id: ctx.active_scope_id,
                consumer_children: Some(&self.consumer_child_entries),
                in_paged_flow: ctx.in_paged_flow,
                in_page_template: ctx.in_page_template,
                in_unbreakable_flow_container: self.body_in_unbreakable_flow_container,
                enclosing_comp_ports: Some(&self.comp_ports),
            };
            let expanded_node_id = expand_element(
                elem,
                &elem_ctx,
                self.registry,
                self.doc,
                self.node_fonts,
            )?;
            debug_assert_eq!(node_id, expanded_node_id);
            self.doc.get_node_mut(node_id).unwrap().var_name =
                Some(let_binding.name.as_str().to_string());
            if let_binding.name.as_str() == "pagination" {
                self.body_pagination_node_id = Some(expanded_node_id);
            }
            if !is_non_flow_decl_name(elem.name.as_str()) {
                self.all_children_ids.push(node_id);
            }
            if elem.name.as_str() == "Font" {
                self.node_fonts.insert(node_id, node_id);
            }
        } else if let Some(LetValue::Match(smatch)) = &let_binding.value {
            self.expand_body_match(
                smatch,
                Some((&let_binding.name, let_binding.type_annotation.as_ref())),
            )?;
        } else if let Some(LetValue::Expr(raw_expr)) = &let_binding.value {
            let is_param_shadow = self
                .schema
                .comp_shadowed_ports
                .contains(let_binding.name.as_str());
            let is_expr_def = matches!(raw_expr, Expr::ExprDef(_))
                || let_binding
                    .type_annotation
                    .as_ref()
                    .is_some_and(|t| matches!(t.name.as_str(), "Expr" | "Expression"));
            if is_param_shadow || is_expr_def {
                let is_event_let = let_binding.name.as_str().starts_with("on_")
                    || let_binding
                        .type_annotation
                        .as_ref()
                        .is_some_and(|t| t.name.as_str() == "Handler");
                let rewritten = {
                    let scope_borrow = self.local_scope.borrow();
                    let inst_borrow = self.instantiated_children_ids.borrow();
                    let scope_ctx = ScopeContext::from_instance(
                        ctx,
                        &self.doc.nodes,
                        &scope_borrow,
                        &self.internal_body_env_scope,
                        self.node_fonts,
                        &inst_borrow,
                    )
                    .with_children(&inst_borrow, self.num_consumer_children)
                    .with_shadowed_ports(Some(&self.schema.comp_shadowed_ports))
                    .with_enclosing_component(Some(ctx.comp_node_id))
                    .with_self_target(SelfTarget::ComponentDirective(ctx.comp_node_id))
                    .with_comp_state(
                        Some(&self.comp_ports),
                        Some(&self.schema.declared_state_names),
                    )
                    .as_event_port(is_event_let);
                    let pre = super::typecheck::pre_coerce_ast_for_type(
                        raw_expr,
                        let_binding.type_annotation.as_ref(),
                    );
                    rewrite_expr(&pre, &scope_ctx)?
                };
                let rewritten =
                    coerce_typed_binding_expr(rewritten, let_binding.type_annotation.as_ref());
                self.doc.push_local_binding(
                    rewritten.clone(),
                    let_binding
                        .type_annotation
                        .as_ref()
                        .map(|t| t.name.as_str().to_string()),
                    raw_expr.span(),
                );
                if !is_param_shadow {
                    if matches!(rewritten, Expr::ExprDef(_)) {
                        self.doc
                            .get_node_mut(ctx.comp_node_id)
                            .unwrap()
                            .ports
                            .insert(let_binding.name.as_str().to_string(), rewritten.clone());
                    }
                    self.comp_ports
                        .insert(let_binding.name.as_str().to_string(), rewritten.clone());
                    self.already_rewritten_ports
                        .insert(&self.schema.port_table, let_binding.name.as_str());
                    if !is_env_param_shadow {
                        self.children_env_scope.insert(
                            let_binding.name.as_str().to_string(),
                            EnvEntry::Bound(rewritten.clone()),
                        );
                        self.children_env_scope_dirty = true;
                        self.internal_body_env_scope.insert(
                            let_binding.name.as_str().to_string(),
                            EnvEntry::Bound(rewritten.clone()),
                        );
                    }
                }
                let new_binding = LexicalBinding::Expr(rewritten);
                let mut scope_mut = self.local_scope.borrow_mut();
                if scope_mut.get(&let_binding.name.name) != Some(&new_binding) {
                    scope_mut.insert(let_binding.name.name, new_binding);
                    self.scope_mutated_in_body = true;
                }
            } else if !is_env_param_shadow {
                let member_expr = Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(Expr::Ident(Ident::from_node(
                        ctx.comp_node_id,
                        let_binding.name.span,
                    ))),
                    member: let_binding.name,
                    span: let_binding.name.span,
                });
                self.children_env_scope.insert(
                    let_binding.name.as_str().to_string(),
                    EnvEntry::Bound(member_expr.clone()),
                );
                self.children_env_scope_dirty = true;
                self.internal_body_env_scope.insert(
                    let_binding.name.as_str().to_string(),
                    EnvEntry::Bound(member_expr),
                );
            }
        }
        Ok(())
    }

    fn expand_body_env(&mut self, env_binding: &EnvBinding) -> Result<(), CompileError> {
        let ctx = self.ctx;
        let comp_def = self.comp_def;
        if let Some(raw_expr) = &env_binding.value {
            match raw_expr {
                Expr::Node(elem) if !super::is_value_node_name(elem.name.as_str()) => {
                    validate_node_type_annotation(
                        elem.name.as_str(),
                        elem.span,
                        env_binding.type_annotation.as_ref(),
                        ctx.enums,
                        self.registry,
                    )?;
                    self.sync_consumer_children_env_scope()?;
                    let elem_ctx = ElementContext {
                        parent_id: Some(ctx.comp_node_id),
                        parent_name: Some(comp_def.name.as_str()),
                        prev_sibling_id: None,
                        has_next_sibling: false,
                        parent_ports: &self.internal_scope_ports,
                        lexical_scope: &self.local_scope,
                        top_level_scope: ctx.top_level_scope,
                        env_scope: &self.internal_body_env_scope,
                        enclosing_component_id: Some(ctx.comp_node_id),
                        enclosing_num_children: self.num_consumer_children,
                        enclosing_instantiated_children: Some(self.instantiated_children_ids),
                        shadowed_ports: Some(&self.schema.comp_shadowed_ports),
                        is_let: false,
                        ambient_authored_ports: None,
                        enums: ctx.enums,
                        active_scope_id: ctx.active_scope_id,
                        consumer_children: Some(&self.consumer_child_entries),
                        in_paged_flow: ctx.in_paged_flow,
                        in_page_template: ctx.in_page_template,
                        in_unbreakable_flow_container: ctx.in_unbreakable_flow_container,
                        enclosing_comp_ports: Some(&self.comp_ports),
                    };
                    let node_id = expand_element(
                        elem,
                        &elem_ctx,
                        self.registry,
                        self.doc,
                        self.node_fonts,
                    )?;
                    self.doc.get_node_mut(node_id).unwrap().var_name =
                        Some(env_binding.name.as_str().to_string());
                    self.all_children_ids.push(node_id);
                    self.local_scope.borrow_mut().insert(
                        env_binding.name.name,
                        LexicalBinding::Node(node_id),
                    );
                    self.scope_mutated_in_body = true;
                    let bound_expr = Expr::Ident(Ident::from_node(node_id, elem.span));
                    self.children_env_scope.insert(
                        env_binding.name.as_str().to_string(),
                        EnvEntry::Bound(bound_expr.clone()),
                    );
                    self.children_env_scope_dirty = true;
                    self.internal_body_env_scope.insert(
                        env_binding.name.as_str().to_string(),
                        EnvEntry::Bound(bound_expr.clone()),
                    );
                    if !self
                        .schema
                        .comp_shadowed_ports
                        .contains(env_binding.name.as_str())
                    {
                        self.comp_ports
                            .insert(env_binding.name.as_str().to_string(), bound_expr);
                        self.already_rewritten_ports
                            .insert(&self.schema.port_table, env_binding.name.as_str());
                    }
                    if elem.name.as_str() == "Font" {
                        self.node_fonts.insert(node_id, node_id);
                        if env_binding.name.as_str() == "font"
                            && !self.schema.comp_shadowed_ports.contains("font")
                        {
                            self.node_fonts.insert(ctx.comp_node_id, node_id);
                            self.doc.get_node_mut(ctx.comp_node_id).unwrap().font = Some(node_id);
                        }
                    }
                }
                _ => {
                    let rewritten = {
                        let scope_borrow = self.local_scope.borrow();
                        let inst_borrow = self.instantiated_children_ids.borrow();
                        let scope_ctx = ScopeContext::from_instance(
                            ctx,
                            &self.doc.nodes,
                            &scope_borrow,
                            &self.internal_body_env_scope,
                            self.node_fonts,
                            &inst_borrow,
                        )
                        .with_children(&inst_borrow, self.num_consumer_children)
                        .with_shadowed_ports(Some(&self.schema.comp_shadowed_ports))
                        .with_enclosing_component(Some(ctx.comp_node_id))
                        .with_self_target(SelfTarget::ComponentDirective(ctx.comp_node_id));
                        let pre = super::typecheck::pre_coerce_ast_for_type(
                            raw_expr,
                            env_binding.type_annotation.as_ref(),
                        );
                        rewrite_expr(&pre, &scope_ctx)?
                    };
                    let rewritten =
                        coerce_typed_binding_expr(rewritten, env_binding.type_annotation.as_ref());
                    if self
                        .schema
                        .comp_shadowed_ports
                        .contains(env_binding.name.as_str())
                    {
                        self.doc.push_local_binding(
                            rewritten.clone(),
                            env_binding
                                .type_annotation
                                .as_ref()
                                .map(|t| t.name.as_str().to_string()),
                            raw_expr.span(),
                        );
                    }
                    let new_binding = LexicalBinding::Expr(rewritten.clone());
                    {
                        let mut scope_mut = self.local_scope.borrow_mut();
                        if scope_mut.get(&env_binding.name.name) != Some(&new_binding) {
                            scope_mut.insert(env_binding.name.name, new_binding);
                            self.scope_mutated_in_body = true;
                        }
                    }
                    self.children_env_scope.insert(
                        env_binding.name.as_str().to_string(),
                        EnvEntry::Bound(rewritten.clone()),
                    );
                    self.children_env_scope_dirty = true;
                    self.internal_body_env_scope.insert(
                        env_binding.name.as_str().to_string(),
                        EnvEntry::Bound(rewritten),
                    );
                }
            }
        } else {
            // Environmental Hole Tombstone
            self.local_scope.borrow_mut().insert(
                env_binding.name.name,
                LexicalBinding::Uninitialized,
            );
            self.children_env_scope
                .insert(env_binding.name.as_str().to_string(), EnvEntry::Tombstone);
            self.children_env_scope_dirty = true;
            self.internal_body_env_scope
                .insert(env_binding.name.as_str().to_string(), EnvEntry::Tombstone);
        }
        Ok(())
    }

    fn expand_body_node(&mut self, body_node: &ElementNode) -> Result<(), CompileError> {
        self.sync_consumer_children_env_scope()?;
        let elem_ctx = ElementContext {
            parent_id: Some(self.ctx.comp_node_id),
            parent_name: Some(self.comp_def.name.as_str()),
            prev_sibling_id: self.last_child_id,
            has_next_sibling: false,
            parent_ports: &self.internal_scope_ports,
            lexical_scope: &self.local_scope,
            top_level_scope: self.ctx.top_level_scope,
            env_scope: &self.internal_body_env_scope,
            enclosing_component_id: Some(self.ctx.comp_node_id),
            enclosing_num_children: self.num_consumer_children,
            enclosing_instantiated_children: Some(self.instantiated_children_ids),
            shadowed_ports: Some(&self.schema.comp_shadowed_ports),
            is_let: false,
            ambient_authored_ports: None,
            enums: self.ctx.enums,
            active_scope_id: self.ctx.active_scope_id,
            consumer_children: Some(&self.consumer_child_entries),
            in_paged_flow: self.ctx.in_paged_flow,
            in_page_template: self.ctx.in_page_template,
            in_unbreakable_flow_container: self.body_in_unbreakable_flow_container,
            enclosing_comp_ports: Some(&self.comp_ports),
        };
        let body_id = expand_element(
            body_node,
            &elem_ctx,
            self.registry,
            self.doc,
            self.node_fonts,
        )?;
        self.all_children_ids.push(body_id);
        self.last_child_id = Some(body_id);
        if self.schema.is_span_def {
            self.accumulate_span_body_child(body_id);
        }
        Ok(())
    }

    fn accumulate_span_body_child(&mut self, child_id: NodeId) {
        let comp_node_id = self.ctx.comp_node_id;
        let full_text = self.span_full_text.get_or_insert_with(String::new);

        if self.doc.nodes[child_id.0].name == "Font" {
            self.node_fonts.insert(child_id, child_id);
            return;
        }
        if self.doc.nodes[child_id.0].name == "Deposit" {
            let off = full_text.len();
            self.doc.nodes[comp_node_id.0]
                .inline_deposits
                .push((child_id, off));
            return;
        }
        if self.doc.nodes[child_id.0].is_inline_box {
            let ib_byte = full_text.len();
            self.span_inline_boxes.push(InlineBoxSpan {
                node_id: child_id,
                index: ib_byte,
                width: 0.0,
                height: 0.0,
                baseline_offset: 0.0,
                parent_span_ids: vec![comp_node_id],
            });
            for dep_id in super::text_flow::collect_subtree_deposit_ids(self.doc, child_id) {
                self.doc.nodes[comp_node_id.0]
                    .inline_deposits
                    .push((dep_id, ib_byte));
            }
            return;
        }

        let child_text = self.doc.nodes[child_id.0]
            .text_content
            .clone()
            .unwrap_or_default();
        let start = full_text.len();
        full_text.push_str(&child_text);
        let end = full_text.len();

        for mut sub_ib in self.doc.nodes[child_id.0].inline_boxes.clone() {
            sub_ib.index += start;
            sub_ib.push_parent_span(comp_node_id);
            self.span_inline_boxes.push(sub_ib);
        }
        let child_deposits = self.doc.nodes[child_id.0].inline_deposits.clone();
        for (dep_id, off) in child_deposits {
            self.doc.nodes[comp_node_id.0]
                .inline_deposits
                .push((dep_id, start + off));
        }

        if !self.doc.nodes[child_id.0].text_spans.is_empty() {
            let sub_spans = self.doc.nodes[child_id.0].text_spans.clone();
            for mut sub_span in sub_spans {
                sub_span.range = (start + sub_span.range.start)..(start + sub_span.range.end);
                sub_span.push_parent_node(comp_node_id);
                self.span_text_spans.push(sub_span);
            }
        } else if start < end {
            let mut sub_span = TextSpan::new(start..end).with_node(child_id);
            sub_span.push_parent_node(comp_node_id);
            self.span_text_spans.push(sub_span);
        }
    }

    fn expand_span_body_inline_expr(
        &mut self,
        ie: &crate::ast::InlineExpr,
    ) -> Result<(), CompileError> {
        let rewritten = {
            let scope_borrow = self.local_scope.borrow();
            let inst_borrow = self.instantiated_children_ids.borrow();
            let scope_ctx = ScopeContext::from_instance(
                self.ctx,
                &self.doc.nodes,
                &scope_borrow,
                &self.internal_body_env_scope,
                self.node_fonts,
                &inst_borrow,
            )
            .with_children(&inst_borrow, self.num_consumer_children)
            .with_shadowed_ports(Some(&self.schema.comp_shadowed_ports))
            .with_enclosing_component(Some(self.ctx.comp_node_id))
            .with_self_target(SelfTarget::ComponentDirective(self.ctx.comp_node_id))
            .with_comp_state(
                Some(&self.comp_ports),
                Some(&self.schema.declared_state_names),
            );
            rewrite_expr(&ie.expr, &scope_ctx)?
        };
        let full_text = self.span_full_text.get_or_insert_with(String::new);
        if let Expr::Literal(Literal::String(s, _)) = rewritten {
            let start = full_text.len();
            full_text.push_str(&s);
            let end = full_text.len();
            if start < end {
                self.span_text_spans
                    .push(TextSpan::new(start..end).with_node(self.ctx.comp_node_id));
            }
        } else {
            let wrapped = super::text_flow::wrap_inline_str(rewritten, ie.span);
            let port_name = format!("__inline_{}", self.span_inline_ports.len());
            self.span_inline_ports.push((port_name.clone(), wrapped));
            let pos = full_text.len();
            self.span_text_spans.push(
                TextSpan::new(pos..pos)
                    .with_node(self.ctx.comp_node_id)
                    .with_dynamic_text_port(self.ctx.comp_node_id, port_name),
            );
        }
        Ok(())
    }

    fn expand_span_children_at_cursor(&mut self) -> Result<(), CompileError> {
        self.sync_consumer_children_env_scope()?;
        let span_ctx = InstanceContext {
            comp_node_id: self.ctx.comp_node_id,
            parent_id: self.ctx.parent_id,
            parent_name: self.ctx.parent_name,
            prev_sibling_id: self.ctx.prev_sibling_id,
            has_next_sibling: self.ctx.has_next_sibling,
            parent_ports: self.ctx.parent_ports,
            top_level_scope: self.ctx.top_level_scope,
            ambient_authored_ports: self.ctx.ambient_authored_ports,
            enclosing_component_id: self.ctx.enclosing_component_id,
            enclosing_num_children: self.ctx.enclosing_num_children,
            enclosing_instantiated_children: self.ctx.enclosing_instantiated_children,
            shadowed_ports: self.ctx.shadowed_ports,
            enums: self.ctx.enums,
            active_scope_id: self.ctx.active_scope_id,
            consumer_children: self.ctx.consumer_children,
            in_page_template: self.ctx.in_page_template,
            in_paged_flow: self.ctx.in_paged_flow,
            in_unbreakable_flow_container: self.body_in_unbreakable_flow_container,
        };
        let port_offset = self.span_inline_ports.len();
        let prev_deposits = self.doc.nodes[self.ctx.comp_node_id.0].inline_deposits.len();
        let (child_text, child_spans, child_ibs, child_ports) = expand_span_consumer_children(
            &span_ctx,
            self.comp_def,
            &self.comp_scope_ports,
            &self.consumer_child_entries,
            &self.children_env_scope,
            self.registry,
            self.doc,
            self.node_fonts,
            &mut self.all_children_ids,
            port_offset,
        )?;
        let full_text = self.span_full_text.get_or_insert_with(String::new);
        let start = full_text.len();
        for dep in &mut self.doc.nodes[self.ctx.comp_node_id.0].inline_deposits[prev_deposits..] {
            dep.1 += start;
        }
        full_text.push_str(&child_text);
        for mut sp in child_spans {
            sp.range = (start + sp.range.start)..(start + sp.range.end);
            self.span_text_spans.push(sp);
        }
        for mut ib in child_ibs {
            ib.index += start;
            self.span_inline_boxes.push(ib);
        }
        self.span_inline_ports.extend(child_ports);
        self.span_children_expanded = true;
        Ok(())
    }

    fn expand_body_children(&mut self, dir: &ChildrenDirective) -> Result<(), CompileError> {
        for port in &dir.ports {
            if port.name.as_str() == "parent" {
                return Err(CompileError::ReservedPort {
                    node: "Children".to_string(),
                    port: "parent".to_string(),
                    span: port.name.span,
                });
            }
        }
        self.ensure_caller_slot_envs_expanded()?;
        let body_ctx = InstanceContext {
            comp_node_id: self.ctx.comp_node_id,
            parent_id: self.ctx.parent_id,
            parent_name: self.ctx.parent_name,
            prev_sibling_id: self.ctx.prev_sibling_id,
            has_next_sibling: self.ctx.has_next_sibling,
            parent_ports: self.ctx.parent_ports,
            top_level_scope: self.ctx.top_level_scope,
            ambient_authored_ports: self.ctx.ambient_authored_ports,
            enclosing_component_id: self.ctx.enclosing_component_id,
            enclosing_num_children: self.ctx.enclosing_num_children,
            enclosing_instantiated_children: self.ctx.enclosing_instantiated_children,
            shadowed_ports: self.ctx.shadowed_ports,
            enums: self.ctx.enums,
            active_scope_id: self.ctx.active_scope_id,
            consumer_children: self.ctx.consumer_children,
            in_page_template: self.ctx.in_page_template,
            in_paged_flow: self.ctx.in_paged_flow,
            in_unbreakable_flow_container: self.body_in_unbreakable_flow_container,
        };
        if self.schema.is_span_def {
            self.expand_span_children_at_cursor()?;
        } else {
            expand_block_consumer_children(
                &body_ctx,
                self.comp_def,
                dir,
                &self.comp_scope_ports,
                &self.internal_scope_ports,
                &self.schema.comp_shadowed_ports,
                &self.comp_ports,
                &self.schema.declared_state_names,
                self.num_consumer_children,
                self.instantiated_children_ids,
                &self.local_scope,
                &self.children_env_scope,
                &self.consumer_child_entries,
                self.registry,
                self.doc,
                self.node_fonts,
                &mut self.all_children_ids,
            )?;
        }
        Ok(())
    }

    /// Expands all items in the component body in declaration order (Painter's Algorithm),
    /// expands `\Span` consumer children when applicable, and resolves forward lexical references.
    fn expand_body(&mut self) -> Result<(), CompileError> {
        self.start_node_idx = self.doc.nodes.len();
        self.start_local_bindings_idx = self.doc.local_bindings.len();

        for item in &self.comp_def.body {
            match item {
                ComponentBodyItem::Let(let_binding) => self.expand_body_let(let_binding)?,
                ComponentBodyItem::Env(env_binding) => self.expand_body_env(env_binding)?,
                ComponentBodyItem::Node(body_node) => self.expand_body_node(body_node)?,
                ComponentBodyItem::Children(dir) => self.expand_body_children(dir)?,
                ComponentBodyItem::Match(smatch) => self.expand_body_match(smatch, None)?,
                ComponentBodyItem::Alias(alias_binding) => {
                    let Some(alias_val) = &alias_binding.value else {
                        continue;
                    };
                    let is_expr_alias = matches!(alias_val, Expr::ExprDef(_))
                        || alias_binding
                            .type_annotation
                            .as_ref()
                            .is_some_and(|t| matches!(t.name.as_str(), "Expr" | "Expression"));
                    if is_expr_alias {
                        let rewritten = {
                            let scope_borrow = self.local_scope.borrow();
                            let inst_borrow = self.instantiated_children_ids.borrow();
                            let scope_ctx = ScopeContext::from_instance(
                                self.ctx,
                                &self.doc.nodes,
                                &scope_borrow,
                                &self.internal_body_env_scope,
                                self.node_fonts,
                                &inst_borrow,
                            )
                            .with_children(&inst_borrow, self.num_consumer_children)
                            .with_shadowed_ports(Some(&self.schema.comp_shadowed_ports))
                            .with_enclosing_component(Some(self.ctx.comp_node_id))
                            .with_self_target(SelfTarget::ComponentDirective(self.ctx.comp_node_id))
                            .with_comp_state(
                                Some(&self.comp_ports),
                                Some(&self.schema.declared_state_names),
                            );
                            let pre = super::typecheck::pre_coerce_ast_for_type(
                                alias_val,
                                alias_binding.type_annotation.as_ref(),
                            );
                            rewrite_expr(&pre, &scope_ctx)?
                        };
                        let rewritten = coerce_typed_binding_expr(
                            rewritten,
                            alias_binding.type_annotation.as_ref(),
                        );
                        if matches!(rewritten, Expr::ExprDef(_)) {
                            self.doc
                                .get_node_mut(self.ctx.comp_node_id)
                                .unwrap()
                                .ports
                                .insert(
                                    alias_binding.name.as_str().to_string(),
                                    rewritten.clone(),
                                );
                        }
                        self.comp_ports.insert(
                            alias_binding.name.as_str().to_string(),
                            rewritten.clone(),
                        );
                        self.already_rewritten_ports
                            .insert(&self.schema.port_table, alias_binding.name.as_str());
                        self.local_scope
                            .borrow_mut()
                            .insert(alias_binding.name.name, LexicalBinding::Expr(rewritten));
                    }
                }
                ComponentBodyItem::InlineExpr(ie) if self.schema.is_span_def => {
                    self.expand_span_body_inline_expr(ie)?;
                }
                ComponentBodyItem::Text(t) if self.schema.is_span_def => {
                    let full_text = self.span_full_text.get_or_insert_with(String::new);
                    let start = full_text.len();
                    full_text.push_str(&t.text);
                    let end = full_text.len();
                    if start < end {
                        self.span_text_spans
                            .push(TextSpan::new(start..end).with_node(self.ctx.comp_node_id));
                    }
                }
                ComponentBodyItem::State(_)
                | ComponentBodyItem::Text(_)
                | ComponentBodyItem::InlineExpr(_)
                | ComponentBodyItem::ParagraphBreak(_)
                | ComponentBodyItem::Assert(_) => {}
            }
        }

        if self.schema.is_span_def && !self.span_children_expanded {
            if self.span_full_text.is_none() || !self.consumer_child_entries.is_empty() {
                self.expand_span_children_at_cursor()?;
            }
        }

        let local_scope_borrow = self.local_scope.borrow();
        if self.scope_mutated_in_body
            || self.schema.has_interdependent_lets_or_envs
            || local_scope_borrow.len() != self.init_scope_len
        {
            resolve_forward_refs_in_range(
                self.doc,
                self.start_node_idx,
                self.start_local_bindings_idx,
                &local_scope_borrow,
            );
        }
        drop(local_scope_borrow);
        self.body_agg_count = get_agg_emitted_count(self.ctx.comp_node_id);

        Ok(())
    }

    /// Rewrites component ports and explicitly declared aliases in the finalized component scope,
    /// returning `(rewritten_ports, authored_port_overrides)`.
    #[allow(clippy::type_complexity)]
    fn rewrite_and_alias_ports(
        &mut self,
    ) -> Result<(HashMap<String, Expr>, HashMap<String, Expr>), CompileError> {
        let ctx = self.ctx;
        let instance = self.instance;
        let port_table = &self.schema.port_table;

        if !self.has_node_arg_on_value_param {
            for tmpl in &self.templates.env_templates {
                if !self
                    .already_rewritten_ports
                    .contains_sym(port_table, tmpl.sym, &tmpl.name)
                {
                    if let Some(slot) = tmpl.slot {
                        self.already_rewritten_ports.insert_slot(slot);
                    } else {
                        self.already_rewritten_ports.insert(port_table, &tmpl.name);
                    }
                    self.comp_ports.insert(tmpl.name.clone(), tmpl.expr.clone());
                }
            }

            for tmpl in &self.templates.alias_templates {
                if matches!(tmpl.name.as_str(), "left" | "top" | "right" | "bottom")
                    && !self.schema.declared_aliases.contains_key(&tmpl.name)
                    && self.comp_ports.contains_key(&tmpl.name)
                {
                    continue;
                }
                if let Some(slot) = tmpl.slot {
                    self.already_rewritten_ports.insert_slot(slot);
                } else {
                    self.already_rewritten_ports.insert(port_table, &tmpl.name);
                }
                self.comp_ports.insert(tmpl.name.clone(), tmpl.expr.clone());
            }
        }

        let has_unrewritten_ports = self.comp_ports.keys().any(|k| {
            !self
                .already_rewritten_ports
                .contains(&self.schema.port_table, k)
        });
        let has_unrewritten_aliases = self
            .schema
            .declared_aliases
            .keys()
            .any(|k| !self.comp_ports.contains_key(k));

        if has_unrewritten_ports || has_unrewritten_aliases {
            let check_fwd_scope_refs = self.scope_mutated_in_body
                || !self.schema.shadowed_expr_lets.is_empty()
                || !self.schema.all_envs.is_empty()
                || self.local_scope.borrow().len() != self.init_scope_len;

            let mut newly_rewritten = Vec::with_capacity(
                self.schema.declared_lets.len() + self.schema.declared_aliases.len() + 2,
            );
            {
                let final_local_scope = self.local_scope.borrow();
                let inst_ids = self.instantiated_children_ids.borrow();

                let scope_ctx = ScopeContext::from_instance(
                    ctx,
                    &self.doc.nodes,
                    &final_local_scope,
                    &self.internal_body_env_scope,
                    self.node_fonts,
                    &inst_ids,
                )
                .with_children(&inst_ids, self.num_consumer_children)
                .with_shadowed_ports(Some(&self.schema.comp_shadowed_ports))
                .with_enclosing_component(Some(ctx.comp_node_id))
                .with_self_target(SelfTarget::ComponentDirective(ctx.comp_node_id))
                .with_comp_state(
                    Some(&self.comp_ports),
                    Some(&self.schema.declared_state_names),
                );

                for (port_name, port_expr) in &self.comp_ports {
                    if !self
                        .already_rewritten_ports
                        .contains(&self.schema.port_table, port_name)
                    {
                        let is_handler_param = self.schema.handler_param_names.contains(port_name);
                        let mut port_scope_ctx = scope_ctx.clone();
                        port_scope_ctx.is_event_port =
                            port_name.starts_with("on_") || is_handler_param;
                        let mut rw = rewrite_expr(port_expr, &port_scope_ctx)?;
                        if check_fwd_scope_refs
                            && super::rewrite::has_any_pending_fwd_refs()
                            && expr_has_scope_ref(&rw, &final_local_scope)
                        {
                            rw = resolve_forward_scope_refs(&rw, &final_local_scope);
                        }
                        if let Some(l) = self.schema.declared_lets.get(port_name) {
                            rw = coerce_typed_binding_expr(rw, l.type_annotation.as_ref());
                        } else if let Some(e) = self.schema.declared_envs.get(port_name) {
                            rw = coerce_typed_binding_expr(rw, e.type_annotation.as_ref());
                        } else if let Some(s) = self.schema.declared_states.get(port_name) {
                            rw = coerce_typed_binding_expr(rw, s.type_annotation.as_ref());
                        }
                        self.preverified_ports
                            .remove(&self.schema.port_table, port_name);
                        newly_rewritten.push((port_name.clone(), rw));
                    }
                }

                for (alias_name, alias_binding) in &self.schema.declared_aliases {
                    if self.comp_ports.contains_key(alias_name)
                        && !self.has_node_arg_on_value_param
                    {
                        continue;
                    }
                    let Some(alias_val) = &alias_binding.value else {
                        continue;
                    };
                    let mut rewritten_alias = rewrite_expr(alias_val, &scope_ctx)?;
                    if check_fwd_scope_refs
                        && super::rewrite::has_any_pending_fwd_refs()
                        && expr_has_scope_ref(&rewritten_alias, &final_local_scope)
                    {
                        rewritten_alias =
                            resolve_forward_scope_refs(&rewritten_alias, &final_local_scope);
                    }
                    rewritten_alias = coerce_typed_binding_expr(
                        rewritten_alias,
                        alias_binding.type_annotation.as_ref(),
                    );
                    self.preverified_ports
                        .remove(&self.schema.port_table, alias_name);
                    newly_rewritten.push((alias_name.clone(), rewritten_alias));
                }
            }

            for (port_name, rw) in newly_rewritten {
                self.comp_ports.insert(port_name, rw);
            }
        }

        let mut rewritten_ports = std::mem::take(&mut self.comp_ports);
        super::rewrite::sync_materialized_expr_ports_for_node(
            self.ctx.comp_node_id,
            &mut rewritten_ports,
        );

        let override_cap = instance.ports.len()
            + self.schema.enum_state_bindings.len()
            + ctx.ambient_authored_ports.map_or(0, |m| m.len());
        let mut authored_port_overrides = HashMap::with_capacity(override_cap);
        if let Some(ambient_map) = ctx.ambient_authored_ports {
            for (k, v) in ambient_map {
                authored_port_overrides.insert(k.clone(), v.clone());
            }
        }
        for (state_name, s) in &self.schema.enum_state_bindings {
            let default_expr = default_expr_for_state_with_enums(s, ctx.enums);
            authored_port_overrides.insert(state_name.clone(), default_expr);
        }
        for port in &instance.ports {
            if let Some(ambient_expr) = ctx
                .ambient_authored_ports
                .and_then(|m| m.get(port.name.as_str()))
            {
                authored_port_overrides
                    .insert(port.name.as_str().to_string(), ambient_expr.clone());
            } else {
                authored_port_overrides.insert(port.name.as_str().to_string(), port.expr.clone());
            }
        }

        Ok((rewritten_ports, authored_port_overrides))
    }

    /// Applies `\Span` and `\InlineBox` post-processing and synthesizes default `left`, `top`, `right`, `bottom` aliases.
    fn apply_post_processing_and_spatial_aliases(
        &mut self,
        rewritten_ports: &mut HashMap<String, Expr>,
        authored_port_overrides: &mut HashMap<String, Expr>,
    ) {
        if self.schema.is_span_def {
            let local_scope_borrow = self.local_scope.borrow();
            finalize_span_component_ports(
                self.ctx.comp_node_id,
                self.instance.span,
                self.doc,
                &local_scope_borrow,
                self.node_fonts,
                rewritten_ports,
                &self.span_full_text,
                &mut self.span_text_spans,
            );
        }

        let needs_spatial_aliases = !rewritten_ports.contains_key("left")
            || !rewritten_ports.contains_key("top")
            || !rewritten_ports.contains_key("right")
            || !rewritten_ports.contains_key("bottom");
        if needs_spatial_aliases {
            insert_default_spatial_aliases(
                self.ctx.comp_node_id,
                self.instance.span,
                rewritten_ports,
                authored_port_overrides,
            );
        }

        if self.schema.is_inline_box_def {
            finalize_inline_box_component_ports(
                self.ctx.comp_node_id,
                self.instance.span,
                rewritten_ports,
            );
        }
    }

    /// Resolves `children.*` aggregations, validates and coerces parameter types, and evaluates `\assert(...)` directives.
    fn resolve_aggregations_and_assertions(
        &mut self,
        rewritten_ports: &mut HashMap<String, Expr>,
    ) -> Result<(), CompileError> {
        let ctx = self.ctx;
        let comp_def = self.comp_def;
        let inst_ids = self.instantiated_children_ids.borrow();
        let total_agg_count = get_agg_emitted_count(ctx.comp_node_id);

        if total_agg_count > 0 {
            resolve_and_filter_component_aggregations(
                ctx.comp_node_id,
                comp_def.name.as_str(),
                &inst_ids,
                rewritten_ports,
                self.doc,
                self.start_node_idx,
                self.start_local_bindings_idx,
                self.body_agg_count,
                total_agg_count,
            )?;
        }

        if total_agg_count > 0 || self.schema.has_assertions {
            let mut local_scope_mut = self.local_scope.borrow_mut();
            for (idx, &child_id) in inst_ids.iter().enumerate() {
                local_scope_mut.insert(
                    Symbol::agg_child_of(ctx.comp_node_id, idx),
                    LexicalBinding::Node(child_id),
                );
            }
        }

        let final_local_scope = self.local_scope.borrow();
        let scope_ctx = ScopeContext::from_instance(
            ctx,
            &self.doc.nodes,
            &final_local_scope,
            &self.internal_body_env_scope,
            self.node_fonts,
            &inst_ids,
        )
        .with_children(&inst_ids, self.num_consumer_children)
        .with_shadowed_ports(Some(&self.schema.comp_shadowed_ports))
        .with_enclosing_component(Some(ctx.comp_node_id))
        .with_self_target(SelfTarget::ComponentDirective(ctx.comp_node_id))
        .with_comp_state(None, Some(&self.schema.declared_state_names));

        validate_and_coerce_component_param_types(
            comp_def,
            &self.instance.ports,
            &self.preverified_ports,
            &self.schema.port_table,
            &scope_ctx,
            rewritten_ports,
        )?;

        // Validate assertions in component body (only build const_env if the component actually contains \assert)
        if self.schema.has_assertions {
            let assert_scope_ctx = scope_ctx.clone().with_comp_state(
                Some(rewritten_ports),
                Some(&self.schema.declared_state_names),
            );
            let mut targeted_env = HashMap::new();
            let mut full_env: Option<
                HashMap<crate::compiler::graph::VarId, crate::compiler::value::Value>,
            > = None;

            let mut deferred_asserts = Vec::new();
            for item in &comp_def.body {
                if let ComponentBodyItem::Assert(assert_dir) = item {
                    let mut rewritten_cond = rewrite_expr(&assert_dir.condition, &scope_ctx)?;
                    if expr_has_scope_ref(&rewritten_cond, &final_local_scope) {
                        rewritten_cond =
                            resolve_forward_scope_refs(&rewritten_cond, &final_local_scope);
                    }
                    populate_const_env_for_cond(
                        &rewritten_cond,
                        &assert_scope_ctx,
                        &mut targeted_env,
                    );
                    if let Ok(val) = eval_expr(&rewritten_cond, &targeted_env) {
                        if !(self.doc.defer_non_structural_asserts
                            && !crate::compiler::expand::builtins::is_structural_children_len_assert(
                                &assert_dir.condition,
                            ))
                        {
                            match val.as_truthy() {
                                Some(true) => continue,
                                Some(false) => {
                                    let msg = assert_dir.message.clone().unwrap_or_else(|| {
                                        format!("Assertion failed: {}", assert_dir.condition)
                                    });
                                    return Err(CompileError::AssertionFailed {
                                        message: msg,
                                        span: assert_dir.span,
                                    });
                                }
                                None => {
                                    return Err(CompileError::TypeMismatch {
                                        expected: "Boolean".to_string(),
                                        actual: val.type_name().to_string(),
                                        span: assert_dir.condition.span(),
                                    });
                                }
                            }
                        }
                    }

                    let const_env = full_env.get_or_insert_with(|| {
                        let mut env = HashMap::new();
                        env.insert(
                            crate::compiler::graph::VarId::new(NodeId::WINDOW, "dpi"),
                            self.doc
                                .window_ports
                                .get("dpi")
                                .and_then(|e| eval_expr(e, &HashMap::new()).ok())
                                .unwrap_or(crate::compiler::value::Value::Float(self.doc.default_dpi)),
                        );
                        for n in &self.doc.nodes {
                            if n.name == "Font" {
                                for fp in ["size", "weight", "family", "italic", "small_caps"] {
                                    if let Some(fp_expr) = n.ports.get(fp) {
                                        if let Ok(val) = eval_expr(fp_expr, &env) {
                                            env.insert(
                                                crate::compiler::graph::VarId::new(n.id, fp),
                                                val,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        for (port_name, port_expr) in rewritten_ports.iter() {
                            if self.schema.declared_state_names.contains(port_name) {
                                continue;
                            }
                            if let Some(lit) =
                                resolve_ident_or_member_to_literal(port_expr, &scope_ctx)
                            {
                                let val = match lit {
                                    Literal::Integer(i, _) => {
                                        crate::compiler::value::Value::Integer(i)
                                    }
                                    Literal::Float(n, _) => crate::compiler::value::Value::Float(n),
                                    Literal::Distance(d, _, _) => {
                                        crate::compiler::value::Value::Distance(d)
                                    }
                                    Literal::Area(a, _, _) => {
                                        crate::compiler::value::Value::Area(a)
                                    }
                                    Literal::Duration(d, _, _) => {
                                        crate::compiler::value::Value::Duration(d)
                                    }
                                    Literal::String(s, _) => {
                                        crate::compiler::value::Value::String(s)
                                    }
                                    Literal::Path(p, _) => {
                                        crate::compiler::value::Value::Path(p)
                                    }
                                    Literal::Bool(b, _) => crate::compiler::value::Value::Bool(b),
                                    Literal::Color(c, _) => crate::compiler::value::Value::Color(c),
                                    Literal::Enum(e, v, _) => crate::compiler::value::Value::Enum {
                                        enum_name: e,
                                        variant: v,
                                    },
                                };
                                env.insert(
                                    crate::compiler::graph::VarId::new(ctx.comp_node_id, port_name),
                                    val.clone(),
                                );
                                if let Some(parent) = ctx.parent_id {
                                    env.insert(
                                        crate::compiler::graph::VarId::new(parent, port_name),
                                        val,
                                    );
                                }
                            } else if let Ok(val) = crate::compiler::eval::eval_expr_for_node(
                                port_expr,
                                ctx.comp_node_id,
                                &env,
                            ) {
                                env.insert(
                                    crate::compiler::graph::VarId::new(ctx.comp_node_id, port_name),
                                    val.clone(),
                                );
                                if let Some(parent) = ctx.parent_id {
                                    env.insert(
                                        crate::compiler::graph::VarId::new(parent, port_name),
                                        val,
                                    );
                                }
                            }
                        }
                        env
                    });

                    eval_or_defer_assert_directive(
                        ctx.comp_node_id,
                        assert_dir,
                        &scope_ctx,
                        const_env,
                        Some(&final_local_scope),
                        self.doc.defer_non_structural_asserts,
                        &mut deferred_asserts,
                    )?;
                }
            }
            drop(scope_ctx);
            drop(final_local_scope);
            for la in deferred_asserts {
                self.doc.push_layout_assert(la);
            }
        }

        // Evaluate or defer any \assert directives written inside the caller's content slot `{ ... }`
        if let Some(content_slot) = &self.instance.content {
            if content_slot
                .items
                .iter()
                .any(|it| matches!(it, crate::ast::ContentItem::Assert(_)))
            {
                let mut deferred = Vec::new();
                {
                    let caller_lex_borrow = self.lexical_scope.borrow();
                    let inst_ids_borrow = self.instantiated_children_ids.borrow();
                    let empty_children: [NodeId; 0] = [];
                    let enc_inst_borrow = ctx.enclosing_instantiated_children.map(|c| c.borrow());
                    let enc_child_ids: &[NodeId] = match &enc_inst_borrow {
                        Some(b) => b.as_slice(),
                        None => &empty_children,
                    };
                    let caller_prev = inst_ids_borrow.last().copied();
                    let caller_scope_ctx = ScopeContext::from_instance(
                        ctx,
                        &self.doc.nodes,
                        &caller_lex_borrow,
                        &self.children_env_scope,
                        self.node_fonts,
                        enc_child_ids,
                    )
                    .with_siblings(caller_prev, false);
                    for item in &content_slot.items {
                        if let crate::ast::ContentItem::Assert(assert_dir) = item {
                            eval_or_defer_assert_directive(
                                ctx.comp_node_id,
                                assert_dir,
                                &caller_scope_ctx,
                                &HashMap::new(),
                                None,
                                self.doc.defer_non_structural_asserts,
                                &mut deferred,
                            )?;
                        }
                    }
                }
                for la in deferred {
                    self.doc.push_layout_assert(la);
                }
            }
        }

        Ok(())
    }

    /// Populates the final `ExpandedNode` for this component instance with its ports,
    /// port type metadata, children, state/env bindings, event handlers, and text spans.
    fn finish(
        mut self: Box<Self>,
        mut rewritten_ports: HashMap<String, Expr>,
        authored_port_overrides: HashMap<String, Expr>,
    ) -> Result<(), CompileError> {
        let comp_def = self.comp_def;
        let mut node_port_types = std::sync::Arc::clone(&self.schema.static_port_types);
        if self.schema.is_span_def || self.schema.is_inline_box_def {
            for (sp, ty) in [
                ("baseline_offset", "Distance"),
                ("baseline", "Distance"),
                ("size", "Distance"),
                ("weight", "Integer"),
                ("family", "String"),
            ] {
                if rewritten_ports.contains_key(sp) && !node_port_types.contains_key(sp) {
                    std::sync::Arc::make_mut(&mut node_port_types)
                        .insert(sp.to_string(), ty.to_string());
                }
            }
        }
        for sp in ["left", "top", "right", "bottom"] {
            if rewritten_ports.contains_key(sp) && !node_port_types.contains_key(sp) {
                std::sync::Arc::make_mut(&mut node_port_types)
                    .insert(sp.to_string(), "Distance".to_string());
            }
        }

        rewritten_ports
            .entry("page".to_string())
            .or_insert_with(|| Expr::Literal(Literal::Integer(1, self.instance.span)));
        rewritten_ports
            .entry("end_page".to_string())
            .or_insert_with(|| Expr::Literal(Literal::Integer(1, self.instance.span)));

        {
            let local_scope_borrow = self.local_scope.borrow();
            for (port_name, port_expr) in rewritten_ports.iter_mut() {
                if port_name.starts_with("on_")
                    || node_port_types
                        .get(port_name.as_str())
                        .is_some_and(|t| t == "Handler")
                {
                    if self.schema.comp_shadowed_ports.contains(port_name.as_str()) {
                        if let Some(LexicalBinding::Expr(shadowed_expr)) =
                            local_scope_borrow.get(&Symbol::new(port_name))
                        {
                            if super::rewrite::has_any_pending_fwd_refs()
                                && super::rewrite::expr_has_unresolved_ident(shadowed_expr)
                            {
                                super::rewrite::record_pending_fwd_node(self.ctx.comp_node_id);
                            }
                            *port_expr = shadowed_expr.clone();
                        }
                    }
                    if let Some(binding) = extract_event_binding(port_name, port_expr) {
                        let node = self.doc.get_node_mut(self.ctx.comp_node_id).unwrap();
                        node.event_handlers.insert(port_name.clone(), binding);
                    }
                    if let Some(default_binding) = self.default_self_handlers.get(port_name.as_str())
                    {
                        let node = self.doc.get_node_mut(self.ctx.comp_node_id).unwrap();
                        node.default_event_handlers
                            .insert(port_name.clone(), default_binding.clone());
                    }
                }
            }
        }
        super::rewrite::sync_materialized_expr_ports_for_node(
            self.ctx.comp_node_id,
            &mut rewritten_ports,
        );
        let all_children_ids = std::mem::take(&mut self.all_children_ids);
        let preverified_ports = std::mem::take(&mut self.preverified_ports);
        let span_full_text = self.span_full_text.take();
        let span_text_spans = std::mem::take(&mut self.span_text_spans);
        let span_inline_boxes = std::mem::take(&mut self.span_inline_boxes);
        let span_inline_ports = std::mem::take(&mut self.span_inline_ports);
        let mut extra_private_ports: Vec<String> = Vec::new();
        for (pname, pexpr) in span_inline_ports {
            extra_private_ports.push(pname.clone());
            rewritten_ports.insert(pname, pexpr);
        }
        {
            let node = self.doc.get_node_mut(self.ctx.comp_node_id).unwrap();
            node.is_component = true;
            node.component_path = comp_def.span.file_path();
            node.overload_params = std::sync::Arc::clone(&self.schema.overload_params);
            node.children = all_children_ids;
            node.authored_ports =
                crate::compiler::expanded::AuthoredPorts::from_base_and_overrides(
                    std::sync::Arc::clone(&self.schema.base_authored_ports),
                    authored_port_overrides,
                );
            if extra_private_ports.is_empty() {
                node.private_ports = std::sync::Arc::clone(&self.schema.private_ports);
            } else {
                let mut priv_set = (*self.schema.private_ports).clone();
                for pname in extra_private_ports {
                    priv_set.insert(pname);
                }
                node.private_ports = std::sync::Arc::new(priv_set);
            }
            node.state_vars = std::sync::Arc::clone(&self.schema.state_var_types);
            node.env_vars = std::sync::Arc::clone(&self.schema.env_var_types);
            node.preverified_port_types = Some(std::sync::Arc::clone(
                &self.templates.preverified_port_types,
            ));
            node.preverified_ports = preverified_ports;
            node.port_table = Some(std::sync::Arc::clone(&self.schema.port_table));
            if let Some(t) = span_full_text {
                node.text_content = Some(t);
                node.text_spans = span_text_spans;
                node.inline_boxes = span_inline_boxes;
            }
            node.port_types = node_port_types;
            node.ports = rewritten_ports;
        }

        let pag_port_expr = self
            .doc
            .get_node(self.ctx.comp_node_id)
            .and_then(|n| n.ports.get("pagination"))
            .cloned();
        let pagination_spec = merge_pagination_specs(
            self.body_pagination_node_id,
            pag_port_expr.as_ref(),
            self.doc,
            false,
        );
        if pagination_spec.breakable {
            let inst_children = self.instantiated_children_ids.borrow();
            let all_ch = &self.doc.nodes[self.ctx.comp_node_id.0].children;
            check_unsupported_breakable_chrome(
                self.ctx.comp_node_id,
                comp_def.name.as_str(),
                self.instance.span,
                all_ch,
                &inst_children,
                self.doc,
            )?;
        }
        self.doc
            .get_node_mut(self.ctx.comp_node_id)
            .unwrap()
            .pagination = pagination_spec;
        super::structural_match::attach_keyed_state_host_if_needed(
            self.doc,
            self.ctx.comp_node_id,
            self.instance.span,
        )?;
        Ok(())
    }

    fn expand_body_match(
        &mut self,
        smatch: &crate::ast::StructuralMatchNode,
        let_name: Option<(&Ident, Option<&crate::ast::TypeRef>)>,
    ) -> Result<(), CompileError> {
        let header = {
            let scope_borrow = self.local_scope.borrow();
            let inst_borrow = self.instantiated_children_ids.borrow();
            let scope_ctx = ScopeContext::from_instance(
                self.ctx,
                &self.doc.nodes,
                &scope_borrow,
                &self.internal_body_env_scope,
                self.node_fonts,
                &inst_borrow,
            )
            .with_children(&inst_borrow, self.num_consumer_children)
            .with_shadowed_ports(Some(&self.schema.comp_shadowed_ports))
            .with_enclosing_component(Some(self.ctx.comp_node_id))
            .with_self_target(SelfTarget::ComponentDirective(self.ctx.comp_node_id))
            .with_comp_state(Some(&self.comp_ports), Some(&self.schema.declared_state_names));
            super::structural_match::rewrite_match_header(smatch, &scope_ctx)?
        };
        let analyzed = super::structural_match::analyze_match_site(
            smatch,
            header,
            self.ctx.enums,
            self.doc,
            Some(self.ctx.comp_node_id),
        )?;

        if let Some(single_ast_idx) = analyzed.specialized_single_arm {
            let saved_scope = self.local_scope.borrow().clone();
            let saved_env = self.internal_body_env_scope.clone();
            let saved_children_env = self.children_env_scope.clone();
            let saved_children_dirty = self.children_env_scope_dirty;
            let start_all_len = self.all_children_ids.len();

            for item in &smatch.arms[single_ast_idx].body {
                self.expand_body_match_item(item)?;
            }

            let emitted: Vec<NodeId> = self.all_children_ids[start_all_len..].to_vec();
            *self.local_scope.borrow_mut() = saved_scope;
            self.internal_body_env_scope = saved_env;
            self.children_env_scope = saved_children_env;
            self.children_env_scope_dirty = saved_children_dirty;

            if let Some((lname, type_ann)) = let_name {
                if emitted.len() != 1 {
                    return Err(CompileError::IncompatibleMatchPortInterface {
                        message: format!(
                            "\\let-bound structural \\match requires every arm to evaluate to 1 element, found {}",
                            emitted.len()
                        ),
                        span: smatch.arms[single_ast_idx].span,
                    });
                }
                if let Some(ty) = type_ann {
                    let n = &self.doc.nodes[emitted[0].0];
                    validate_node_type_annotation(
                        n.name.as_str(),
                        n.span,
                        Some(ty),
                        self.ctx.enums,
                        self.registry,
                    )?;
                }
                self.doc.get_node_mut(emitted[0]).unwrap().var_name =
                    Some(lname.as_str().to_string());
                self.local_scope
                    .borrow_mut()
                    .insert(lname.name, LexicalBinding::Node(emitted[0]));
                self.scope_mutated_in_body = true;
            }
            return Ok(());
        }

        let prev_before = self.last_child_id;
        let mut arm_roots = Vec::with_capacity(analyzed.reachable_arms.len());

        for &(ast_idx, arm_id, arm_guard) in &analyzed.reachable_arms {
            let saved_guard = self.doc.active_expand_guard;
            self.doc.active_expand_guard = arm_guard;
            let start_node_idx = self.doc.nodes.len();
            let start_all_len = self.all_children_ids.len();
            let saved_last = self.last_child_id;
            let saved_scope = self.local_scope.borrow().clone();
            let saved_env = self.internal_body_env_scope.clone();
            let saved_children_env = self.children_env_scope.clone();
            let saved_children_dirty = self.children_env_scope_dirty;

            self.last_child_id = prev_before;
            let mut res = Ok(());
            for item in &smatch.arms[ast_idx].body {
                if let Err(e) = self.expand_body_match_item(item) {
                    res = Err(e);
                    break;
                }
            }

            self.doc.active_expand_guard = saved_guard;
            *self.local_scope.borrow_mut() = saved_scope;
            self.internal_body_env_scope = saved_env;
            self.children_env_scope = saved_children_env;
            self.children_env_scope_dirty = saved_children_dirty;
            self.last_child_id = saved_last;
            res?;

            super::structural_match::stamp_arm_nodes_guard(
                self.doc,
                start_node_idx,
                analyzed.parent_guard,
                arm_guard,
            );
            let emitted: Vec<NodeId> = self.all_children_ids[start_all_len..].to_vec();
            arm_roots.push((arm_id, emitted));
        }

        super::structural_match::wire_match_slot_ports(
            self.doc,
            analyzed.site_id,
            analyzed.slot_node_id,
            &arm_roots,
            prev_before,
            let_name.is_some(),
            smatch.span,
        )?;

        if let Some((lname, _type_ann)) = let_name {
            self.doc.get_node_mut(analyzed.slot_node_id).unwrap().var_name =
                Some(lname.as_str().to_string());
            self.local_scope
                .borrow_mut()
                .insert(lname.name, LexicalBinding::Node(analyzed.slot_node_id));
            self.scope_mutated_in_body = true;
        }
        self.all_children_ids.push(analyzed.slot_node_id);
        self.last_child_id = Some(analyzed.slot_node_id);
        Ok(())
    }

    fn expand_body_match_item(&mut self, item: &ComponentBodyItem) -> Result<(), CompileError> {
        match item {
            ComponentBodyItem::Let(l) => self.expand_body_let(l),
            ComponentBodyItem::Env(e) => self.expand_body_env(e),
            ComponentBodyItem::Node(n) => self.expand_body_node(n),
            ComponentBodyItem::Children(d) => self.expand_body_children(d),
            ComponentBodyItem::Match(nested) => self.expand_body_match(nested, None),
            ComponentBodyItem::Assert(assert_dir) => {
                let mut deferred = Vec::new();
                let scope_borrow = self.local_scope.borrow();
                let inst_borrow = self.instantiated_children_ids.borrow();
                let scope_ctx = ScopeContext::from_instance(
                    self.ctx,
                    &self.doc.nodes,
                    &scope_borrow,
                    &self.internal_body_env_scope,
                    self.node_fonts,
                    &inst_borrow,
                )
                .with_children(&inst_borrow, self.num_consumer_children)
                .with_shadowed_ports(Some(&self.schema.comp_shadowed_ports))
                .with_enclosing_component(Some(self.ctx.comp_node_id))
                .with_self_target(SelfTarget::ComponentDirective(self.ctx.comp_node_id))
                .with_comp_state(Some(&self.comp_ports), Some(&self.schema.declared_state_names));
                let const_env = HashMap::new();
                eval_or_defer_assert_directive(
                    self.ctx.comp_node_id,
                    assert_dir,
                    &scope_ctx,
                    &const_env,
                    Some(&scope_borrow),
                    self.doc.defer_non_structural_asserts,
                    &mut deferred,
                )?;
                drop(scope_borrow);
                drop(inst_borrow);
                for la in deferred {
                    self.doc.push_layout_assert(la);
                }
                Ok(())
            }
            ComponentBodyItem::Alias(_)
            | ComponentBodyItem::State(_)
            | ComponentBodyItem::Text(_)
            | ComponentBodyItem::InlineExpr(_)
            | ComponentBodyItem::ParagraphBreak(_) => Ok(()),
        }
    }
}

/// Expands a component instance, wiring parameters, component body, and consumer children.
#[allow(clippy::too_many_arguments)]
pub(super) fn expand_component_instance(
    ctx: &InstanceContext<'_>,
    instance: &ElementNode,
    comp_def: &ComponentDef,
    registry: &HashMap<String, Vec<ComponentDef>>,
    doc: &mut ExpandedDocument,
    lexical_scope: &RefCell<HashMap<Symbol, LexicalBinding>>,
    caller_env_scope: &HashMap<String, EnvEntry>,
    node_fonts: &mut HashMap<NodeId, NodeId>,
) -> Result<(), CompileError> {
    let instantiated_children_ids = RefCell::new(Vec::new());
    let mut expander = ComponentExpander::new(
        ctx,
        instance,
        comp_def,
        registry,
        doc,
        lexical_scope,
        caller_env_scope,
        node_fonts,
        &instantiated_children_ids,
    )?;

    expander.resolve_parameters()?;
    expander.collect_consumer_children()?;
    expander.init_scopes_and_preresolve()?;
    expander.expand_body()?;

    let (mut rewritten_ports, mut authored_port_overrides) = expander.rewrite_and_alias_ports()?;

    expander.apply_post_processing_and_spatial_aliases(
        &mut rewritten_ports,
        &mut authored_port_overrides,
    );
    expander.resolve_aggregations_and_assertions(&mut rewritten_ports)?;
    expander.finish(rewritten_ports, authored_port_overrides)?;

    Ok(())
}

fn compute_initial_component_breakable(
    comp_ports: &HashMap<String, Expr>,
    comp_def: &ComponentDef,
    doc: &ExpandedDocument,
) -> bool {
    if let Some(pag_expr) = comp_ports.get("pagination") {
        if let Some(pag_id) = resolve_pagination_node_id(pag_expr, doc) {
            if let Some(pag_node) = doc.get_node(pag_id) {
                if pag_node.authored_ports.contains_key("breakable") {
                    return resolve_pagination_spec_from_node(doc, pag_id, false).breakable;
                }
            }
        }
    }
    for item in &comp_def.body {
        if let ComponentBodyItem::Let(l) = item {
            if l.name.as_str() == "pagination" {
                if let Some(LetValue::Node(elem)) = &l.value {
                    for p in &elem.ports {
                        if p.name.as_str() == "breakable" {
                            if let Expr::Literal(Literal::Bool(b, _)) = &p.expr {
                                return *b;
                            }
                        }
                    }
                }
            }
        }
    }
    false
}

fn check_unsupported_breakable_chrome(
    comp_node_id: NodeId,
    comp_name: &str,
    span: crate::span::Span,
    all_children_ids: &[NodeId],
    instantiated_child_ids: &[NodeId],
    doc: &ExpandedDocument,
) -> Result<(), CompileError> {
    let mut chrome_roots: Vec<(NodeId, Expr)> = Vec::new();
    for &cid in all_children_ids {
        let Some(child) = doc.get_node(cid) else {
            continue;
        };
        if !child.is_component && child.parent == Some(comp_node_id) {
            if child.name == "Rect" {
                if let Some(h) = child.ports.get("height") {
                    chrome_roots.push((cid, h.clone()));
                }
            } else if child.name == "Line" {
                if let Some(y2) = child.ports.get("y2") {
                    chrome_roots.push((cid, y2.clone()));
                }
            }
        }
    }
    if chrome_roots.is_empty() {
        return Ok(());
    }
    let inst_set: std::collections::HashSet<NodeId> = instantiated_child_ids.iter().copied().collect();
    for (owner_cid, expr) in chrome_roots {
        let mut queue = std::collections::VecDeque::new();
        for dep in crate::compiler::graph::extract_var_dependencies_for_node(&expr, owner_cid) {
            queue.push_back(dep);
        }
        let mut visited = std::collections::HashSet::new();
        while let Some(dep) = queue.pop_front() {
            if !visited.insert(dep) {
                continue;
            }
            if dep.node == comp_node_id && matches!(dep.port.as_str(), "height" | "bottom") {
                return Err(CompileError::UnsupportedBreakableChrome {
                    component: comp_name.to_string(),
                    span,
                });
            }
            if dep.port.agg_child_of_node().is_some()
                || (inst_set.contains(&dep.node) && dep.node != owner_cid)
            {
                return Err(CompileError::UnsupportedBreakableChrome {
                    component: comp_name.to_string(),
                    span,
                });
            }
            if let Some(dep_node) = doc.get_node(dep.node) {
                if let Some(next_expr) = dep_node.ports.get(dep.port.as_str()) {
                    for next_dep in crate::compiler::graph::extract_var_dependencies_for_node(
                        next_expr,
                        dep.node,
                    ) {
                        queue.push_back(next_dep);
                    }
                }
            }
        }
    }
    Ok(())
}
