use crate::ast::{
    BinaryExpr, BinaryOp, CallExpr, ComponentDef, ComponentKind, DistanceUnit, ElementNode,
    EnumDef, Expr, Ident, Literal, MemberAccessExpr, ParamDef, TypeRef,
};
use crate::compiler::error::CompileError;
use crate::compiler::expand::builtins::{
    apply_inline_origin_defaults, default_builtin_port_type, BuiltinChildren, BuiltinDefault,
    BuiltinPrimitive, PrimitiveExpandState, DEFAULT_OPACITY,
};
use crate::compiler::expand::context::{EnvEntry, ScopeContext};
use crate::compiler::expand::rewrite::rewrite_expr;
use crate::compiler::expand::text_flow::{accumulate_text_child, is_allowed_in_single_text};
use crate::compiler::expand::typecheck::StaticType;
use crate::compiler::expanded::{ExpandedDocument, NodeId};
use crate::compiler::text::{InlineBoxSpan, TextSpan};
use crate::span::Span;
use std::collections::HashMap;

pub struct TextPrimitive;

impl BuiltinPrimitive for TextPrimitive {
    fn name(&self) -> &'static str {
        "Text"
    }

    fn forwards_font_to_content_env(&self) -> bool {
        true
    }

    fn register_types(
        &self,
        enums: &mut HashMap<String, EnumDef>,
        registry: &mut HashMap<String, Vec<ComponentDef>>,
        span: Span,
    ) {
        enums.entry("TextEnd".to_string()).or_insert_with(|| EnumDef {
            visibility: crate::ast::Visibility::Export,
            name: Ident::new("TextEnd", span),
            variants: vec![
                Ident::new("Baseline", span),
                Ident::new("Descender", span),
                Ident::new("GapBottom", span),
                Ident::new("LineHeight", span),
            ],
            span,
        });
        enums
            .entry("TextStart".to_string())
            .or_insert_with(|| EnumDef {
                visibility: crate::ast::Visibility::Export,
                name: Ident::new("TextStart", span),
                variants: vec![
                    Ident::new("Capital", span),
                    Ident::new("Ascender", span),
                    Ident::new("EmTop", span),
                    Ident::new("LineHeight", span),
                ],
                span,
            });
        registry
            .entry("TextBounds".to_string())
            .or_insert_with(|| {
                vec![ComponentDef {
                    visibility: crate::ast::Visibility::Export,
                    kind: ComponentKind::Component,
                    name: Ident::new("TextBounds", span),
                    params: vec![
                        ParamDef {
                            name: Ident::new("start_at", span),
                            type_annotation: Some(TypeRef {
                                name: Ident::new("TextStart", span),
                                span,
                            }),
                            default_edge: Some(Expr::MemberAccess(MemberAccessExpr {
                                target: std::sync::Arc::new(Expr::Ident(Ident::new("TextStart", span))),
                                member: Ident::new("Capital", span),
                                span,
                            })),
                            is_env: false,
                            span,
                        },
                        ParamDef {
                            name: Ident::new("end_at", span),
                            type_annotation: Some(TypeRef {
                                name: Ident::new("TextEnd", span),
                                span,
                            }),
                            default_edge: Some(Expr::MemberAccess(MemberAccessExpr {
                                target: std::sync::Arc::new(Expr::Ident(Ident::new("TextEnd", span))),
                                member: Ident::new("Baseline", span),
                                span,
                            })),
                            is_env: false,
                            span,
                        },
                    ],
                    body: Vec::new(),
                    span,
                    schema_cache: Default::default(),
                }]
            });
    }

    fn output_aliases(&self) -> &'static [&'static str] {
        &["height", "baseline_offset"]
    }

    fn required_port_sets(&self) -> &'static [&'static [&'static str]] {
        &[&["x", "y"], &["x", "baseline"]]
    }

    fn default_port_sets(&self) -> &'static [&'static [(&'static str, BuiltinDefault)]] {
        const TEXT_DEFAULTS: &[(&str, BuiltinDefault)] = &[
            ("width", BuiltinDefault::Unset),
            ("underline", BuiltinDefault::Bool(false)),
            ("selectable", BuiltinDefault::Bool(true)),
            ("z", BuiltinDefault::Integer(0)),
            ("pagination", BuiltinDefault::Expr("\\Pagination(breakable: true)")),
            ("cursor", BuiltinDefault::String("Default")),
            ("opacity", BuiltinDefault::Float(DEFAULT_OPACITY)),
            ("name", BuiltinDefault::String("")),
            ("path", BuiltinDefault::String("")),
            ("id", BuiltinDefault::String("")),
        ];
        &[TEXT_DEFAULTS, TEXT_DEFAULTS]
    }

    fn children_cardinality(&self) -> BuiltinChildren {
        BuiltinChildren::Multiple
    }

    fn accepted_ports(&self) -> &'static [&'static str] {
        &[
            "x",
            "y",
            "width",
            "z",
            "baseline",
            "font",
            "paragraph_style",
            "underline",
            "selectable",
            "text_bounds",
            "lang",
            "clip",
            "pagination",
            "cursor",
            "opacity",
            "name",
            "path",
            "id",
        ]
    }

    fn accepts_event_handlers(&self) -> bool {
        true
    }

    fn port_type(&self, port_name: &str) -> Option<StaticType> {
        match port_name {
            "baseline" | "baseline_offset" | "indent" | "word_spacing" | "min_width" => {
                Some(StaticType::Distance)
            }
            "lang" => Some(StaticType::String),
            "align" => Some(StaticType::Enum("Align".to_string())),
            "line_break" => Some(StaticType::Enum("LineBreak".to_string())),
            "hyphens" => Some(StaticType::Enum("Hyphens".to_string())),
            "overflow_wrap" => Some(StaticType::Enum("OverflowWrap".to_string())),
            "paragraph_style" => Some(StaticType::Node("ParagraphStyle".to_string())),
            "underline" | "selectable" => Some(StaticType::Boolean),
            "text_bounds" => Some(StaticType::Node("TextBounds".to_string())),
            _ => default_builtin_port_type(port_name),
        }
    }

    fn validate_content_child(
        &self,
        child_elem: &ElementNode,
        registry: &HashMap<String, Vec<ComponentDef>>,
    ) -> Result<(), CompileError> {
        if !is_allowed_in_single_text(child_elem, registry) {
            return Err(CompileError::Custom {
                message: format!(
                    "Block component '{}' cannot be placed inside \\Text; only plain text, \\Span, and \\InlineBox are allowed",
                    child_elem.name.as_str()
                ),
                span: child_elem.span,
            });
        }
        Ok(())
    }

    fn on_paragraph_break(&self, span: Span) -> Result<(), CompileError> {
        Err(CompileError::Custom {
            message: "Paragraph break (blank line) is not permitted inside single \\Text element"
                .to_string(),
            span,
        })
    }

    fn on_content_text(&self, text: &str, full_text: &mut String, text_spans: &mut Vec<TextSpan>) {
        let start = full_text.len();
        full_text.push_str(text);
        let end = full_text.len();
        text_spans.push(TextSpan::new(start..end));
    }

    fn on_content_child(
        &self,
        doc: &mut ExpandedDocument,
        node_id: NodeId,
        child_id: NodeId,
        child_elem: &ElementNode,
        full_text: &mut String,
        text_spans: &mut Vec<TextSpan>,
        inline_boxes: &mut Vec<InlineBoxSpan>,
        apply_own_style: bool,
    ) {
        if child_elem.name.as_str() != "Font" {
            accumulate_text_child(
                doc,
                node_id,
                child_id,
                child_elem,
                full_text,
                text_spans,
                inline_boxes,
                apply_own_style,
            );
        }
    }

    fn finish_content(
        &self,
        node_id: NodeId,
        doc: &mut ExpandedDocument,
        full_text: String,
        text_spans: Vec<TextSpan>,
        inline_boxes: Vec<InlineBoxSpan>,
    ) {
        if !full_text.is_empty() || !inline_boxes.is_empty() || !text_spans.is_empty() {
            doc.nodes[node_id.0].text_content = Some(full_text);
            doc.nodes[node_id.0].text_spans = text_spans;
            doc.nodes[node_id.0].inline_boxes = inline_boxes;
        } else if let Some(tc) = &doc.nodes[node_id.0].text_content {
            doc.nodes[node_id.0].text_spans = vec![TextSpan::new(0..tc.len())];
        }
    }

    fn scope_ports(&self) -> Vec<String> {
        vec![
            "x".to_string(),
            "y".to_string(),
            "width".to_string(),
            "height".to_string(),
            "z".to_string(),
            "left".to_string(),
            "top".to_string(),
            "right".to_string(),
            "bottom".to_string(),
            "clip".to_string(),
            "name".to_string(),
            "path".to_string(),
            "font".to_string(),
            "align".to_string(),
            "indent".to_string(),
            "line_break".to_string(),
            "word_spacing".to_string(),
            "space_stretch".to_string(),
            "space_shrink".to_string(),
            "tolerance".to_string(),
            "hyphen_penalty".to_string(),
            "line_penalty".to_string(),
            "flagged_demerits".to_string(),
            "fitness_demerits".to_string(),
            "sentence_space".to_string(),
            "looseness".to_string(),
            "min_width".to_string(),
            "hyphens".to_string(),
            "overflow_wrap".to_string(),
            "lang".to_string(),
            "paragraph_style".to_string(),
            "baseline".to_string(),
            "start_at".to_string(),
            "end_at".to_string(),
            "text_bounds".to_string(),
        ]
    }

    fn finalize_ports(&self, state: &mut PrimitiveExpandState<'_, '_>) -> Result<(), CompileError> {
        validate_and_resolve_text_bounds(state)?;
        validate_and_resolve_paragraph_style(state)?;
        validate_and_resolve_lang(state)?;
        resolve_text_font(state)?;

        let elem = state.elem;
        let node_id = state.node_id;
        let self_ident = Expr::Ident(Ident::from_node(node_id, elem.span));
        let (size_expr, weight_expr, font_expr, start_at_expr) =
            build_text_font_metric_refs(state, &self_ident);

        resolve_baseline_and_y(
            state,
            &self_ident,
            &size_expr,
            &weight_expr,
            &font_expr,
            &start_at_expr,
        );
        apply_inline_origin_defaults(state);

        if !state.ports.contains_key("x") {
            return Err(CompileError::MissingPort {
                node: "Text".to_string(),
                port: "x".to_string(),
                span: elem.span,
            });
        }
        if !state.ports.contains_key("y") {
            return Err(CompileError::MissingPort {
                node: "Text".to_string(),
                port: "y".to_string(),
                span: elem.span,
            });
        }

        if !state.ports.contains_key("__text") {
            if let Some(synth_expr) = synthesize_dynamic_inline_text_expr(state.doc, node_id, elem.span) {
                state.ports.insert("__text".to_string(), synth_expr);
            }
        }

        let (span_style_args, unique_span_nodes) = collect_span_and_inline_box_style_args(
            state,
            &size_expr,
            &weight_expr,
            &font_expr,
        );

        resolve_text_dimensions(state, &span_style_args)?;

        synthesize_span_and_inline_box_metrics(
            state,
            &self_ident,
            &size_expr,
            &weight_expr,
            &font_expr,
            &start_at_expr,
            &span_style_args,
            unique_span_nodes,
        );

        Ok(())
    }

    fn overload_params(&self, state: &PrimitiveExpandState<'_, '_>) -> Vec<String> {
        if state.is_inline_span {
            Vec::new()
        } else {
            let mut params = vec!["x".to_string()];
            let used_baseline = state.elem.ports.iter().any(|p| p.name.as_str() == "baseline")
                && !state.elem.ports.iter().any(|p| p.name.as_str() == "y");
            params.push(if used_baseline { "baseline" } else { "y" }.to_string());
            params.push("font".to_string());
            params
        }
    }
}

/// Builds a concatenated string `__text` expression when a `\Text` node embeds inline
/// `\( ... )` dynamic expressions (either directly or inside nested `\Span` children).
fn synthesize_dynamic_inline_text_expr(
    doc: &ExpandedDocument,
    node_id: NodeId,
    span: Span,
) -> Option<Expr> {
    let node = doc.get_node(node_id)?;
    let mut placeholders: Vec<(usize, NodeId, String)> = Vec::new();
    for ts in &node.text_spans {
        if let Some((owner_id, ref port_name)) = ts.dynamic_text_port {
            placeholders.push((ts.range.start, owner_id, port_name.clone()));
        }
    }
    if placeholders.is_empty() {
        return None;
    }

    let base = node.text_content.as_deref().unwrap_or("");
    let mut acc: Option<Expr> = None;
    let mut push_part = |part: Expr| {
        acc = Some(match acc.take() {
            None => part,
            Some(prev) => Expr::Binary(BinaryExpr {
                op: BinaryOp::Add,
                left: std::sync::Arc::new(prev),
                right: std::sync::Arc::new(part),
                span,
            }),
        });
    };

    let mut cursor = 0usize;
    for (pos, owner_id, port_name) in placeholders {
        let clamped = pos.min(base.len()).max(cursor);
        if clamped > cursor {
            push_part(Expr::Literal(Literal::String(
                base[cursor..clamped].to_string(),
                span,
            )));
        }
        cursor = clamped;
        let dyn_access = Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(Expr::Ident(Ident::from_node(owner_id, span))),
            member: Ident::new(port_name, span),
            span,
        });
        push_part(dyn_access);
    }
    if cursor < base.len() {
        push_part(Expr::Literal(Literal::String(
            base[cursor..].to_string(),
            span,
        )));
    }
    Some(acc.unwrap_or_else(|| Expr::Literal(Literal::String(String::new(), span))))
}

/// Validates explicit `paragraph_style`, resolves ambient `env paragraph_style`, and synthesizes `align`/`indent`.
fn validate_and_resolve_paragraph_style(
    state: &mut PrimitiveExpandState<'_, '_>,
) -> Result<(), CompileError> {
    let elem = state.elem;
    let node_id = state.node_id;
    let ctx = state.ctx;

    if let Some(Expr::Literal(lit)) = state.ports.get("paragraph_style") {
        return Err(CompileError::TypeMismatch {
            expected: "ParagraphStyle".to_string(),
            actual: lit.type_name().to_string(),
            span: lit.span(),
        });
    }

    if !state.ports.contains_key("paragraph_style") {
        if let Some(EnvEntry::Bound(env_expr)) = ctx.env_scope.get("paragraph_style") {
            let empty_children: [NodeId; 0] = [];
            let enclosing_children_borrow =
                ctx.enclosing_instantiated_children.map(|c| c.borrow());
            let enclosing_child_ids: &[NodeId] = match &enclosing_children_borrow {
                Some(b) => b.as_slice(),
                None => &empty_children,
            };
            let lexical_borrow = ctx.lexical_scope.borrow();
            let scope_ctx = ScopeContext::from_element(
                node_id,
                ctx,
                &state.doc.nodes,
                &lexical_borrow,
                state.node_fonts,
                enclosing_child_ids,
            );
            if let Ok(rewritten) = rewrite_expr(env_expr, &scope_ctx) {
                state
                    .ports
                    .insert("paragraph_style".to_string(), rewritten.clone());
                state
                    .authored_ports
                    .insert("paragraph_style".to_string(), rewritten);
            }
        }
    }

    if let Some(ps_target) = state.ports.get("paragraph_style").cloned() {
        for &pname in crate::compiler::expand::builtins::paragraph_style::PARAGRAPH_STYLE_PORTS {
            let member_expr = Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(ps_target.clone()),
                member: Ident::new(pname, elem.span),
                span: elem.span,
            });
            state.ports.insert(pname.to_string(), member_expr);
        }
    } else {
        for &pname in crate::compiler::expand::builtins::paragraph_style::PARAGRAPH_STYLE_PORTS {
            state.ports.insert(
                pname.to_string(),
                crate::compiler::expand::builtins::paragraph_style::default_paragraph_style_port_expr(
                    pname,
                    elem.span,
                ),
            );
        }
    }

    Ok(())
}

/// Resolves `env lang: String` on `\Text`, inheriting from `\env lang` or defaulting to `"en-US"`.
fn validate_and_resolve_lang(
    state: &mut PrimitiveExpandState<'_, '_>,
) -> Result<(), CompileError> {
    let elem = state.elem;
    let node_id = state.node_id;
    let ctx = state.ctx;

    if let Some(Expr::Literal(lit)) = state.ports.get("lang") {
        if !matches!(lit, Literal::String(_, _)) {
            return Err(CompileError::TypeMismatch {
                expected: "String".to_string(),
                actual: lit.type_name().to_string(),
                span: lit.span(),
            });
        }
    }

    if !state.ports.contains_key("lang") {
        if let Some(EnvEntry::Bound(env_expr)) = ctx.env_scope.get("lang") {
            let empty_children: [NodeId; 0] = [];
            let enclosing_children_borrow =
                ctx.enclosing_instantiated_children.map(|c| c.borrow());
            let enclosing_child_ids: &[NodeId] = match &enclosing_children_borrow {
                Some(b) => b.as_slice(),
                None => &empty_children,
            };
            let lexical_borrow = ctx.lexical_scope.borrow();
            let scope_ctx = ScopeContext::from_element(
                node_id,
                ctx,
                &state.doc.nodes,
                &lexical_borrow,
                state.node_fonts,
                enclosing_child_ids,
            );
            if let Ok(rewritten) = rewrite_expr(env_expr, &scope_ctx) {
                state.ports.insert("lang".to_string(), rewritten.clone());
                state.authored_ports.insert("lang".to_string(), rewritten);
            }
        }
    }

    if !state.ports.contains_key("lang") {
        state.ports.insert(
            "lang".to_string(),
            Expr::Literal(Literal::String("en-US".to_string(), elem.span)),
        );
    }

    Ok(())
}

/// Resolves `font` port type on `\Text` and resolves `text_bounds` -> `start_at`/`end_at`.
fn validate_and_resolve_text_bounds(
    state: &mut PrimitiveExpandState<'_, '_>,
) -> Result<(), CompileError> {
    let elem = state.elem;
    let node_id = state.node_id;
    let ctx = state.ctx;

    if let Some(Expr::Literal(lit)) = state.ports.get("font") {
        return Err(CompileError::TypeMismatch {
            expected: "Font".to_string(),
            actual: lit.type_name().to_string(),
            span: lit.span(),
        });
    }

    if !state.ports.contains_key("text_bounds") {
        if let Some(EnvEntry::Bound(env_expr)) = ctx.env_scope.get("text_bounds") {
            let empty_children: [NodeId; 0] = [];
            let enclosing_children_borrow =
                ctx.enclosing_instantiated_children.map(|c| c.borrow());
            let enclosing_child_ids: &[NodeId] = match &enclosing_children_borrow {
                Some(b) => b.as_slice(),
                None => &empty_children,
            };
            let lexical_borrow = ctx.lexical_scope.borrow();
            let scope_ctx = ScopeContext::from_element(
                node_id,
                ctx,
                &state.doc.nodes,
                &lexical_borrow,
                state.node_fonts,
                enclosing_child_ids,
            );
            if let Ok(rewritten) = rewrite_expr(env_expr, &scope_ctx) {
                state
                    .ports
                    .insert("text_bounds".to_string(), rewritten.clone());
                state
                    .authored_ports
                    .insert("text_bounds".to_string(), rewritten);
            }
        }
    }

    if let Some(tb_target) = state.ports.get("text_bounds").cloned() {
        let start_at_from_tb = Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(tb_target.clone()),
            member: Ident::new("start_at", elem.span),
            span: elem.span,
        });
        let end_at_from_tb = Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(tb_target),
            member: Ident::new("end_at", elem.span),
            span: elem.span,
        });
        state
            .ports
            .insert("start_at".to_string(), start_at_from_tb.clone());
        state
            .authored_ports
            .insert("start_at".to_string(), start_at_from_tb);
        state
            .ports
            .insert("end_at".to_string(), end_at_from_tb.clone());
        state
            .authored_ports
            .insert("end_at".to_string(), end_at_from_tb);
    } else {
        let default_start_at = Expr::Literal(Literal::Enum(
            "TextStart".to_string(),
            "Capital".to_string(),
            elem.span,
        ));
        state
            .ports
            .insert("start_at".to_string(), default_start_at.clone());
        state
            .authored_ports
            .insert("start_at".to_string(), default_start_at);
        let default_end_at = Expr::Literal(Literal::Enum(
            "TextEnd".to_string(),
            "Baseline".to_string(),
            elem.span,
        ));
        state
            .ports
            .insert("end_at".to_string(), default_end_at.clone());
        state
            .authored_ports
            .insert("end_at".to_string(), default_end_at);
    }

    Ok(())
}

/// Ensures `font` is resolved on `\Text` (inheriting from parent `\Text` when inline).
fn resolve_text_font(state: &mut PrimitiveExpandState<'_, '_>) -> Result<(), CompileError> {
    if state.font_node_id.is_none() {
        if let Some(parent) = state.ctx.parent_id {
            if state
                .doc
                .get_node(parent)
                .is_some_and(|n| n.name == "Text")
            {
                if let Some(&pfid) = state.node_fonts.get(&parent) {
                    state.font_node_id = Some(pfid);
                    state.node_fonts.insert(state.node_id, pfid);
                    state.doc.get_node_mut(state.node_id).unwrap().font = Some(pfid);
                }
            }
        }
    }

    if state.font_node_id.is_none() && !state.ports.contains_key("font") {
        return Err(CompileError::MissingPort {
            node: "Text".to_string(),
            port: "font".to_string(),
            span: state.elem.span,
        });
    }

    Ok(())
}

fn build_text_font_metric_refs(
    state: &PrimitiveExpandState<'_, '_>,
    self_ident: &Expr,
) -> (Expr, Expr, Expr, Expr) {
    let span = state.elem.span;
    let font_target = state
        .font_node_id
        .or_else(|| state.node_fonts.get(&state.node_id).copied())
        .map(|fid| Expr::Ident(Ident::from_node(fid, span)))
        .or_else(|| state.ports.get("font").cloned());

    let (size_expr, weight_expr, font_expr) = if let Some(target) = font_target {
        (
            Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(target.clone()),
                member: Ident::new("size", span),
                span,
            }),
            Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(target.clone()),
                member: Ident::new("weight", span),
                span,
            }),
            Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(target),
                member: Ident::new("family", span),
                span,
            }),
        )
    } else {
        (
            Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, span)),
            Expr::Literal(Literal::Integer(400, span)),
            Expr::Literal(Literal::String(String::new(), span)),
        )
    };

    let start_at_expr = if state.ports.contains_key("start_at") {
        Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(self_ident.clone()),
            member: Ident::new("start_at", span),
            span,
        })
    } else {
        Expr::Literal(Literal::Enum(
            "TextStart".to_string(),
            "Capital".to_string(),
            span,
        ))
    };

    (size_expr, weight_expr, font_expr, start_at_expr)
}

fn build_text_line_height_arg(state: &PrimitiveExpandState<'_, '_>) -> Expr {
    let span = state.elem.span;
    if let Some(fid) = state
        .font_node_id
        .or_else(|| state.node_fonts.get(&state.node_id).copied())
    {
        if state
            .doc
            .get_node(fid)
            .is_some_and(|fn_node| fn_node.authored_ports.contains_key("line_height"))
        {
            let font_ident = Expr::Ident(Ident::from_node(fid, span));
            return Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(font_ident),
                member: Ident::new("line_height", span),
                span,
            });
        }
    }
    Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, span))
}

fn build_text_letter_spacing_arg(state: &PrimitiveExpandState<'_, '_>) -> Expr {
    let span = state.elem.span;
    if let Some(fid) = state
        .font_node_id
        .or_else(|| state.node_fonts.get(&state.node_id).copied())
    {
        if state
            .doc
            .get_node(fid)
            .is_some_and(|fn_node| fn_node.ports.contains_key("letter_spacing"))
        {
            let font_ident = Expr::Ident(Ident::from_node(fid, span));
            return Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(font_ident),
                member: Ident::new("letter_spacing", span),
                span,
            });
        }
    }
    Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, span))
}

fn build_text_small_caps_arg(state: &PrimitiveExpandState<'_, '_>) -> Expr {
    let span = state.elem.span;
    if let Some(fid) = state
        .font_node_id
        .or_else(|| state.node_fonts.get(&state.node_id).copied())
    {
        if state
            .doc
            .get_node(fid)
            .is_some_and(|fn_node| fn_node.ports.contains_key("small_caps"))
        {
            let font_ident = Expr::Ident(Ident::from_node(fid, span));
            return Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(font_ident),
                member: Ident::new("small_caps", span),
                span,
            });
        }
    }
    Expr::Literal(Literal::Bool(false, span))
}

fn build_text_italic_arg(state: &PrimitiveExpandState<'_, '_>) -> Expr {
    let span = state.elem.span;
    if let Some(fid) = state
        .font_node_id
        .or_else(|| state.node_fonts.get(&state.node_id).copied())
    {
        if state
            .doc
            .get_node(fid)
            .is_some_and(|fn_node| fn_node.ports.contains_key("italic"))
        {
            let font_ident = Expr::Ident(Ident::from_node(fid, span));
            return Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(font_ident),
                member: Ident::new("italic", span),
                span,
            });
        }
    }
    Expr::Literal(Literal::Bool(false, span))
}

/// Builds the 14 paragraph layout option arguments (matching `ParagraphLayoutOptions` order)
/// referencing synthesized ports on `self_ident`.
fn build_paragraph_layout_option_args(
    state: &PrimitiveExpandState<'_, '_>,
    self_ident: &Expr,
) -> Vec<Expr> {
    let span = state.elem.span;
    let opt_ports = [
        "line_break",
        "word_spacing",
        "space_stretch",
        "space_shrink",
        "tolerance",
        "hyphen_penalty",
        "line_penalty",
        "flagged_demerits",
        "fitness_demerits",
        "sentence_space",
        "looseness",
        "hyphens",
        "overflow_wrap",
        "lang",
    ];
    opt_ports
        .iter()
        .map(|&pname| {
            if state.ports.contains_key(pname) {
                Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(self_ident.clone()),
                    member: Ident::new(pname, span),
                    span,
                })
            } else if pname == "lang" {
                Expr::Literal(Literal::String("en-US".to_string(), span))
            } else {
                crate::compiler::expand::builtins::paragraph_style::default_paragraph_style_port_expr(
                    pname, span,
                )
            }
        })
        .collect()
}

/// Resolves bidirectional `baseline` <-> `y` equations using `text_baseline_offset(...)`,
/// and always exposes `baseline_offset` as a y-independent output port on `\Text`.
fn resolve_baseline_and_y(
    state: &mut PrimitiveExpandState<'_, '_>,
    self_ident: &Expr,
    size_expr: &Expr,
    weight_expr: &Expr,
    font_expr: &Expr,
    start_at_expr: &Expr,
) {
    let span = state.elem.span;
    let line_height_expr = build_text_line_height_arg(state);
    let offset_call = Expr::Call(CallExpr {
        callee: Ident::new("text_baseline_offset", span),
        args: vec![
            size_expr.clone(),
            weight_expr.clone(),
            font_expr.clone(),
            start_at_expr.clone(),
            line_height_expr,
        ],
        span,
    });
    state
        .ports
        .insert("baseline_offset".to_string(), offset_call);

    let self_offset = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(self_ident.clone()),
        member: Ident::new("baseline_offset", span),
        span,
    });
    if state.ports.contains_key("baseline")
        && !state.ports.contains_key("y")
        && !state.ports.contains_key("top")
    {
        let y_from_baseline = Expr::Binary(BinaryExpr {
            op: BinaryOp::Sub,
            left: std::sync::Arc::new(Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(self_ident.clone()),
                member: Ident::new("baseline", span),
                span,
            })),
            right: std::sync::Arc::new(self_offset),
            span,
        });
        state
            .ports
            .insert("y".to_string(), y_from_baseline.clone());
        state
            .authored_ports
            .insert("y".to_string(), y_from_baseline);
    } else {
        let baseline_call = Expr::Binary(BinaryExpr {
            op: BinaryOp::Add,
            left: std::sync::Arc::new(Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(self_ident.clone()),
                member: Ident::new("y", span),
                span,
            })),
            right: std::sync::Arc::new(self_offset),
            span,
        });
        state
            .ports
            .entry("baseline".to_string())
            .or_insert(baseline_call);
    }
}

fn make_str_len_expr(owner_id: NodeId, port_name: &str, span: Span) -> Expr {
    let access = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(Expr::Ident(Ident::from_node(owner_id, span))),
        member: Ident::new(port_name, span),
        span,
    });
    Expr::Call(CallExpr {
        callee: Ident::new("__str_len", span),
        args: vec![access],
        span,
    })
}

fn build_shifted_offset_expr(
    base: usize,
    extra_lens: &[Expr],
    span: Span,
) -> Expr {
    if extra_lens.is_empty() {
        return Expr::Literal(Literal::Integer(base as i64, span));
    }
    let mut acc = if base == 0 {
        extra_lens[0].clone()
    } else {
        Expr::Binary(BinaryExpr {
            op: BinaryOp::Add,
            left: std::sync::Arc::new(Expr::Literal(Literal::Integer(base as i64, span))),
            right: std::sync::Arc::new(extra_lens[0].clone()),
            span,
        })
    };
    for len_expr in &extra_lens[1..] {
        acc = Expr::Binary(BinaryExpr {
            op: BinaryOp::Add,
            left: std::sync::Arc::new(acc),
            right: std::sync::Arc::new(len_expr.clone()),
            span,
        });
    }
    acc
}

/// Collects the flat 8-tuple style arguments per inline span and inline box for `text_width`, `text_height`, and `span_metric`.
fn collect_span_and_inline_box_style_args(
    state: &PrimitiveExpandState<'_, '_>,
    size_expr: &Expr,
    weight_expr: &Expr,
    font_expr: &Expr,
) -> (Vec<Expr>, Vec<(NodeId, Expr, Expr)>) {
    let elem = state.elem;
    let node_id = state.node_id;
    let mut span_style_args: Vec<Expr> = Vec::new();
    let mut unique_span_nodes: Vec<(NodeId, Expr, Expr)> = Vec::new();
    let ts_list = state.doc.nodes[node_id.0].text_spans.clone();

    let placeholders: Vec<(usize, usize, Expr)> = ts_list
        .iter()
        .enumerate()
        .filter_map(|(s_idx, ts)| {
            ts.dynamic_text_port.as_ref().map(|(owner_id, port_name)| {
                (
                    s_idx,
                    ts.range.start,
                    make_str_len_expr(*owner_id, port_name, elem.span),
                )
            })
        })
        .collect();

    for (s_idx, ts) in ts_list.iter().enumerate() {
        let is_dynamic = ts.dynamic_text_port.is_some();
        let (ts_start, ts_end) = if placeholders.is_empty() {
            (
                Expr::Literal(Literal::Integer(ts.range.start as i64, elem.span)),
                Expr::Literal(Literal::Integer(ts.range.end as i64, elem.span)),
            )
        } else if let Some((owner_id, ref port_name)) = ts.dynamic_text_port {
            let start_shifts: Vec<Expr> = placeholders
                .iter()
                .filter(|&&(p_idx, p_pos, _)| {
                    p_pos < ts.range.start || (p_pos == ts.range.start && p_idx < s_idx)
                })
                .map(|(_, _, e)| e.clone())
                .collect();
            let start_expr = build_shifted_offset_expr(ts.range.start, &start_shifts, elem.span);
            let self_len = make_str_len_expr(owner_id, port_name, elem.span);
            let mut end_shifts = start_shifts;
            end_shifts.push(self_len);
            let end_expr = build_shifted_offset_expr(ts.range.start, &end_shifts, elem.span);
            (start_expr, end_expr)
        } else {
            let start_shifts: Vec<Expr> = placeholders
                .iter()
                .filter(|&&(p_idx, p_pos, _)| {
                    p_pos < ts.range.start || (p_pos == ts.range.start && p_idx < s_idx)
                })
                .map(|(_, _, e)| e.clone())
                .collect();
            let end_shifts: Vec<Expr> = placeholders
                .iter()
                .filter(|&&(p_idx, p_pos, _)| {
                    p_pos < ts.range.end || (p_pos == ts.range.end && p_idx < s_idx)
                })
                .map(|(_, _, e)| e.clone())
                .collect();
            (
                build_shifted_offset_expr(ts.range.start, &start_shifts, elem.span),
                build_shifted_offset_expr(ts.range.end, &end_shifts, elem.span),
            )
        };

        for &nid in ts.node_ids.iter().chain(ts.node_id.iter()) {
            if let Some(entry) = unique_span_nodes.iter_mut().find(|(id, _, _)| *id == nid) {
                entry.2 = ts_end.clone();
            } else {
                unique_span_nodes.push((nid, ts_start.clone(), ts_end.clone()));
            }
        }
        if (!ts.node_ids.is_empty() || ts.node_id.is_some())
            && (ts.range.start < ts.range.end || is_dynamic)
        {
            let fid_opt = ts
                .node_ids
                .iter()
                .copied()
                .chain(ts.node_id)
                .find_map(|nid| {
                    state
                        .node_fonts
                        .get(&nid)
                        .copied()
                        .or(state.doc.nodes[nid.0].font)
                });
            let (ts_size, ts_weight, ts_family, ts_italic, ts_small_caps) = if let Some(fid) = fid_opt {
                let f_ident = Expr::Ident(Ident::from_node(fid, elem.span));
                let sz = Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(f_ident.clone()),
                    member: Ident::new("size", elem.span),
                    span: elem.span,
                });
                let wt = Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(f_ident.clone()),
                    member: Ident::new("weight", elem.span),
                    span: elem.span,
                });
                let fam = Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(f_ident.clone()),
                    member: Ident::new("family", elem.span),
                    span: elem.span,
                });
                let it = if state.doc.nodes[fid.0].ports.contains_key("italic") {
                    Expr::MemberAccess(MemberAccessExpr {
                        target: std::sync::Arc::new(f_ident.clone()),
                        member: Ident::new("italic", elem.span),
                        span: elem.span,
                    })
                } else {
                    Expr::Literal(Literal::Bool(false, elem.span))
                };
                let sc = if state.doc.nodes[fid.0].ports.contains_key("small_caps") {
                    Expr::MemberAccess(MemberAccessExpr {
                        target: std::sync::Arc::new(f_ident),
                        member: Ident::new("small_caps", elem.span),
                        span: elem.span,
                    })
                } else {
                    Expr::Literal(Literal::Integer(-1, elem.span))
                };
                (sz, wt, fam, it, sc)
            } else {
                (
                    size_expr.clone(),
                    weight_expr.clone(),
                    font_expr.clone(),
                    Expr::Literal(Literal::Bool(false, elem.span)),
                    Expr::Literal(Literal::Integer(-1, elem.span)),
                )
            };
            let bs_expr = ts
                .node_ids
                .iter()
                .copied()
                .chain(ts.node_id)
                .find_map(|nid| {
                    if state.doc.nodes[nid.0].ports.contains_key("baseline_shift") {
                        Some(Expr::MemberAccess(MemberAccessExpr {
                            target: std::sync::Arc::new(Expr::Ident(Ident::from_node(
                                nid,
                                elem.span,
                            ))),
                            member: Ident::new("baseline_shift", elem.span),
                            span: elem.span,
                        }))
                    } else {
                        None
                    }
                })
                .unwrap_or(Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, elem.span)));

            span_style_args.push(ts_start);
            span_style_args.push(ts_end);
            span_style_args.push(ts_size);
            span_style_args.push(ts_weight);
            span_style_args.push(ts_family);
            span_style_args.push(ts_italic);
            span_style_args.push(ts_small_caps);
            span_style_args.push(bs_expr);
        }
    }

    let ib_list = state.doc.nodes[node_id.0].inline_boxes.clone();
    for ib in &ib_list {
        let ib_ident = Expr::Ident(Ident::from_node(ib.node_id, elem.span));
        let ib_first = Expr::Literal(Literal::Integer(-(ib.node_id.0 as i64 + 1), elem.span));
        let ib_index = if placeholders.is_empty() {
            Expr::Literal(Literal::Integer(ib.index as i64, elem.span))
        } else {
            let ib_shifts: Vec<Expr> = placeholders
                .iter()
                .filter(|&&(_, p_pos, _)| p_pos <= ib.index)
                .map(|(_, _, e)| e.clone())
                .collect();
            build_shifted_offset_expr(ib.index, &ib_shifts, elem.span)
        };
        let ib_width = Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(ib_ident.clone()),
            member: Ident::new("width", elem.span),
            span: elem.span,
        });
        let ib_height = Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(ib_ident.clone()),
            member: Ident::new("height", elem.span),
            span: elem.span,
        });
        let ib_baseline_offset = if state.doc.nodes[ib.node_id.0]
            .ports
            .contains_key("baseline_offset")
        {
            Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(ib_ident),
                member: Ident::new("baseline_offset", elem.span),
                span: elem.span,
            })
        } else {
            ib_height.clone()
        };
        let ib_false = Expr::Literal(Literal::Bool(false, elem.span));
        let ib_zero = Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, elem.span));

        span_style_args.push(ib_first);
        span_style_args.push(ib_index);
        span_style_args.push(ib_width);
        span_style_args.push(ib_height);
        span_style_args.push(ib_baseline_offset);
        span_style_args.push(ib_false.clone());
        span_style_args.push(ib_false);
        span_style_args.push(ib_zero);
    }

    (span_style_args, unique_span_nodes)
}

/// Synthesizes `span_metric` geometry ports (`x`, `y`, `width`, `height`, `baseline`, and spatial aliases)
/// onto child `\Span` and `\InlineBox` nodes inside a `\Text` node.
#[allow(clippy::too_many_arguments)]
fn synthesize_span_and_inline_box_metrics(
    state: &mut PrimitiveExpandState<'_, '_>,
    self_ident: &Expr,
    size_expr: &Expr,
    weight_expr: &Expr,
    font_expr: &Expr,
    start_at_expr: &Expr,
    span_style_args: &[Expr],
    unique_span_nodes: Vec<(NodeId, Expr, Expr)>,
) {
    let elem = state.elem;
    let node_id = state.node_id;
    if unique_span_nodes.is_empty() && state.doc.nodes[node_id.0].inline_boxes.is_empty() {
        return;
    }

    let text_content = state
        .doc
        .get_node(node_id)
        .and_then(|n| n.text_content.clone());
    let text_arg_expr = if state.ports.contains_key("__text") {
        Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(self_ident.clone()),
            member: Ident::new("__text", elem.span),
            span: elem.span,
        })
    } else {
        let text_str = text_content.unwrap_or_default();
        Expr::Literal(Literal::String(text_str, elem.span))
    };

    let text_x_expr = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(self_ident.clone()),
        member: Ident::new("x", elem.span),
        span: elem.span,
    });
    let text_y_expr = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(self_ident.clone()),
        member: Ident::new("y", elem.span),
        span: elem.span,
    });
    let text_width_expr = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(self_ident.clone()),
        member: Ident::new("width", elem.span),
        span: elem.span,
    });
    let line_height_arg = build_text_line_height_arg(state);
    let align_arg = if state.ports.contains_key("align") {
        Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(self_ident.clone()),
            member: Ident::new("align", elem.span),
            span: elem.span,
        })
    } else {
        Expr::Literal(Literal::String(String::new(), elem.span))
    };
    let indent_arg = if state.ports.contains_key("indent") {
        Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(self_ident.clone()),
            member: Ident::new("indent", elem.span),
            span: elem.span,
        })
    } else {
        Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, elem.span))
    };
    let font_small_caps_arg = build_text_small_caps_arg(state);
    let letter_spacing_arg = build_text_letter_spacing_arg(state);
    let font_italic_arg = build_text_italic_arg(state);
    let para_opt_args = build_paragraph_layout_option_args(state, self_ident);

    let shared_has_unresolved = crate::compiler::expand::rewrite::has_any_pending_fwd_refs()
        && (crate::compiler::expand::rewrite::expr_has_unresolved_ident(size_expr)
            || crate::compiler::expand::rewrite::expr_has_unresolved_ident(weight_expr)
            || crate::compiler::expand::rewrite::expr_has_unresolved_ident(font_expr)
            || crate::compiler::expand::rewrite::expr_has_unresolved_ident(start_at_expr)
            || crate::compiler::expand::rewrite::expr_has_unresolved_ident(&text_arg_expr)
            || crate::compiler::expand::rewrite::expr_has_unresolved_ident(&line_height_arg)
            || crate::compiler::expand::rewrite::expr_has_unresolved_ident(&align_arg)
            || crate::compiler::expand::rewrite::expr_has_unresolved_ident(&indent_arg)
            || crate::compiler::expand::rewrite::expr_has_unresolved_ident(&font_small_caps_arg)
            || crate::compiler::expand::rewrite::expr_has_unresolved_ident(&letter_spacing_arg)
            || crate::compiler::expand::rewrite::expr_has_unresolved_ident(&font_italic_arg)
            || para_opt_args
                .iter()
                .any(crate::compiler::expand::rewrite::expr_has_unresolved_ident)
            || span_style_args
                .iter()
                .any(crate::compiler::expand::rewrite::expr_has_unresolved_ident));

    for (span_nid, s_start, s_end) in unique_span_nodes {
        if shared_has_unresolved {
            crate::compiler::expand::rewrite::record_pending_fwd_node(span_nid);
        }
        let own_shift = if state.doc.nodes[span_nid.0]
            .ports
            .contains_key("baseline_shift")
        {
            Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(Expr::Ident(Ident::from_node(
                    span_nid,
                    elem.span,
                ))),
                member: Ident::new("baseline_shift", elem.span),
                span: elem.span,
            })
        } else {
            Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, elem.span))
        };
        for metric_name in ["x", "y", "width", "height", "baseline"] {
            let mut m_args = vec![
                Expr::Literal(Literal::String(metric_name.to_string(), elem.span)),
                s_start.clone(),
                s_end.clone(),
                own_shift.clone(),
                text_arg_expr.clone(),
                text_x_expr.clone(),
                text_y_expr.clone(),
                text_width_expr.clone(),
                size_expr.clone(),
                weight_expr.clone(),
                font_expr.clone(),
                start_at_expr.clone(),
                line_height_arg.clone(),
                align_arg.clone(),
                indent_arg.clone(),
                font_small_caps_arg.clone(),
                letter_spacing_arg.clone(),
                font_italic_arg.clone(),
            ];
            m_args.extend(para_opt_args.iter().cloned());
            m_args.extend(span_style_args.iter().cloned());
            let call = Expr::Call(CallExpr {
                callee: Ident::new("span_metric", elem.span),
                args: m_args,
                span: elem.span,
            });
            state.doc.nodes[span_nid.0]
                .ports
                .insert(metric_name.to_string(), call);
            if !state.doc.nodes[span_nid.0]
                .port_types
                .contains_key(metric_name)
            {
                std::sync::Arc::make_mut(&mut state.doc.nodes[span_nid.0].port_types)
                    .insert(metric_name.to_string(), "Distance".to_string());
            }
        }
        insert_inline_child_spatial_aliases(&mut state.doc.nodes[span_nid.0], span_nid, elem.span);
    }

    for ib in state.doc.nodes[node_id.0].inline_boxes.clone() {
        let ib_nid = ib.node_id;
        if shared_has_unresolved {
            crate::compiler::expand::rewrite::record_pending_fwd_node(ib_nid);
        }
        for metric_name in ["x", "y"] {
            let mut m_args = vec![
                Expr::Literal(Literal::String(metric_name.to_string(), elem.span)),
                Expr::Literal(Literal::Integer(-(ib_nid.0 as i64 + 1), elem.span)),
                Expr::Literal(Literal::Integer(ib.index as i64, elem.span)),
                Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, elem.span)),
                text_arg_expr.clone(),
                text_x_expr.clone(),
                text_y_expr.clone(),
                text_width_expr.clone(),
                size_expr.clone(),
                weight_expr.clone(),
                font_expr.clone(),
                start_at_expr.clone(),
                line_height_arg.clone(),
                align_arg.clone(),
                indent_arg.clone(),
                font_small_caps_arg.clone(),
                letter_spacing_arg.clone(),
                font_italic_arg.clone(),
            ];
            m_args.extend(para_opt_args.iter().cloned());
            m_args.extend(span_style_args.iter().cloned());
            let call = Expr::Call(CallExpr {
                callee: Ident::new("span_metric", elem.span),
                args: m_args,
                span: elem.span,
            });
            state.doc.nodes[ib_nid.0]
                .ports
                .insert(metric_name.to_string(), call);
            if !state.doc.nodes[ib_nid.0]
                .port_types
                .contains_key(metric_name)
            {
                std::sync::Arc::make_mut(&mut state.doc.nodes[ib_nid.0].port_types)
                    .insert(metric_name.to_string(), "Distance".to_string());
            }
        }
        insert_inline_child_spatial_aliases(&mut state.doc.nodes[ib_nid.0], ib_nid, elem.span);
    }
}

fn insert_inline_child_spatial_aliases(
    node: &mut crate::compiler::expanded::ExpandedNode,
    nid: NodeId,
    span: Span,
) {
    let self_ident = Expr::Ident(Ident::from_node(nid, span));
    let x_expr = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(self_ident.clone()),
        member: Ident::new("x", span),
        span,
    });
    let y_expr = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(self_ident.clone()),
        member: Ident::new("y", span),
        span,
    });
    let w_expr = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(self_ident.clone()),
        member: Ident::new("width", span),
        span,
    });
    let h_expr = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(self_ident),
        member: Ident::new("height", span),
        span,
    });
    node.ports.insert("left".to_string(), x_expr.clone());
    node.ports.insert("top".to_string(), y_expr.clone());
    node.ports.insert(
        "right".to_string(),
        Expr::Binary(BinaryExpr {
            op: BinaryOp::Add,
            left: std::sync::Arc::new(x_expr),
            right: std::sync::Arc::new(w_expr),
            span,
        }),
    );
    node.ports.insert(
        "bottom".to_string(),
        Expr::Binary(BinaryExpr {
            op: BinaryOp::Add,
            left: std::sync::Arc::new(y_expr),
            right: std::sync::Arc::new(h_expr),
            span,
        }),
    );
    for sp in ["left", "top", "right", "bottom"] {
        if !node.port_types.contains_key(sp) {
            std::sync::Arc::make_mut(&mut node.port_types)
                .insert(sp.to_string(), "Distance".to_string());
        }
    }
}

/// Resolves default `height` (`text_height`) and `width` (`text_width`) ports for `\Text` nodes.
fn resolve_text_dimensions(
    state: &mut PrimitiveExpandState<'_, '_>,
    span_style_args: &[Expr],
) -> Result<(), CompileError> {
    let elem = state.elem;
    let node_id = state.node_id;

    let text_content = state
        .doc
        .get_node(node_id)
        .and_then(|n| n.text_content.clone());
    let has_dynamic_text = state.ports.contains_key("__text");
    let has_inline_boxes = state
        .doc
        .get_node(node_id)
        .is_some_and(|n| !n.inline_boxes.is_empty());
    let has_children_placeholder = elem.content.as_ref().is_some_and(|slot| {
        slot.items
            .iter()
            .any(|item| matches!(item, crate::ast::ContentItem::Children(_)))
    });
    let has_text = text_content.as_ref().is_some_and(|t| !t.is_empty())
        || has_dynamic_text
        || has_inline_boxes
        || has_children_placeholder;

    let self_ident = Expr::Ident(Ident::from_node(node_id, elem.span));
    let (size_expr, weight_expr, font_expr, start_at_expr) =
        build_text_font_metric_refs(state, &self_ident);

    let text_arg_expr = if state.ports.contains_key("__text") {
        Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(self_ident.clone()),
            member: Ident::new("__text", elem.span),
            span: elem.span,
        })
    } else {
        let text_str = text_content.unwrap_or_default();
        Expr::Literal(Literal::String(text_str, elem.span))
    };

    let indent_arg = if state.ports.contains_key("indent") {
        Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(self_ident.clone()),
            member: Ident::new("indent", elem.span),
            span: elem.span,
        })
    } else {
        Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, elem.span))
    };
    let font_small_caps_arg = build_text_small_caps_arg(state);
    let letter_spacing_arg = build_text_letter_spacing_arg(state);
    let font_italic_arg = build_text_italic_arg(state);
    let align_arg = if state.ports.contains_key("align") {
        Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(self_ident.clone()),
            member: Ident::new("align", elem.span),
            span: elem.span,
        })
    } else {
        Expr::Literal(Literal::Enum(
            "Align".to_string(),
            "Left".to_string(),
            elem.span,
        ))
    };
    let para_opt_args = build_paragraph_layout_option_args(state, &self_ident);

    if matches!(
        state.ports.get("width"),
        Some(Expr::Ident(id)) if id.as_str() == "unset"
    ) {
        state.ports.remove("width");
    }
    let is_width_constrained = state.ports.contains_key("width");

    // Height defaults / resolution
    if !state.ports.contains_key("height") {
        if has_text {
            let width_expr = if is_width_constrained {
                Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(self_ident.clone()),
                    member: Ident::new("width", elem.span),
                    span: elem.span,
                })
            } else {
                Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, elem.span))
            };
            let end_at_expr = if state.ports.contains_key("end_at") {
                Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(self_ident.clone()),
                    member: Ident::new("end_at", elem.span),
                    span: elem.span,
                })
            } else {
                Expr::Literal(Literal::Enum(
                    "TextEnd".to_string(),
                    "Baseline".to_string(),
                    elem.span,
                ))
            };
            let line_height_arg = build_text_line_height_arg(state);
            let mut height_args = vec![
                text_arg_expr.clone(),
                size_expr.clone(),
                weight_expr.clone(),
                font_expr.clone(),
                width_expr,
                end_at_expr,
                start_at_expr,
                line_height_arg,
                indent_arg.clone(),
                font_small_caps_arg.clone(),
                align_arg,
                letter_spacing_arg.clone(),
                font_italic_arg,
            ];
            height_args.extend(para_opt_args.iter().cloned());
            height_args.extend(span_style_args.iter().cloned());
            let height_call = Expr::Call(CallExpr {
                callee: Ident::new("text_height", elem.span),
                args: height_args,
                span: elem.span,
            });
            state.ports.insert("height".to_string(), height_call);
        } else {
            state.ports.insert(
                "height".to_string(),
                Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, elem.span)),
            );
        }
    }

    // Width defaults / resolution
    if !state.ports.contains_key("width") {
        if has_text {
            let word_spacing_arg = para_opt_args[1].clone();
            let mut width_args = vec![
                text_arg_expr,
                size_expr,
                weight_expr,
                font_expr,
                letter_spacing_arg,
                indent_arg,
                font_small_caps_arg,
                word_spacing_arg,
            ];
            width_args.extend(span_style_args.iter().cloned());
            let width_call = Expr::Call(CallExpr {
                callee: Ident::new("text_width", elem.span),
                args: width_args,
                span: elem.span,
            });
            state.ports.insert("width".to_string(), width_call);
        } else if state.is_inline_span {
            state.ports.insert(
                "width".to_string(),
                Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, elem.span)),
            );
        } else {
            return Err(CompileError::MissingPort {
                node: "Text".to_string(),
                port: "width".to_string(),
                span: elem.span,
            });
        }
    }

    if !state.is_inline_span {
        let mut ps_has_explicit_min_width = false;
        let mut cur_ps = state.ports.get("paragraph_style").cloned();
        for _ in 0..8 {
            let Some(Expr::Ident(id)) = cur_ps else {
                break;
            };
            let Some(ps_nid) = id.node_id() else {
                break;
            };
            let Some(ps_node) = state.doc.get_node(ps_nid) else {
                break;
            };
            if ps_node.authored_ports.contains_key("min_width") {
                ps_has_explicit_min_width = true;
                break;
            }
            cur_ps = ps_node.ports.get("paragraph_style").cloned();
        }
        let has_explicit_min_width = ps_has_explicit_min_width;

        if is_width_constrained {
            let cond = Expr::Binary(BinaryExpr {
                op: BinaryOp::Ge,
                left: std::sync::Arc::new(Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(self_ident.clone()),
                    member: Ident::new("width", elem.span),
                    span: elem.span,
                })),
                right: std::sync::Arc::new(Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(self_ident),
                    member: Ident::new("min_width", elem.span),
                    span: elem.span,
                })),
                span: elem.span,
            });
            state
                .doc
                .push_layout_assert(crate::compiler::expanded::LayoutAssert {
                    owner: node_id,
                    condition: cond,
                    message: Some("Text width is below min_width".to_string()),
                    span: elem.span,
                    is_implicit: !has_explicit_min_width,
                    guard: state.doc.active_expand_guard,
                });
            if has_explicit_min_width {
                crate::compiler::expand::builtins::push_implicit_nonneg_asserts(state, true, false);
            }
        }
    }

    Ok(())
}

