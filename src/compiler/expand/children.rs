use super::context::{
    ConsumerChildEntry, ElementContext, EnvEntry, ForwardedChildrenDirective,
    InlineExprCallerScope, InstanceContext, LexicalBinding, ScopeContext, SelfTarget,
};
use super::expand_element;
use super::rewrite::rewrite_expr;
use super::text_flow::{
    is_allowed_in_single_text, is_inline_box_element, is_inline_element,
    is_non_flow_decl_name, is_non_layout_pagination_directive, is_span_element,
};
use super::typecheck::{coerce_typed_binding_expr, validate_node_type_annotation};
use crate::ast::*;
use crate::compiler::error::CompileError;
use crate::compiler::expanded::{ExpandedDocument, ExpandedNode, NodeId};
use crate::compiler::text::{InlineBoxSpan, TextSpan};
use crate::span::Span;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

fn resolve_collect_deposit_indices<'a>(
    collect_elem: &ElementNode,
    ctx: &InstanceContext<'_>,
    lexical_scope: &RefCell<HashMap<Symbol, LexicalBinding>>,
    caller_env_scope: &HashMap<String, EnvEntry>,
    doc: &'a ExpandedDocument,
    node_fonts: &HashMap<NodeId, NodeId>,
) -> Result<&'a [usize], CompileError> {
    if !ctx.in_page_template {
        return Err(CompileError::Custom {
            message: "\\Collect can only appear inside a \\PagedFlow page template".to_string(),
            span: collect_elem.span,
        });
    }
    if collect_elem.content.is_some() {
        return Err(CompileError::Custom {
            message: "\\Collect does not accept a { ... } content block".to_string(),
            span: collect_elem.span,
        });
    }
    for p in &collect_elem.ports {
        if p.name.as_str() != "from" {
            return Err(CompileError::Custom {
                message: format!("Node 'Collect' does not accept property '{}'", p.name.as_str()),
                span: p.name.span,
            });
        }
    }
    let from_port = collect_elem
        .ports
        .iter()
        .find(|p| p.name.as_str() == "from")
        .ok_or_else(|| CompileError::MissingPort {
            node: "Collect".to_string(),
            port: "from".to_string(),
            span: collect_elem.span,
        })?;
    let empty_children: [NodeId; 0] = [];
    let lex_borrow = lexical_scope.borrow();
    let scope_ctx = ScopeContext::from_instance(
        ctx,
        &doc.nodes,
        &lex_borrow,
        caller_env_scope,
        node_fonts,
        &empty_children,
    );
    let rewritten = rewrite_expr(&from_port.expr, &scope_ctx)?;
    let Some((bucket_id, is_list)) =
        super::builtins::pagination::extract_collect_bucket_target(&rewritten, doc)
    else {
        return Err(CompileError::InvalidCollectTarget {
            found: format!("{rewritten}"),
            span: from_port.expr.span(),
        });
    };
    let slice: &'a [usize] = match doc.active_page_deposits.get(&bucket_id) {
        Some(list) if is_list => list.as_slice(),
        Some(list) if !list.is_empty() => &list[list.len() - 1..],
        _ => &[],
    };
    Ok(slice)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn count_consumer_children(
    ctx: &InstanceContext<'_>,
    slot: Option<&ContentSlot>,
    is_inline_context: bool,
    outer_children_len: usize,
    lexical_scope: &RefCell<HashMap<Symbol, LexicalBinding>>,
    caller_env_scope: &HashMap<String, EnvEntry>,
    doc: &ExpandedDocument,
    node_fonts: &HashMap<NodeId, NodeId>,
    registry: &HashMap<String, Vec<ComponentDef>>,
) -> usize {
    let Some(slot) = slot else {
        return 0;
    };
    if is_inline_context {
        return slot
            .items
            .iter()
            .map(|item| match item {
                ContentItem::Node(_) => 1,
                ContentItem::Text(chunk) if !chunk.text.is_empty() => 1,
                ContentItem::InlineExpr(_) => 1,
                ContentItem::Children(_) => outer_children_len,
                ContentItem::Let(l)
                    if matches!(l.value, Some(LetValue::Node(_)) | Some(LetValue::Match(_))) =>
                {
                    1
                }
                ContentItem::Match(_) => 1,
                _ => 0,
            })
            .sum();
    }
    let mut count = 0;
    let mut pending_has_text_or_span = false;
    let mut pending_inline_boxes = 0usize;
    let flush = |count: &mut usize,
                 pending_has_text_or_span: &mut bool,
                 pending_inline_boxes: &mut usize| {
        if *pending_has_text_or_span {
            *count += 1;
        } else {
            *count += *pending_inline_boxes;
        }
        *pending_has_text_or_span = false;
        *pending_inline_boxes = 0;
    };
    for item in &slot.items {
        match item {
            ContentItem::Text(chunk) => {
                if !chunk.text.trim().is_empty() {
                    pending_has_text_or_span = true;
                }
            }
            ContentItem::InlineExpr(_) => {
                pending_has_text_or_span = true;
            }
            ContentItem::Node(child_elem) => {
                if child_elem.name.as_str() == "Deposit" {
                    // Inline deposit is absorbed into enclosing paragraph if present, or skipped as non-layout directive otherwise.
                } else if child_elem.name.as_str() == "Collect" {
                    flush(
                        &mut count,
                        &mut pending_has_text_or_span,
                        &mut pending_inline_boxes,
                    );
                    if let Ok(slice) = resolve_collect_deposit_indices(
                        child_elem,
                        ctx,
                        lexical_scope,
                        caller_env_scope,
                        doc,
                        node_fonts,
                    ) {
                        count += slice.len();
                    }
                } else if is_non_layout_pagination_directive(child_elem.name.as_str()) {
                    flush(
                        &mut count,
                        &mut pending_has_text_or_span,
                        &mut pending_inline_boxes,
                    );
                } else if is_span_element(child_elem, registry) {
                    pending_has_text_or_span = true;
                } else if is_inline_box_element(child_elem, registry) {
                    pending_inline_boxes += 1;
                } else {
                    flush(
                        &mut count,
                        &mut pending_has_text_or_span,
                        &mut pending_inline_boxes,
                    );
                    count += 1;
                }
            }
            ContentItem::Let(l) => {
                if let Some(LetValue::Node(child_elem)) = &l.value {
                    if is_non_flow_decl_name(child_elem.name.as_str()) {
                        // Bucket/pagination declarations do not emit consumer children.
                    } else if child_elem.name.as_str() == "Deposit" {
                        // Inline deposit is absorbed into enclosing paragraph if present, or skipped as non-layout directive otherwise.
                    } else if child_elem.name.as_str() == "Collect" {
                        flush(
                            &mut count,
                            &mut pending_has_text_or_span,
                            &mut pending_inline_boxes,
                        );
                        if let Ok(slice) = resolve_collect_deposit_indices(
                            child_elem,
                            ctx,
                            lexical_scope,
                            caller_env_scope,
                            doc,
                            node_fonts,
                        ) {
                            count += slice.len();
                        }
                    } else if is_non_layout_pagination_directive(child_elem.name.as_str()) {
                        flush(
                            &mut count,
                            &mut pending_has_text_or_span,
                            &mut pending_inline_boxes,
                        );
                    } else if is_span_element(child_elem, registry) {
                        pending_has_text_or_span = true;
                    } else if is_inline_box_element(child_elem, registry) {
                        pending_inline_boxes += 1;
                    } else {
                        flush(
                            &mut count,
                            &mut pending_has_text_or_span,
                            &mut pending_inline_boxes,
                        );
                        count += 1;
                    }
                } else if matches!(&l.value, Some(LetValue::Match(_))) {
                    flush(
                        &mut count,
                        &mut pending_has_text_or_span,
                        &mut pending_inline_boxes,
                    );
                    count += 1;
                }
            }
            ContentItem::Match(_) => {
                flush(
                    &mut count,
                    &mut pending_has_text_or_span,
                    &mut pending_inline_boxes,
                );
                count += 1;
            }
            ContentItem::ParagraphBreak(_) => {
                flush(
                    &mut count,
                    &mut pending_has_text_or_span,
                    &mut pending_inline_boxes,
                );
            }
            ContentItem::Children(_) => {
                flush(
                    &mut count,
                    &mut pending_has_text_or_span,
                    &mut pending_inline_boxes,
                );
                count += outer_children_len;
            }
            ContentItem::Alias(_)
            | ContentItem::State(_)
            | ContentItem::Env(_)
            | ContentItem::Assert(_) => {}
        }
    }
    flush(
        &mut count,
        &mut pending_has_text_or_span,
        &mut pending_inline_boxes,
    );
    count
}

/// Collects and normalizes consumer children passed to a component invocation,
/// grouping inline text/spans into synthetic `\Text` paragraphs when in block context.
#[allow(clippy::too_many_arguments)]
pub(super) fn collect_consumer_children<'a>(
    ctx: &InstanceContext<'a>,
    instance: &'a ElementNode,
    comp_def: &'a ComponentDef,
    comp_scope_ports: &[String],
    is_span_def: bool,
    is_single_text_context: bool,
    lexical_scope: &'a RefCell<HashMap<Symbol, LexicalBinding>>,
    caller_env_scope: &HashMap<String, EnvEntry>,
    instantiated_children_ids: &'a RefCell<Vec<NodeId>>,
    registry: &HashMap<String, Vec<ComponentDef>>,
    doc: &ExpandedDocument,
    node_fonts: &HashMap<NodeId, NodeId>,
) -> Result<Vec<ConsumerChildEntry<'a>>, CompileError> {
    let mut consumer_child_entries: Vec<ConsumerChildEntry<'a>> = Vec::new();
    let Some(slot) = &instance.content else {
        return Ok(consumer_child_entries);
    };

    let make_caller_inline_scope = || InlineExprCallerScope {
        self_id: ctx.comp_node_id,
        parent_id: ctx.parent_id,
        parent_name: ctx.parent_name,
        parent_ports: ctx.parent_ports,
        prev_sibling_id: ctx.prev_sibling_id,
        has_next_sibling: ctx.has_next_sibling,
    };

    if is_span_def || is_single_text_context {
        for item in &slot.items {
            match item {
                ContentItem::Node(child_elem) => {
                    if is_single_text_context && !is_allowed_in_single_text(child_elem, registry) {
                        return Err(CompileError::Custom {
                            message: format!(
                                "Block component '{}' cannot be placed inside single-text component '{}'; only plain text, \\Span, and \\InlineBox are allowed",
                                child_elem.name.as_str(),
                                comp_def.name.as_str()
                            ),
                            span: child_elem.span,
                        });
                    }
                    consumer_child_entries.push(ConsumerChildEntry {
                        elem: child_elem.clone(),
                        var_name: None,
                        raw_text: None,
                        inline_expr: None,
                        caller_inline_scope: None,
                        caller_lexical_scope: lexical_scope,
                        owned_caller_lexical_scope: None,
                        caller_env_scope: caller_env_scope.clone(),
                        caller_enclosing_component_id: ctx.enclosing_component_id,
                        caller_enclosing_num_children: ctx.enclosing_num_children,
                        caller_enclosing_instantiated_children: ctx
                            .enclosing_instantiated_children,
                        caller_shadowed_ports: ctx.shadowed_ports,
                        owned_shadowed_ports: None,
                        instantiated_ids: vec![instantiated_children_ids],
                        forwarded_directives: Vec::new(),
                        deposit_payload_idx: None,
                        owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: None,
                    });
                }
                ContentItem::Text(chunk) => {
                    if !chunk.text.is_empty() {
                        let synthetic_text = ElementNode {
                            name: Ident::new("Text", chunk.span),
                            key: None,
                            ports: Vec::new(),
                            content: Some(ContentSlot {
                                items: vec![ContentItem::Text(chunk.clone())],
                                span: chunk.span,
                            }),
                            span: chunk.span,
                            handle: None,
                        };
                        consumer_child_entries.push(ConsumerChildEntry {
                            elem: synthetic_text,
                            var_name: None,
                            raw_text: Some(chunk.clone()),
                            inline_expr: None,
                            caller_inline_scope: None,
                            caller_lexical_scope: lexical_scope,
                            owned_caller_lexical_scope: None,
                            caller_env_scope: caller_env_scope.clone(),
                            caller_enclosing_component_id: ctx.enclosing_component_id,
                            caller_enclosing_num_children: ctx.enclosing_num_children,
                            caller_enclosing_instantiated_children: ctx
                                .enclosing_instantiated_children,
                            caller_shadowed_ports: ctx.shadowed_ports,
                            owned_shadowed_ports: None,
                            instantiated_ids: vec![instantiated_children_ids],
                            forwarded_directives: Vec::new(),
                            deposit_payload_idx: None,
                            owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                            structural_match: None,
                        });
                    }
                }
                ContentItem::InlineExpr(ie) => {
                    let synthetic_text = ElementNode {
                        name: Ident::new("Text", ie.span),
                        key: None,
                        ports: Vec::new(),
                        content: Some(ContentSlot {
                            items: vec![ContentItem::InlineExpr(ie.clone())],
                            span: ie.span,
                        }),
                        span: ie.span,
                        handle: None,
                    };
                    consumer_child_entries.push(ConsumerChildEntry {
                        elem: synthetic_text,
                        var_name: None,
                        raw_text: None,
                        inline_expr: Some(ie.clone()),
                        caller_inline_scope: Some(make_caller_inline_scope()),
                        caller_lexical_scope: lexical_scope,
                        owned_caller_lexical_scope: None,
                        caller_env_scope: caller_env_scope.clone(),
                        caller_enclosing_component_id: ctx.enclosing_component_id,
                        caller_enclosing_num_children: ctx.enclosing_num_children,
                        caller_enclosing_instantiated_children: ctx
                            .enclosing_instantiated_children,
                        caller_shadowed_ports: ctx.shadowed_ports,
                        owned_shadowed_ports: None,
                        instantiated_ids: vec![instantiated_children_ids],
                        forwarded_directives: Vec::new(),
                        deposit_payload_idx: None,
                        owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: None,
                    });
                }
                ContentItem::Children(forward_dir) => {
                    for port in &forward_dir.ports {
                        if port.name.as_str() == "parent" {
                            return Err(CompileError::ReservedPort {
                                node: "Children".to_string(),
                                port: "parent".to_string(),
                                span: port.name.span,
                            });
                        }
                    }
                    if let Some(outer_entries) = ctx.consumer_children {
                        for outer_entry in outer_entries {
                            let mut entry = outer_entry.clone();
                            entry.instantiated_ids.push(instantiated_children_ids);
                            if !forward_dir.ports.is_empty() {
                                entry.forwarded_directives.push(ForwardedChildrenDirective {
                                    ports: &forward_dir.ports,
                                    parent_id: ctx.comp_node_id,
                                    parent_name: comp_def.name.as_str(),
                                    parent_ports: comp_scope_ports.to_vec(),
                                    lexical_scope,
                                    env_scope: caller_env_scope.clone(),
                                    enclosing_component_id: ctx.enclosing_component_id,
                                    enclosing_num_children: ctx.enclosing_num_children,
                                    enclosing_instantiated_children: ctx
                                        .enclosing_instantiated_children,
                                    shadowed_ports: ctx.shadowed_ports,
                                    comp_ports: None,
                                    declared_state_names: None,
                                });
                            }
                            consumer_child_entries.push(entry);
                        }
                    }
                }
                ContentItem::Let(l) => {
                    if let Some(LetValue::Node(child_elem)) = &l.value {
                        validate_node_type_annotation(
                            child_elem.name.as_str(),
                            child_elem.span,
                            l.type_annotation.as_ref(),
                            ctx.enums,
                            registry,
                        )?;
                        if is_single_text_context && !is_allowed_in_single_text(child_elem, registry) {
                            return Err(CompileError::Custom {
                                message: format!(
                                    "Block component '{}' cannot be placed inside single-text component '{}'; only plain text, \\Span, and \\InlineBox are allowed",
                                    child_elem.name.as_str(),
                                    comp_def.name.as_str()
                                ),
                                span: child_elem.span,
                            });
                        }
                        consumer_child_entries.push(ConsumerChildEntry {
                            elem: child_elem.clone(),
                            var_name: Some(l.name.as_str().to_string()),
                            raw_text: None,
                            inline_expr: None,
                            caller_inline_scope: None,
                            caller_lexical_scope: lexical_scope,
                            owned_caller_lexical_scope: None,
                            caller_env_scope: caller_env_scope.clone(),
                            caller_enclosing_component_id: ctx.enclosing_component_id,
                            caller_enclosing_num_children: ctx.enclosing_num_children,
                            caller_enclosing_instantiated_children: ctx
                                .enclosing_instantiated_children,
                            caller_shadowed_ports: ctx.shadowed_ports,
                            owned_shadowed_ports: None,
                            instantiated_ids: vec![instantiated_children_ids],
                            forwarded_directives: Vec::new(),
                            deposit_payload_idx: None,
                            owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: None,
                        });
                    }
                }
                ContentItem::ParagraphBreak(span) => {
                    let kind_label = if is_span_def {
                        "inline \\Span"
                    } else {
                        "single-text component"
                    };
                    return Err(CompileError::Custom {
                        message: format!(
                            "Paragraph break (blank line) is not permitted inside {} '{}'",
                            kind_label,
                            comp_def.name.as_str()
                        ),
                        span: *span,
                    });
                }
                ContentItem::Match(m) => {
                    consumer_child_entries.push(ConsumerChildEntry {
                        elem: ElementNode {
                            name: Ident::new("__MatchSlot", m.span),
                            key: None,
                            ports: Vec::new(),
                            content: None,
                            span: m.span,
                            handle: None,
                        },
                        var_name: None,
                        raw_text: None,
                        inline_expr: None,
                        caller_inline_scope: None,
                        caller_lexical_scope: lexical_scope,
                        owned_caller_lexical_scope: None,
                        caller_env_scope: caller_env_scope.clone(),
                        caller_enclosing_component_id: ctx.enclosing_component_id,
                        caller_enclosing_num_children: ctx.enclosing_num_children,
                        caller_enclosing_instantiated_children: ctx
                            .enclosing_instantiated_children,
                        caller_shadowed_ports: ctx.shadowed_ports,
                        owned_shadowed_ports: None,
                        instantiated_ids: vec![instantiated_children_ids],
                        forwarded_directives: Vec::new(),
                        deposit_payload_idx: None,
                        owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: Some(m.clone()),
                    });
                }
                ContentItem::Alias(_)
                | ContentItem::State(_)
                | ContentItem::Env(_)
                | ContentItem::Assert(_) => {}
            }
        }
    } else {
        let mut pending_inline_items: Vec<ContentItem> = Vec::new();
        let drain_flushed_inline_items =
            |pending_inline_items: &mut Vec<ContentItem>| -> Vec<(ElementNode, Option<String>, Option<TextChunk>)> {
                if pending_inline_items.is_empty() {
                    return Vec::new();
                }
                let has_text_or_span = pending_inline_items.iter().any(|it| match it {
                    ContentItem::Text(t) => !t.text.trim().is_empty(),
                    ContentItem::InlineExpr(_) => true,
                    ContentItem::Node(e) => is_span_element(e, registry),
                    ContentItem::Let(l) => l.value.as_ref().is_some_and(
                        |v| matches!(v, LetValue::Node(e) if is_span_element(e, registry)),
                    ),
                    _ => false,
                });

                if has_text_or_span {
                    while let Some(ContentItem::Text(first_chunk)) =
                        pending_inline_items.first_mut()
                    {
                        let trimmed = first_chunk.text.trim_start();
                        if trimmed.is_empty() {
                            pending_inline_items.remove(0);
                        } else {
                            if trimmed.len() != first_chunk.text.len() {
                                first_chunk.text = trimmed.to_string();
                            }
                            break;
                        }
                    }
                    while let Some(ContentItem::Text(last_chunk)) =
                        pending_inline_items.last_mut()
                    {
                        let trimmed = last_chunk.text.trim_end();
                        if trimmed.is_empty() {
                            pending_inline_items.pop();
                        } else {
                            if trimmed.len() != last_chunk.text.len() {
                                last_chunk.text = trimmed.to_string();
                            }
                            break;
                        }
                    }
                    if pending_inline_items.is_empty() {
                        return Vec::new();
                    }
                    let first_span = pending_inline_items.first().unwrap().span();
                    let last_span = pending_inline_items.last().unwrap().span();
                    let para_span = Span::new(first_span.start, last_span.end);
                    let raw_text = if pending_inline_items.len() == 1 {
                        if let ContentItem::Text(chunk) = &pending_inline_items[0] {
                            Some(chunk.clone())
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    let items = std::mem::take(pending_inline_items);
                    let synthetic_text = ElementNode {
                        name: Ident::new("Text", para_span),
                        key: None,
                        ports: Vec::new(),
                        content: Some(ContentSlot {
                            items,
                            span: para_span,
                        }),
                        span: para_span,
                        handle: None,
                    };
                    vec![(synthetic_text, None, raw_text)]
                } else {
                    let mut out = Vec::new();
                    for item in pending_inline_items.drain(..) {
                        match item {
                            ContentItem::Node(child_elem) => {
                                out.push((child_elem, None, None));
                            }
                            ContentItem::Let(l) => {
                                if let Some(LetValue::Node(child_elem)) = l.value {
                                    out.push((
                                        child_elem,
                                        Some(l.name.as_str().to_string()),
                                        None,
                                    ));
                                }
                            }
                            _ => {}
                        }
                    }
                    out
                }
            };

        for item in &slot.items {
            match item {
                ContentItem::Text(chunk) => {
                    pending_inline_items.push(ContentItem::Text(chunk.clone()));
                }
                ContentItem::InlineExpr(ie) => {
                    pending_inline_items.push(ContentItem::InlineExpr(ie.clone()));
                }
                ContentItem::Node(child_elem) => {
                    if is_inline_element(child_elem, registry)
                        || child_elem.name.as_str() == "Deposit"
                    {
                        pending_inline_items.push(ContentItem::Node(child_elem.clone()));
                    } else if child_elem.name.as_str() == "Collect" {
                        for (elem, var_name, raw_text) in
                            drain_flushed_inline_items(&mut pending_inline_items)
                        {
                            consumer_child_entries.push(ConsumerChildEntry {
                                elem,
                                var_name,
                                raw_text,
                                inline_expr: None,
                                caller_inline_scope: Some(make_caller_inline_scope()),
                                caller_lexical_scope: lexical_scope,
                                owned_caller_lexical_scope: None,
                                caller_env_scope: caller_env_scope.clone(),
                                caller_enclosing_component_id: ctx.enclosing_component_id,
                                caller_enclosing_num_children: ctx.enclosing_num_children,
                                caller_enclosing_instantiated_children: ctx
                                    .enclosing_instantiated_children,
                                caller_shadowed_ports: ctx.shadowed_ports,
                                owned_shadowed_ports: None,
                                instantiated_ids: vec![instantiated_children_ids],
                                forwarded_directives: Vec::new(),
                                deposit_payload_idx: None,
                                owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: None,
                            });
                        }
                        let dep_indices = resolve_collect_deposit_indices(
                            child_elem,
                            ctx,
                            lexical_scope,
                            caller_env_scope,
                            doc,
                            node_fonts,
                        )?;
                        for &dep_idx in dep_indices {
                            let payload = &doc.deposits[dep_idx].payload;
                            consumer_child_entries.push(ConsumerChildEntry {
                                elem: payload.elem.clone(),
                                var_name: payload.var_name.clone(),
                                raw_text: payload.raw_text.clone(),
                                inline_expr: None,
                                caller_inline_scope: None,
                                caller_lexical_scope: lexical_scope,
                                owned_caller_lexical_scope: Some(std::rc::Rc::new(RefCell::new(
                                    payload.caller_lexical_scope.clone(),
                                ))),
                                caller_env_scope: payload.caller_env_scope.clone(),
                                caller_enclosing_component_id: payload
                                    .caller_enclosing_component_id,
                                caller_enclosing_num_children: payload
                                    .caller_enclosing_num_children,
                                caller_enclosing_instantiated_children: None,
                                caller_shadowed_ports: None,
                                owned_shadowed_ports: (!payload
                                    .caller_shadowed_ports
                                    .is_empty())
                                    .then(|| payload.caller_shadowed_ports.clone()),
                                instantiated_ids: vec![instantiated_children_ids],
                                forwarded_directives: Vec::new(),
                                deposit_payload_idx: Some(dep_idx),
                                owned_children: payload.outer_consumer_children.clone(),
                                caller_consumer_children: None,
                                structural_match: None,
                            });
                        }
                    } else {
                        for (elem, var_name, raw_text) in
                            drain_flushed_inline_items(&mut pending_inline_items)
                        {
                            consumer_child_entries.push(ConsumerChildEntry {
                                elem,
                                var_name,
                                raw_text,
                                inline_expr: None,
                                caller_inline_scope: Some(make_caller_inline_scope()),
                                caller_lexical_scope: lexical_scope,
                                owned_caller_lexical_scope: None,
                                caller_env_scope: caller_env_scope.clone(),
                                caller_enclosing_component_id: ctx.enclosing_component_id,
                                caller_enclosing_num_children: ctx.enclosing_num_children,
                                caller_enclosing_instantiated_children: ctx
                                    .enclosing_instantiated_children,
                                caller_shadowed_ports: ctx.shadowed_ports,
                                owned_shadowed_ports: None,
                                instantiated_ids: vec![instantiated_children_ids],
                                forwarded_directives: Vec::new(),
                                deposit_payload_idx: None,
                                owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: None,
                            });
                        }
                        consumer_child_entries.push(ConsumerChildEntry {
                            elem: child_elem.clone(),
                            var_name: None,
                            raw_text: None,
                            inline_expr: None,
                            caller_inline_scope: None,
                            caller_lexical_scope: lexical_scope,
                            owned_caller_lexical_scope: None,
                            caller_env_scope: caller_env_scope.clone(),
                            caller_enclosing_component_id: ctx.enclosing_component_id,
                            caller_enclosing_num_children: ctx.enclosing_num_children,
                            caller_enclosing_instantiated_children: ctx
                                .enclosing_instantiated_children,
                            caller_shadowed_ports: ctx.shadowed_ports,
                            owned_shadowed_ports: None,
                            instantiated_ids: vec![instantiated_children_ids],
                            forwarded_directives: Vec::new(),
                            deposit_payload_idx: None,
                            owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: None,
                        });
                    }
                }
                ContentItem::Let(l) => {
                    if let Some(LetValue::Node(child_elem)) = &l.value {
                        validate_node_type_annotation(
                            child_elem.name.as_str(),
                            child_elem.span,
                            l.type_annotation.as_ref(),
                            ctx.enums,
                            registry,
                        )?;
                        if is_non_flow_decl_name(child_elem.name.as_str()) {
                            // Expanded into caller lexical_scope in expand_caller_slot_envs.
                        } else if is_inline_element(child_elem, registry)
                            || child_elem.name.as_str() == "Deposit"
                        {
                            pending_inline_items.push(ContentItem::Let(l.clone()));
                        } else if child_elem.name.as_str() == "Collect" {
                            for (elem, var_name, raw_text) in
                                drain_flushed_inline_items(&mut pending_inline_items)
                            {
                                consumer_child_entries.push(ConsumerChildEntry {
                                    elem,
                                    var_name,
                                    raw_text,
                                    inline_expr: None,
                                    caller_inline_scope: Some(make_caller_inline_scope()),
                                    caller_lexical_scope: lexical_scope,
                                    owned_caller_lexical_scope: None,
                                    caller_env_scope: caller_env_scope.clone(),
                                    caller_enclosing_component_id: ctx.enclosing_component_id,
                                    caller_enclosing_num_children: ctx.enclosing_num_children,
                                    caller_enclosing_instantiated_children: ctx
                                        .enclosing_instantiated_children,
                                    caller_shadowed_ports: ctx.shadowed_ports,
                                    owned_shadowed_ports: None,
                                    instantiated_ids: vec![instantiated_children_ids],
                                    forwarded_directives: Vec::new(),
                                    deposit_payload_idx: None,
                                    owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: None,
                                });
                            }
                            let dep_indices = resolve_collect_deposit_indices(
                                child_elem,
                                ctx,
                                lexical_scope,
                                caller_env_scope,
                                doc,
                                node_fonts,
                            )?;
                            for &dep_idx in dep_indices {
                                let payload = &doc.deposits[dep_idx].payload;
                                consumer_child_entries.push(ConsumerChildEntry {
                                    elem: payload.elem.clone(),
                                    var_name: payload.var_name.clone(),
                                    raw_text: payload.raw_text.clone(),
                                    inline_expr: None,
                                    caller_inline_scope: None,
                                    caller_lexical_scope: lexical_scope,
                                    owned_caller_lexical_scope: Some(std::rc::Rc::new(
                                        RefCell::new(payload.caller_lexical_scope.clone()),
                                    )),
                                    caller_env_scope: payload.caller_env_scope.clone(),
                                    caller_enclosing_component_id: payload
                                        .caller_enclosing_component_id,
                                    caller_enclosing_num_children: payload
                                        .caller_enclosing_num_children,
                                    caller_enclosing_instantiated_children: None,
                                    caller_shadowed_ports: None,
                                    owned_shadowed_ports: (!payload
                                        .caller_shadowed_ports
                                        .is_empty())
                                        .then(|| payload.caller_shadowed_ports.clone()),
                                    instantiated_ids: vec![instantiated_children_ids],
                                    forwarded_directives: Vec::new(),
                                    deposit_payload_idx: Some(dep_idx),
                                    owned_children: payload.outer_consumer_children.clone(),
                                caller_consumer_children: None,
                                structural_match: None,
                                });
                            }
                        } else {
                            for (elem, var_name, raw_text) in
                                drain_flushed_inline_items(&mut pending_inline_items)
                            {
                                consumer_child_entries.push(ConsumerChildEntry {
                                    elem,
                                    var_name,
                                    raw_text,
                                    inline_expr: None,
                                    caller_inline_scope: Some(make_caller_inline_scope()),
                                    caller_lexical_scope: lexical_scope,
                                    owned_caller_lexical_scope: None,
                                    caller_env_scope: caller_env_scope.clone(),
                                    caller_enclosing_component_id: ctx.enclosing_component_id,
                                    caller_enclosing_num_children: ctx.enclosing_num_children,
                                    caller_enclosing_instantiated_children: ctx
                                        .enclosing_instantiated_children,
                                    caller_shadowed_ports: ctx.shadowed_ports,
                                    owned_shadowed_ports: None,
                                    instantiated_ids: vec![instantiated_children_ids],
                                    forwarded_directives: Vec::new(),
                                    deposit_payload_idx: None,
                                    owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: None,
                                });
                            }
                            consumer_child_entries.push(ConsumerChildEntry {
                                elem: child_elem.clone(),
                                var_name: Some(l.name.as_str().to_string()),
                                raw_text: None,
                                inline_expr: None,
                                caller_inline_scope: None,
                                caller_lexical_scope: lexical_scope,
                                owned_caller_lexical_scope: None,
                                caller_env_scope: caller_env_scope.clone(),
                                caller_enclosing_component_id: ctx.enclosing_component_id,
                                caller_enclosing_num_children: ctx.enclosing_num_children,
                                caller_enclosing_instantiated_children: ctx
                                    .enclosing_instantiated_children,
                                caller_shadowed_ports: ctx.shadowed_ports,
                                owned_shadowed_ports: None,
                                instantiated_ids: vec![instantiated_children_ids],
                                forwarded_directives: Vec::new(),
                                deposit_payload_idx: None,
                                owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: None,
                            });
                        }
                    } else if let Some(LetValue::Match(m)) = &l.value {
                        for (elem, var_name, raw_text) in
                            drain_flushed_inline_items(&mut pending_inline_items)
                        {
                            consumer_child_entries.push(ConsumerChildEntry {
                                elem,
                                var_name,
                                raw_text,
                                inline_expr: None,
                                caller_inline_scope: Some(make_caller_inline_scope()),
                                caller_lexical_scope: lexical_scope,
                                owned_caller_lexical_scope: None,
                                caller_env_scope: caller_env_scope.clone(),
                                caller_enclosing_component_id: ctx.enclosing_component_id,
                                caller_enclosing_num_children: ctx.enclosing_num_children,
                                caller_enclosing_instantiated_children: ctx
                                    .enclosing_instantiated_children,
                                caller_shadowed_ports: ctx.shadowed_ports,
                                owned_shadowed_ports: None,
                                instantiated_ids: vec![instantiated_children_ids],
                                forwarded_directives: Vec::new(),
                                deposit_payload_idx: None,
                                owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                                structural_match: None,
                            });
                        }
                        consumer_child_entries.push(ConsumerChildEntry {
                            elem: ElementNode {
                                name: Ident::new("__MatchSlot", m.span),
                                key: None,
                                ports: Vec::new(),
                                content: None,
                                span: m.span,
                                handle: None,
                            },
                            var_name: Some(l.name.as_str().to_string()),
                            raw_text: None,
                            inline_expr: None,
                            caller_inline_scope: None,
                            caller_lexical_scope: lexical_scope,
                            owned_caller_lexical_scope: None,
                            caller_env_scope: caller_env_scope.clone(),
                            caller_enclosing_component_id: ctx.enclosing_component_id,
                            caller_enclosing_num_children: ctx.enclosing_num_children,
                            caller_enclosing_instantiated_children: ctx
                                .enclosing_instantiated_children,
                            caller_shadowed_ports: ctx.shadowed_ports,
                            owned_shadowed_ports: None,
                            instantiated_ids: vec![instantiated_children_ids],
                            forwarded_directives: Vec::new(),
                            deposit_payload_idx: None,
                            owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                            structural_match: Some(m.clone()),
                        });
                    }
                }
                ContentItem::Match(m) => {
                    for (elem, var_name, raw_text) in
                        drain_flushed_inline_items(&mut pending_inline_items)
                    {
                        consumer_child_entries.push(ConsumerChildEntry {
                            elem,
                            var_name,
                            raw_text,
                            inline_expr: None,
                            caller_inline_scope: Some(make_caller_inline_scope()),
                            caller_lexical_scope: lexical_scope,
                            owned_caller_lexical_scope: None,
                            caller_env_scope: caller_env_scope.clone(),
                            caller_enclosing_component_id: ctx.enclosing_component_id,
                            caller_enclosing_num_children: ctx.enclosing_num_children,
                            caller_enclosing_instantiated_children: ctx
                                .enclosing_instantiated_children,
                            caller_shadowed_ports: ctx.shadowed_ports,
                            owned_shadowed_ports: None,
                            instantiated_ids: vec![instantiated_children_ids],
                            forwarded_directives: Vec::new(),
                            deposit_payload_idx: None,
                            owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                            structural_match: None,
                        });
                    }
                    consumer_child_entries.push(ConsumerChildEntry {
                        elem: ElementNode {
                            name: Ident::new("__MatchSlot", m.span),
                            key: None,
                            ports: Vec::new(),
                            content: None,
                            span: m.span,
                            handle: None,
                        },
                        var_name: None,
                        raw_text: None,
                        inline_expr: None,
                        caller_inline_scope: None,
                        caller_lexical_scope: lexical_scope,
                        owned_caller_lexical_scope: None,
                        caller_env_scope: caller_env_scope.clone(),
                        caller_enclosing_component_id: ctx.enclosing_component_id,
                        caller_enclosing_num_children: ctx.enclosing_num_children,
                        caller_enclosing_instantiated_children: ctx
                            .enclosing_instantiated_children,
                        caller_shadowed_ports: ctx.shadowed_ports,
                        owned_shadowed_ports: None,
                        instantiated_ids: vec![instantiated_children_ids],
                        forwarded_directives: Vec::new(),
                        deposit_payload_idx: None,
                        owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: Some(m.clone()),
                    });
                }
                ContentItem::ParagraphBreak(_) => {
                    for (elem, var_name, raw_text) in
                        drain_flushed_inline_items(&mut pending_inline_items)
                    {
                        consumer_child_entries.push(ConsumerChildEntry {
                            elem,
                            var_name,
                            raw_text,
                            inline_expr: None,
                            caller_inline_scope: Some(make_caller_inline_scope()),
                            caller_lexical_scope: lexical_scope,
                            owned_caller_lexical_scope: None,
                            caller_env_scope: caller_env_scope.clone(),
                            caller_enclosing_component_id: ctx.enclosing_component_id,
                            caller_enclosing_num_children: ctx.enclosing_num_children,
                            caller_enclosing_instantiated_children: ctx
                                .enclosing_instantiated_children,
                            caller_shadowed_ports: ctx.shadowed_ports,
                            owned_shadowed_ports: None,
                            instantiated_ids: vec![instantiated_children_ids],
                            forwarded_directives: Vec::new(),
                            deposit_payload_idx: None,
                            owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: None,
                        });
                    }
                }
                ContentItem::Children(forward_dir) => {
                    for (elem, var_name, raw_text) in
                        drain_flushed_inline_items(&mut pending_inline_items)
                    {
                        consumer_child_entries.push(ConsumerChildEntry {
                            elem,
                            var_name,
                            raw_text,
                            inline_expr: None,
                            caller_inline_scope: Some(make_caller_inline_scope()),
                            caller_lexical_scope: lexical_scope,
                            owned_caller_lexical_scope: None,
                            caller_env_scope: caller_env_scope.clone(),
                            caller_enclosing_component_id: ctx.enclosing_component_id,
                            caller_enclosing_num_children: ctx.enclosing_num_children,
                            caller_enclosing_instantiated_children: ctx
                                .enclosing_instantiated_children,
                            caller_shadowed_ports: ctx.shadowed_ports,
                            owned_shadowed_ports: None,
                            instantiated_ids: vec![instantiated_children_ids],
                            forwarded_directives: Vec::new(),
                            deposit_payload_idx: None,
                            owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: None,
                        });
                    }
                    for port in &forward_dir.ports {
                        if port.name.as_str() == "parent" {
                            return Err(CompileError::ReservedPort {
                                node: "Children".to_string(),
                                port: "parent".to_string(),
                                span: port.name.span,
                            });
                        }
                    }
                    if let Some(outer_entries) = ctx.consumer_children {
                        for outer_entry in outer_entries {
                            let mut entry = outer_entry.clone();
                            entry.instantiated_ids.push(instantiated_children_ids);
                            if !forward_dir.ports.is_empty() {
                                entry.forwarded_directives.push(ForwardedChildrenDirective {
                                    ports: &forward_dir.ports,
                                    parent_id: ctx.comp_node_id,
                                    parent_name: comp_def.name.as_str(),
                                    parent_ports: comp_scope_ports.to_vec(),
                                    lexical_scope,
                                    env_scope: caller_env_scope.clone(),
                                    enclosing_component_id: ctx.enclosing_component_id,
                                    enclosing_num_children: ctx.enclosing_num_children,
                                    enclosing_instantiated_children: ctx
                                        .enclosing_instantiated_children,
                                    shadowed_ports: ctx.shadowed_ports,
                                    comp_ports: None,
                                    declared_state_names: None,
                                });
                            }
                            consumer_child_entries.push(entry);
                        }
                    }
                }
                ContentItem::Alias(_)
                | ContentItem::State(_)
                | ContentItem::Env(_)
                | ContentItem::Assert(_) => {}
            }
        }
        for (elem, var_name, raw_text) in
            drain_flushed_inline_items(&mut pending_inline_items)
        {
            consumer_child_entries.push(ConsumerChildEntry {
                elem,
                var_name,
                raw_text,
                inline_expr: None,
                caller_inline_scope: Some(make_caller_inline_scope()),
                caller_lexical_scope: lexical_scope,
                owned_caller_lexical_scope: None,
                caller_env_scope: caller_env_scope.clone(),
                caller_enclosing_component_id: ctx.enclosing_component_id,
                caller_enclosing_num_children: ctx.enclosing_num_children,
                caller_enclosing_instantiated_children: ctx
                    .enclosing_instantiated_children,
                caller_shadowed_ports: ctx.shadowed_ports,
                owned_shadowed_ports: None,
                instantiated_ids: vec![instantiated_children_ids],
                forwarded_directives: Vec::new(),
                deposit_payload_idx: None,
                owned_children: Vec::new(),
                        caller_consumer_children: ctx.consumer_children,
                        structural_match: None,
            });
        }
    }

    Ok(consumer_child_entries)
}

/// Applies forwarded `\Children(...)` ambient port directives from outer component wrappers to a consumer child.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_forwarded_directives(
    forwarded_directives: &[ForwardedChildrenDirective<'_>],
    child_node_id: NodeId,
    prev_sibling: Option<NodeId>,
    has_next_sibling: bool,
    nodes: &[ExpandedNode],
    node_fonts: &HashMap<NodeId, NodeId>,
    enums: &HashMap<String, EnumDef>,
    merged_ports: &mut HashMap<String, Expr>,
    authored_ambient_ports: &mut HashMap<String, Expr>,
) -> Result<(), CompileError> {
    let empty_children: [NodeId; 0] = [];
    for fwd in forwarded_directives {
        let fwd_lexical_borrow = fwd.lexical_scope.borrow();
        let fwd_inst_borrow = fwd.enclosing_instantiated_children.map(|c| c.borrow());
        let fwd_child_ids: &[NodeId] = match &fwd_inst_borrow {
            Some(b) => b.as_slice(),
            None => &empty_children,
        };
        let mut fwd_scope_ctx = ScopeContext {
            current_node: child_node_id,
            parent_node: Some(fwd.parent_id),
            parent_name: Some(fwd.parent_name),
            prev_sibling,
            has_next_sibling,
            child_ids: fwd_child_ids,
            num_children: fwd.enclosing_num_children,
            child_node: Some(child_node_id),
            nodes,
            shadowed_ports: fwd.shadowed_ports,
            is_event_port: false,
            parent_ports: &fwd.parent_ports,
            lexical_scope: &fwd_lexical_borrow,
            env_scope: &fwd.env_scope,
            node_fonts,
            enclosing_component: fwd.enclosing_component_id,
            self_target: SelfTarget::Literal(child_node_id),
            comp_ports: fwd.comp_ports,
            declared_state_names: fwd.declared_state_names,
            enums,
            in_page_template: false,
        };
        for ambient in fwd.ports {
            fwd_scope_ctx.is_event_port = ambient.name.as_str().starts_with("on_");
            let rewritten = rewrite_expr(&ambient.expr, &fwd_scope_ctx)?;
            merged_ports.insert(ambient.name.as_str().to_string(), rewritten);
            authored_ambient_ports
                .insert(ambient.name.as_str().to_string(), ambient.expr.clone());
        }
    }
    Ok(())
}

/// Expands `\env` bindings declared inside a caller's content slot when `\Children` is reached.
#[allow(clippy::too_many_arguments)]
pub(super) fn expand_caller_slot_envs(
    ctx: &InstanceContext<'_>,
    instance: &ElementNode,
    comp_def: &ComponentDef,
    comp_scope_ports: &[String],
    lexical_scope: &RefCell<HashMap<Symbol, LexicalBinding>>,
    children_env_scope: &mut HashMap<String, EnvEntry>,
    registry: &HashMap<String, Vec<ComponentDef>>,
    doc: &mut ExpandedDocument,
    node_fonts: &mut HashMap<NodeId, NodeId>,
    all_children_ids: &mut Vec<NodeId>,
) -> Result<(), CompileError> {
    let Some(slot) = &instance.content else {
        return Ok(());
    };
    for item in &slot.items {
        if let ContentItem::Env(env_binding) = item {
            if let Some(raw_expr) = &env_binding.value {
                match raw_expr {
                    Expr::Node(elem) if !super::is_value_node_name(elem.name.as_str()) => {
                        validate_node_type_annotation(
                            elem.name.as_str(),
                            elem.span,
                            env_binding.type_annotation.as_ref(),
                            ctx.enums,
                            registry,
                        )?;
                        let elem_ctx = ElementContext {
                            parent_id: Some(ctx.comp_node_id),
                            parent_name: Some(comp_def.name.as_str()),
                            prev_sibling_id: None,
                            has_next_sibling: false,
                            parent_ports: comp_scope_ports,
                            lexical_scope,
                            top_level_scope: ctx.top_level_scope,
                            env_scope: children_env_scope,
                            enclosing_component_id: ctx.enclosing_component_id,
                            enclosing_num_children: ctx.enclosing_num_children,
                            enclosing_instantiated_children: ctx.enclosing_instantiated_children,
                            shadowed_ports: ctx.shadowed_ports,
                            is_let: false,
                            ambient_authored_ports: None,
                            enums: ctx.enums,
                            active_scope_id: ctx.active_scope_id,
                            consumer_children: None,
                            in_paged_flow: ctx.in_paged_flow,
                            in_page_template: ctx.in_page_template,
                            in_unbreakable_flow_container: ctx.in_unbreakable_flow_container,
                            enclosing_comp_ports: None,
                        };
                        let env_node_id =
                            expand_element(elem, &elem_ctx, registry, doc, node_fonts)?;
                        doc.get_node_mut(env_node_id).unwrap().var_name =
                            Some(env_binding.name.as_str().to_string());
                        all_children_ids.push(env_node_id);
                        lexical_scope.borrow_mut().insert(
                            env_binding.name.name,
                            LexicalBinding::Node(env_node_id),
                        );
                        let bound_expr =
                            Expr::Ident(Ident::from_node(env_node_id, elem.span));
                        children_env_scope.insert(
                            env_binding.name.as_str().to_string(),
                            EnvEntry::Bound(bound_expr),
                        );
                        if elem.name.as_str() == "Font" {
                            node_fonts.insert(env_node_id, env_node_id);
                        }
                    }
                    _ => {
                        let rewritten = {
                            let scope_borrow = lexical_scope.borrow();
                            let empty_children: [NodeId; 0] = [];
                            let caller_inst_borrow =
                                ctx.enclosing_instantiated_children.map(|c| c.borrow());
                            let caller_child_ids: &[NodeId] = match &caller_inst_borrow {
                                Some(b) => b.as_slice(),
                                None => &empty_children,
                            };
                            let scope_ctx = ScopeContext::from_instance(
                                ctx,
                                &doc.nodes,
                                &scope_borrow,
                                children_env_scope,
                                node_fonts,
                                caller_child_ids,
                            );
                            let pre = super::typecheck::pre_coerce_ast_for_type(
                                raw_expr,
                                env_binding.type_annotation.as_ref(),
                            );
                            rewrite_expr(&pre, &scope_ctx)?
                        };
                        let rewritten = coerce_typed_binding_expr(
                            rewritten,
                            env_binding.type_annotation.as_ref(),
                        );
                        doc.push_local_binding(
                            rewritten.clone(),
                            env_binding
                                .type_annotation
                                .as_ref()
                                .map(|t| t.name.as_str().to_string()),
                            raw_expr.span(),
                        );
                        lexical_scope.borrow_mut().insert(
                            env_binding.name.name,
                            LexicalBinding::Expr(rewritten.clone()),
                        );
                        children_env_scope.insert(
                            env_binding.name.as_str().to_string(),
                            EnvEntry::Bound(rewritten),
                        );
                    }
                }
            } else {
                lexical_scope.borrow_mut().insert(
                    env_binding.name.name,
                    LexicalBinding::Uninitialized,
                );
                children_env_scope
                    .insert(env_binding.name.as_str().to_string(), EnvEntry::Tombstone);
            }
        } else if let ContentItem::Let(let_binding) = item {
            if let Some(LetValue::Expr(raw_expr)) = &let_binding.value {
                let is_expr_def = matches!(raw_expr, Expr::ExprDef(_));
                let needs_init = is_expr_def
                    || matches!(
                        lexical_scope.borrow().get(&let_binding.name.name),
                        None | Some(LexicalBinding::Uninitialized)
                    );
                if needs_init {
                    let rewritten = {
                        let scope_borrow = lexical_scope.borrow();
                        let empty_children: [NodeId; 0] = [];
                        let caller_inst_borrow =
                            ctx.enclosing_instantiated_children.map(|c| c.borrow());
                        let caller_child_ids: &[NodeId] = match &caller_inst_borrow {
                            Some(b) => b.as_slice(),
                            None => &empty_children,
                        };
                        let scope_ctx = ScopeContext::from_instance(
                            ctx,
                            &doc.nodes,
                            &scope_borrow,
                            children_env_scope,
                            node_fonts,
                            caller_child_ids,
                        );
                        let pre = super::typecheck::pre_coerce_ast_for_type(
                            raw_expr,
                            let_binding.type_annotation.as_ref(),
                        );
                        rewrite_expr(&pre, &scope_ctx)?
                    };
                    let rewritten = coerce_typed_binding_expr(
                        rewritten,
                        let_binding.type_annotation.as_ref(),
                    );
                    doc.push_local_binding(
                        rewritten.clone(),
                        let_binding
                            .type_annotation
                            .as_ref()
                            .map(|t| t.name.as_str().to_string()),
                        raw_expr.span(),
                    );
                    lexical_scope.borrow_mut().insert(
                        let_binding.name.name,
                        LexicalBinding::Expr(rewritten),
                    );
                }
            } else if let Some(LetValue::Node(elem)) = &let_binding.value {
                if is_non_flow_decl_name(elem.name.as_str()) {
                    let elem_ctx = ElementContext {
                        parent_id: Some(ctx.comp_node_id),
                        parent_name: Some(comp_def.name.as_str()),
                        prev_sibling_id: None,
                        has_next_sibling: false,
                        parent_ports: comp_scope_ports,
                        lexical_scope,
                        top_level_scope: ctx.top_level_scope,
                        env_scope: children_env_scope,
                        enclosing_component_id: ctx.enclosing_component_id,
                        enclosing_num_children: ctx.enclosing_num_children,
                        enclosing_instantiated_children: ctx.enclosing_instantiated_children,
                        shadowed_ports: ctx.shadowed_ports,
                        is_let: true,
                        ambient_authored_ports: None,
                        enums: ctx.enums,
                        active_scope_id: ctx.active_scope_id,
                        consumer_children: ctx.consumer_children,
                        in_paged_flow: ctx.in_paged_flow,
                        in_page_template: ctx.in_page_template,
                        in_unbreakable_flow_container: ctx.in_unbreakable_flow_container,
                        enclosing_comp_ports: None,
                    };
                    let decl_node_id =
                        expand_element(elem, &elem_ctx, registry, doc, node_fonts)?;
                    doc.get_node_mut(decl_node_id).unwrap().var_name =
                        Some(let_binding.name.as_str().to_string());
                    lexical_scope.borrow_mut().insert(
                        let_binding.name.name,
                        LexicalBinding::Node(decl_node_id),
                    );
                }
            }
        }
    }
    Ok(())
}

/// Expands consumer children at a `\Children(...)` directive inside a block or `\InlineBox` component body.
#[allow(clippy::too_many_arguments)]
pub(super) fn expand_block_consumer_children(
    ctx: &InstanceContext<'_>,
    comp_def: &ComponentDef,
    dir: &ChildrenDirective,
    comp_scope_ports: &[String],
    internal_scope_ports: &[String],
    comp_shadowed_ports: &HashSet<String>,
    comp_ports: &HashMap<String, Expr>,
    declared_state_names: &HashSet<String>,
    num_consumer_children: usize,
    instantiated_children_ids: &RefCell<Vec<NodeId>>,
    local_scope: &RefCell<HashMap<Symbol, LexicalBinding>>,
    children_env_scope: &HashMap<String, EnvEntry>,
    consumer_child_entries: &[ConsumerChildEntry<'_>],
    registry: &HashMap<String, Vec<ComponentDef>>,
    doc: &mut ExpandedDocument,
    node_fonts: &mut HashMap<NodeId, NodeId>,
    all_children_ids: &mut Vec<NodeId>,
) -> Result<(), CompileError> {
    let mut last_consumer_child_id = None;
    let mut dir_children_ids = Vec::with_capacity(num_consumer_children);
    for (child_idx, entry) in consumer_child_entries.iter().enumerate() {
        let child_elem = &entry.elem;
        let var_name = &entry.var_name;
        let is_directive = is_non_layout_pagination_directive(child_elem.name.as_str());
        let has_next_consumer_child = !is_directive
            && consumer_child_entries[child_idx + 1..]
                .iter()
                .any(|e| !is_non_layout_pagination_directive(e.elem.name.as_str()));

        let mut entry_env_scope = entry.caller_env_scope.clone();
        for (k, v) in children_env_scope.iter() {
            if entry.deposit_payload_idx.is_some()
                && k != "clip"
                && entry_env_scope.contains_key(k)
            {
                continue;
            }
            entry_env_scope.insert(k.clone(), v.clone());
        }

        if let Some(ref smatch) = entry.structural_match {
            let slot_or_last = expand_structural_match_in_block_container(
                smatch,
                var_name.as_deref(),
                ctx,
                comp_def,
                dir,
                comp_scope_ports,
                internal_scope_ports,
                comp_shadowed_ports,
                comp_ports,
                declared_state_names,
                num_consumer_children,
                instantiated_children_ids,
                local_scope,
                entry,
                &entry_env_scope,
                last_consumer_child_id,
                has_next_consumer_child,
                registry,
                doc,
                node_fonts,
                all_children_ids,
                &mut dir_children_ids,
            )?;
            if let Some(last_id) = slot_or_last {
                last_consumer_child_id = Some(last_id);
            }
            continue;
        }

        if is_directive {
            let elem_ctx = ElementContext {
                parent_id: Some(ctx.comp_node_id),
                parent_name: Some(comp_def.name.as_str()),
                prev_sibling_id: last_consumer_child_id,
                has_next_sibling: false,
                parent_ports: comp_scope_ports,
                lexical_scope: entry.effective_lexical_scope(),
                top_level_scope: ctx.top_level_scope,
                env_scope: &entry_env_scope,
                enclosing_component_id: entry.caller_enclosing_component_id,
                enclosing_num_children: entry.caller_enclosing_num_children,
                enclosing_instantiated_children: entry.caller_enclosing_instantiated_children,
                shadowed_ports: entry.effective_shadowed_ports(),
                is_let: var_name.is_some(),
                ambient_authored_ports: None,
                enums: ctx.enums,
                active_scope_id: ctx.active_scope_id,
                consumer_children: None,
                in_paged_flow: ctx.in_paged_flow,
                in_page_template: ctx.in_page_template,
                in_unbreakable_flow_container: ctx.in_unbreakable_flow_container,
                enclosing_comp_ports: None,
            };
            let child_id = expand_element(child_elem, &elem_ctx, registry, doc, node_fonts)?;
            if let Some(v_name) = var_name {
                doc.get_node_mut(child_id).unwrap().var_name = Some(v_name.clone());
                entry
                    .effective_lexical_scope()
                    .borrow_mut()
                    .insert(Symbol::new(v_name), LexicalBinding::Node(child_id));
            }
            all_children_ids.push(child_id);
            continue;
        }

        let mut merged_ports = HashMap::new();
        let mut authored_ambient_ports = HashMap::new();

        // Ambient rules from \Children are authored inside the component (Tier 3)
        let child_node_id = NodeId(doc.nodes.len());
        {
            let local_borrow = local_scope.borrow();
            let inst_borrow = instantiated_children_ids.borrow();
            let mut ambient_scope_ctx = ScopeContext::from_instance(
                ctx,
                &doc.nodes,
                &local_borrow,
                &entry_env_scope,
                node_fonts,
                &inst_borrow,
            )
            .with_parent(
                Some(ctx.comp_node_id),
                Some(comp_def.name.as_str()),
                internal_scope_ports,
            )
            .with_siblings(last_consumer_child_id, has_next_consumer_child)
            .with_children(&inst_borrow, num_consumer_children)
            .with_child_node(Some(child_node_id))
            .with_shadowed_ports(Some(comp_shadowed_ports))
            .with_enclosing_component(Some(ctx.comp_node_id))
            .with_self_target(SelfTarget::Literal(child_node_id))
            .with_comp_state(Some(comp_ports), Some(declared_state_names));
            ambient_scope_ctx.current_node = child_node_id;

            for ambient in &dir.ports {
                ambient_scope_ctx.is_event_port = ambient.name.as_str().starts_with("on_");
                let rewritten = rewrite_expr(&ambient.expr, &ambient_scope_ctx)?;
                merged_ports.insert(ambient.name.as_str().to_string(), rewritten);
                authored_ambient_ports
                    .insert(ambient.name.as_str().to_string(), ambient.expr.clone());
            }
        }

        // Forwarded \Children(...) directives from outer component wrappers
        apply_forwarded_directives(
            &entry.forwarded_directives,
            child_node_id,
            last_consumer_child_id,
            has_next_consumer_child,
            &doc.nodes,
            node_fonts,
            ctx.enums,
            &mut merged_ports,
            &mut authored_ambient_ports,
        )?;

        // Explicit child ports override ambient rules (Tier 4 > Tier 3)
        for explicit in &child_elem.ports {
            merged_ports.insert(explicit.name.as_str().to_string(), explicit.expr.clone());
            authored_ambient_ports.remove(explicit.name.as_str());
        }

        let mut wired_elem = child_elem.clone();
        if wired_elem.name.as_str() == "Text" {
            if let (Some(ref mut cslot), Some(ref caller)) =
                (&mut wired_elem.content, &entry.caller_inline_scope)
            {
                let has_unrewritten = cslot
                    .items
                    .iter()
                    .any(|it| matches!(it, ContentItem::InlineExpr(ie) if !ie.pre_rewritten));
                if has_unrewritten {
                    let empty_children: [NodeId; 0] = [];
                    let lexical_borrow = entry.effective_lexical_scope().borrow();
                    let enc_borrow = entry
                        .caller_enclosing_instantiated_children
                        .map(|c| c.borrow());
                    let enc_ids: &[NodeId] = match &enc_borrow {
                        Some(b) => b.as_slice(),
                        None => &empty_children,
                    };
                    for it in &mut cslot.items {
                        if let ContentItem::InlineExpr(ie) = it {
                            if !ie.pre_rewritten {
                                ie.expr = super::text_flow::rewrite_inline_expr_in_caller_scope(
                                    ie,
                                    caller,
                                    &lexical_borrow,
                                    &entry.caller_env_scope,
                                    entry.caller_enclosing_component_id,
                                    entry.caller_enclosing_num_children,
                                    enc_ids,
                                    entry.effective_shadowed_ports(),
                                    &doc.nodes,
                                    node_fonts,
                                    ctx.enums,
                                    ctx.in_page_template,
                                )?;
                                ie.pre_rewritten = true;
                            }
                        }
                    }
                }
            }
        }
        wired_elem.ports = merged_ports
            .into_iter()
            .map(|(name, expr)| PortBinding {
                name: Ident::new(name, child_elem.span),
                expr,
                span: child_elem.span,
            })
            .collect();

        let sub_lex_cells: Vec<std::rc::Rc<RefCell<HashMap<Symbol, LexicalBinding>>>> = entry
            .owned_children
            .iter()
            .map(|oc| std::rc::Rc::new(RefCell::new(oc.caller_lexical_scope.clone())))
            .collect();
        let sub_entries: Vec<ConsumerChildEntry<'_>> = entry
            .owned_children
            .iter()
            .zip(sub_lex_cells.iter())
            .map(|(oc, lex_rc)| ConsumerChildEntry {
                elem: oc.elem.clone(),
                var_name: oc.var_name.clone(),
                raw_text: oc.raw_text.clone(),
                inline_expr: None,
                caller_inline_scope: None,
                caller_lexical_scope: entry.effective_lexical_scope(),
                owned_caller_lexical_scope: Some(std::rc::Rc::clone(lex_rc)),
                caller_env_scope: oc.caller_env_scope.clone(),
                caller_enclosing_component_id: oc.caller_enclosing_component_id,
                caller_enclosing_num_children: oc.caller_enclosing_num_children,
                caller_enclosing_instantiated_children: None,
                caller_shadowed_ports: None,
                owned_shadowed_ports: (!oc.caller_shadowed_ports.is_empty())
                    .then(|| oc.caller_shadowed_ports.clone()),
                instantiated_ids: Vec::new(),
                forwarded_directives: Vec::new(),
                deposit_payload_idx: None,
                owned_children: oc.outer_consumer_children.clone(),
                caller_consumer_children: None,
                structural_match: None,
            })
            .collect();

        let elem_ctx = ElementContext {
            parent_id: Some(ctx.comp_node_id),
            parent_name: Some(comp_def.name.as_str()),
            prev_sibling_id: last_consumer_child_id,
            has_next_sibling: has_next_consumer_child,
            parent_ports: comp_scope_ports,
            lexical_scope: entry.effective_lexical_scope(),
            top_level_scope: ctx.top_level_scope,
            env_scope: &entry_env_scope,
            enclosing_component_id: entry.caller_enclosing_component_id,
            enclosing_num_children: entry.caller_enclosing_num_children,
            enclosing_instantiated_children: entry.caller_enclosing_instantiated_children,
            shadowed_ports: entry.effective_shadowed_ports(),
            is_let: var_name.is_some(),
            ambient_authored_ports: Some(&authored_ambient_ports),
            enums: ctx.enums,
            active_scope_id: ctx.active_scope_id,
            consumer_children: (!sub_entries.is_empty())
                .then_some(sub_entries.as_slice())
                .or(entry.caller_consumer_children),
            in_paged_flow: ctx.in_paged_flow,
            in_page_template: ctx.in_page_template,
            in_unbreakable_flow_container: ctx.in_unbreakable_flow_container,
            enclosing_comp_ports: None,
        };
        let child_id = expand_element(&wired_elem, &elem_ctx, registry, doc, node_fonts)?;
        if let Some(dep_idx) = entry.deposit_payload_idx {
            doc.active_page_deposit_nodes.push((dep_idx, child_id));
        }

        if let Some(v_name) = var_name {
            doc.get_node_mut(child_id).unwrap().var_name = Some(v_name.clone());
            entry
                .effective_lexical_scope()
                .borrow_mut()
                .insert(Symbol::new(v_name), LexicalBinding::Node(child_id));
        }

        for inst_list in &entry.instantiated_ids {
            inst_list.borrow_mut().push(child_id);
        }
        all_children_ids.push(child_id);
        dir_children_ids.push(child_id);
        last_consumer_child_id = Some(child_id);
    }
    if super::rewrite::has_any_pending_fwd_refs() {
        for pair in dir_children_ids.windows(2) {
            local_scope.borrow_mut().insert(
                Symbol::next_of(pair[0]),
                LexicalBinding::Node(pair[1]),
            );
        }
    }
    Ok(())
}

/// Expands consumer children inside a `\Span` component definition and accumulates its text, spans, inline boxes, and dynamic inline expression ports.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn expand_span_consumer_children(
    ctx: &InstanceContext<'_>,
    comp_def: &ComponentDef,
    comp_scope_ports: &[String],
    consumer_child_entries: &[ConsumerChildEntry<'_>],
    children_env_scope: &HashMap<String, EnvEntry>,
    registry: &HashMap<String, Vec<ComponentDef>>,
    doc: &mut ExpandedDocument,
    node_fonts: &mut HashMap<NodeId, NodeId>,
    all_children_ids: &mut Vec<NodeId>,
    inline_port_offset: usize,
) -> Result<(String, Vec<TextSpan>, Vec<InlineBoxSpan>, Vec<(String, Expr)>), CompileError> {
    let num_consumer_children = consumer_child_entries.len();
    let mut full_text = String::new();
    let mut span_text_spans: Vec<TextSpan> = Vec::new();
    let mut span_inline_boxes: Vec<InlineBoxSpan> = Vec::new();
    let mut span_inline_ports: Vec<(String, Expr)> = Vec::new();
    let mut last_consumer_child_id = None;
    let empty_children: [NodeId; 0] = [];

    for (child_idx, entry) in consumer_child_entries.iter().enumerate() {
        if let Some(chunk) = &entry.raw_text {
            let start = full_text.len();
            full_text.push_str(&chunk.text);
            let end = full_text.len();
            if start < end {
                span_text_spans.push(TextSpan::new(start..end).with_node(ctx.comp_node_id));
            }
            continue;
        }
        if let Some(ie) = &entry.inline_expr {
            let rewritten = if ie.pre_rewritten {
                ie.expr.clone()
            } else if let Some(ref caller) = entry.caller_inline_scope {
                let lexical_borrow = entry.effective_lexical_scope().borrow();
                let enc_borrow = entry
                    .caller_enclosing_instantiated_children
                    .map(|c| c.borrow());
                let enc_ids: &[NodeId] = match &enc_borrow {
                    Some(b) => b.as_slice(),
                    None => &empty_children,
                };
                super::text_flow::rewrite_inline_expr_in_caller_scope(
                    ie,
                    caller,
                    &lexical_borrow,
                    &entry.caller_env_scope,
                    entry.caller_enclosing_component_id,
                    entry.caller_enclosing_num_children,
                    enc_ids,
                    entry.effective_shadowed_ports(),
                    &doc.nodes,
                    node_fonts,
                    ctx.enums,
                    ctx.in_page_template,
                )?
            } else {
                ie.expr.clone()
            };
            let wrapped = super::text_flow::wrap_inline_str(rewritten, ie.span);
            let port_name = format!("__inline_{}", inline_port_offset + span_inline_ports.len());
            span_inline_ports.push((port_name.clone(), wrapped));
            let pos = full_text.len();
            span_text_spans.push(
                TextSpan::new(pos..pos)
                    .with_node(ctx.comp_node_id)
                    .with_dynamic_text_port(ctx.comp_node_id, port_name),
            );
            continue;
        }
        let has_next_consumer_child = child_idx + 1 < num_consumer_children;
        let child_elem = &entry.elem;
        let var_name = &entry.var_name;
        let is_child_span = registry
            .get(child_elem.name.as_str())
            .is_some_and(|defs| defs.iter().any(|d| d.kind == ComponentKind::Span))
            || child_elem.name.as_str() == "Link";
        let is_child_inline_box = registry
            .get(child_elem.name.as_str())
            .is_some_and(|defs| defs.iter().any(|d| d.kind == ComponentKind::InlineBox));
        if !is_child_span
            && !is_child_inline_box
            && !matches!(child_elem.name.as_str(), "Font" | "Deposit")
        {
            return Err(CompileError::Custom {
                message: format!(
                    "Cannot place non-span component '{}' inside inline \\Span '{}'; only plain text, nested \\Span, and \\InlineBox components are allowed",
                    child_elem.name.as_str(),
                    comp_def.name.as_str()
                ),
                span: child_elem.span,
            });
        }
        let mut entry_env_scope = entry.caller_env_scope.clone();
        for (k, v) in children_env_scope {
            entry_env_scope.insert(k.clone(), v.clone());
        }
        let elem_ctx = ElementContext {
            parent_id: Some(ctx.comp_node_id),
            parent_name: Some(comp_def.name.as_str()),
            prev_sibling_id: last_consumer_child_id,
            has_next_sibling: has_next_consumer_child,
            parent_ports: comp_scope_ports,
            lexical_scope: entry.effective_lexical_scope(),
            top_level_scope: ctx.top_level_scope,
            env_scope: &entry_env_scope,
            enclosing_component_id: entry.caller_enclosing_component_id,
            enclosing_num_children: entry.caller_enclosing_num_children,
            enclosing_instantiated_children: entry.caller_enclosing_instantiated_children,
            shadowed_ports: entry.effective_shadowed_ports(),
            is_let: var_name.is_some(),
            ambient_authored_ports: None,
            enums: ctx.enums,
            active_scope_id: ctx.active_scope_id,
            consumer_children: entry.caller_consumer_children,
            in_paged_flow: ctx.in_paged_flow,
            in_page_template: ctx.in_page_template,
            in_unbreakable_flow_container: ctx.in_unbreakable_flow_container,
            enclosing_comp_ports: None,
        };
        let child_id = expand_element(child_elem, &elem_ctx, registry, doc, node_fonts)?;
        if let Some(v_name) = var_name {
            doc.get_node_mut(child_id).unwrap().var_name = Some(v_name.clone());
            entry
                .effective_lexical_scope()
                .borrow_mut()
                .insert(Symbol::new(v_name), LexicalBinding::Node(child_id));
        }
        if child_elem.name.as_str() == "Font" {
            node_fonts.insert(child_id, child_id);
            all_children_ids.push(child_id);
            last_consumer_child_id = Some(child_id);
            continue;
        }
        if child_elem.name.as_str() == "Deposit" {
            doc.nodes[ctx.comp_node_id.0]
                .inline_deposits
                .push((child_id, full_text.len()));
            all_children_ids.push(child_id);
            continue;
        }
        for inst_list in &entry.instantiated_ids {
            inst_list.borrow_mut().push(child_id);
        }
        all_children_ids.push(child_id);
        last_consumer_child_id = Some(child_id);

        if doc.nodes[child_id.0].is_inline_box {
            let ib_byte = full_text.len();
            span_inline_boxes.push(InlineBoxSpan {
                node_id: child_id,
                index: ib_byte,
                width: 0.0,
                height: 0.0,
                baseline_offset: 0.0,
                parent_span_ids: vec![ctx.comp_node_id],
            });
            for dep_id in super::text_flow::collect_subtree_deposit_ids(doc, child_id) {
                doc.nodes[ctx.comp_node_id.0]
                    .inline_deposits
                    .push((dep_id, ib_byte));
            }
            continue;
        }

        let child_text = doc.nodes[child_id.0]
            .text_content
            .clone()
            .unwrap_or_default();
        let start = full_text.len();
        full_text.push_str(&child_text);
        let end = full_text.len();

        for mut sub_ib in doc.nodes[child_id.0].inline_boxes.clone() {
            sub_ib.index += start;
            sub_ib.push_parent_span(ctx.comp_node_id);
            span_inline_boxes.push(sub_ib);
        }
        let child_deposits = doc.nodes[child_id.0].inline_deposits.clone();
        for (dep_id, off) in child_deposits {
            doc.nodes[ctx.comp_node_id.0]
                .inline_deposits
                .push((dep_id, start + off));
        }

        if !doc.nodes[child_id.0].text_spans.is_empty() {
            let sub_spans = doc.nodes[child_id.0].text_spans.clone();
            for mut sub_span in sub_spans {
                sub_span.range = (start + sub_span.range.start)..(start + sub_span.range.end);
                sub_span.push_parent_node(ctx.comp_node_id);
                span_text_spans.push(sub_span);
            }
        } else if start < end {
            let mut sub_span = TextSpan::new(start..end).with_node(child_id);
            sub_span.push_parent_node(ctx.comp_node_id);
            span_text_spans.push(sub_span);
        }
    }

    Ok((full_text, span_text_spans, span_inline_boxes, span_inline_ports))
}

/// Expands a structural `\match` (or `\let x = \match ...`) appearing as a consumer child
/// inside a block container's `\Children(...)` directive.
#[allow(clippy::too_many_arguments)]
fn expand_structural_match_in_block_container<'a>(
    smatch: &StructuralMatchNode,
    var_name: Option<&str>,
    ctx: &InstanceContext<'a>,
    comp_def: &ComponentDef,
    dir: &ChildrenDirective,
    comp_scope_ports: &[String],
    internal_scope_ports: &[String],
    comp_shadowed_ports: &HashSet<String>,
    comp_ports: &HashMap<String, Expr>,
    declared_state_names: &HashSet<String>,
    num_consumer_children: usize,
    instantiated_children_ids: &RefCell<Vec<NodeId>>,
    local_scope: &RefCell<HashMap<Symbol, LexicalBinding>>,
    entry: &ConsumerChildEntry<'a>,
    entry_env_scope: &HashMap<String, EnvEntry>,
    prev_before: Option<NodeId>,
    has_next_consumer_child: bool,
    registry: &HashMap<String, Vec<ComponentDef>>,
    doc: &mut ExpandedDocument,
    node_fonts: &mut HashMap<NodeId, NodeId>,
    all_children_ids: &mut Vec<NodeId>,
    dir_children_ids: &mut Vec<NodeId>,
) -> Result<Option<NodeId>, CompileError> {
    let header = {
        let scope_borrow = entry.effective_lexical_scope().borrow();
        let caller_inst = entry
            .caller_enclosing_instantiated_children
            .map(|r| r.borrow().clone())
            .unwrap_or_default();
        let scope_ctx = ScopeContext::from_instance(
            ctx,
            &doc.nodes,
            &scope_borrow,
            entry_env_scope,
            node_fonts,
            &caller_inst,
        )
        .with_enclosing_component(entry.caller_enclosing_component_id)
        .with_shadowed_ports(entry.effective_shadowed_ports());
        super::structural_match::rewrite_match_header(smatch, &scope_ctx)?
    };
    let analyzed = super::structural_match::analyze_match_site(
        smatch,
        header,
        ctx.enums,
        doc,
        Some(ctx.comp_node_id),
    )?;

    if let Some(single_ast_idx) = analyzed.specialized_single_arm {
        let mut arm_scope = entry.effective_lexical_scope().borrow().clone();
        let mut arm_env = entry_env_scope.clone();
        let roots = expand_block_container_match_arm(
            &smatch.arms[single_ast_idx].body,
            ctx,
            comp_def,
            dir,
            comp_scope_ports,
            internal_scope_ports,
            comp_shadowed_ports,
            comp_ports,
            declared_state_names,
            num_consumer_children,
            instantiated_children_ids,
            local_scope,
            entry,
            &mut arm_scope,
            &mut arm_env,
            prev_before,
            has_next_consumer_child,
            registry,
            doc,
            node_fonts,
            all_children_ids,
            dir_children_ids,
        )?;
        if let Some(v_name) = var_name {
            if roots.len() != 1 {
                return Err(CompileError::IncompatibleMatchPortInterface {
                    message: format!(
                        "\\let-bound structural \\match requires every arm to evaluate to 1 element, found {}",
                        roots.len()
                    ),
                    span: smatch.arms[single_ast_idx].span,
                });
            }
            doc.get_node_mut(roots[0]).unwrap().var_name = Some(v_name.to_string());
            entry
                .effective_lexical_scope()
                .borrow_mut()
                .insert(Symbol::new(v_name), LexicalBinding::Node(roots[0]));
        }
        for &r in &roots {
            for inst_list in &entry.instantiated_ids {
                inst_list.borrow_mut().push(r);
            }
            dir_children_ids.push(r);
        }
        return Ok(roots.last().copied().or(prev_before));
    }

    let mut arm_roots = Vec::with_capacity(analyzed.reachable_arms.len());
    for &(ast_idx, arm_id, arm_guard) in &analyzed.reachable_arms {
        let saved_guard = doc.active_expand_guard;
        doc.active_expand_guard = arm_guard;
        let start_node_idx = doc.nodes.len();

        let mut arm_scope = entry.effective_lexical_scope().borrow().clone();
        let mut arm_env = entry_env_scope.clone();
        let mut dummy_dir_ids = Vec::new();
        let res = expand_block_container_match_arm(
            &smatch.arms[ast_idx].body,
            ctx,
            comp_def,
            dir,
            comp_scope_ports,
            internal_scope_ports,
            comp_shadowed_ports,
            comp_ports,
            declared_state_names,
            num_consumer_children,
            instantiated_children_ids,
            local_scope,
            entry,
            &mut arm_scope,
            &mut arm_env,
            prev_before,
            has_next_consumer_child,
            registry,
            doc,
            node_fonts,
            all_children_ids,
            &mut dummy_dir_ids,
        );
        doc.active_expand_guard = saved_guard;
        let roots = res?;
        super::structural_match::stamp_arm_nodes_guard(
            doc,
            start_node_idx,
            analyzed.parent_guard,
            arm_guard,
        );
        arm_roots.push((arm_id, roots));
    }

    super::structural_match::wire_match_slot_ports(
        doc,
        analyzed.site_id,
        analyzed.slot_node_id,
        &arm_roots,
        prev_before,
        var_name.is_some(),
        smatch.span,
    )?;

    if let Some(v_name) = var_name {
        doc.get_node_mut(analyzed.slot_node_id).unwrap().var_name = Some(v_name.to_string());
        entry
            .effective_lexical_scope()
            .borrow_mut()
            .insert(Symbol::new(v_name), LexicalBinding::Node(analyzed.slot_node_id));
    }
    for inst_list in &entry.instantiated_ids {
        inst_list.borrow_mut().push(analyzed.slot_node_id);
    }
    all_children_ids.push(analyzed.slot_node_id);
    dir_children_ids.push(analyzed.slot_node_id);
    Ok(Some(analyzed.slot_node_id))
}

#[allow(clippy::too_many_arguments)]
fn expand_block_container_match_arm<'a>(
    items: &[ContentItem],
    ctx: &InstanceContext<'a>,
    comp_def: &ComponentDef,
    dir: &ChildrenDirective,
    comp_scope_ports: &[String],
    internal_scope_ports: &[String],
    comp_shadowed_ports: &HashSet<String>,
    comp_ports: &HashMap<String, Expr>,
    declared_state_names: &HashSet<String>,
    num_consumer_children: usize,
    instantiated_children_ids: &RefCell<Vec<NodeId>>,
    local_scope: &RefCell<HashMap<Symbol, LexicalBinding>>,
    entry: &ConsumerChildEntry<'a>,
    arm_scope: &mut HashMap<Symbol, LexicalBinding>,
    arm_env: &mut HashMap<String, EnvEntry>,
    mut prev_id: Option<NodeId>,
    has_next_after_match: bool,
    registry: &HashMap<String, Vec<ComponentDef>>,
    doc: &mut ExpandedDocument,
    node_fonts: &mut HashMap<NodeId, NodeId>,
    all_children_ids: &mut Vec<NodeId>,
    dir_children_ids: &mut Vec<NodeId>,
) -> Result<Vec<NodeId>, CompileError> {
    let mut roots = Vec::new();
    let scope_cell = RefCell::new(arm_scope.clone());

    let visual_indices: Vec<usize> = items
        .iter()
        .enumerate()
        .filter_map(|(idx, it)| match it {
            ContentItem::Node(_) | ContentItem::Match(_) => Some(idx),
            ContentItem::Let(l)
                if matches!(l.value, Some(LetValue::Node(_)) | Some(LetValue::Match(_))) =>
            {
                Some(idx)
            }
            _ => None,
        })
        .collect();

    for (idx, item) in items.iter().enumerate() {
        let has_next_in_arm = visual_indices.iter().any(|&vi| vi > idx) || has_next_after_match;
        match item {
            ContentItem::Node(child_elem) => {
                let cid = expand_single_wired_child_in_arm(
                    child_elem,
                    None,
                    ctx,
                    comp_def,
                    dir,
                    comp_scope_ports,
                    internal_scope_ports,
                    comp_shadowed_ports,
                    comp_ports,
                    declared_state_names,
                    num_consumer_children,
                    instantiated_children_ids,
                    local_scope,
                    entry,
                    &scope_cell,
                    arm_env,
                    prev_id,
                    has_next_in_arm,
                    registry,
                    doc,
                    node_fonts,
                )?;
                all_children_ids.push(cid);
                roots.push(cid);
                prev_id = Some(cid);
            }
            ContentItem::Let(l) => match &l.value {
                None => {
                    scope_cell
                        .borrow_mut()
                        .insert(l.name.name, LexicalBinding::Uninitialized);
                }
                Some(LetValue::Expr(raw_expr)) => {
                    let rewritten = {
                        let sb = scope_cell.borrow();
                        let scope_ctx = ScopeContext::from_instance(
                            ctx,
                            &doc.nodes,
                            &sb,
                            arm_env,
                            node_fonts,
                            &[],
                        );
                        let pre = super::typecheck::pre_coerce_ast_for_type(
                            raw_expr,
                            l.type_annotation.as_ref(),
                        );
                        rewrite_expr(&pre, &scope_ctx)?
                    };
                    let rewritten =
                        coerce_typed_binding_expr(rewritten, l.type_annotation.as_ref());
                    doc.push_local_binding(
                        rewritten.clone(),
                        l.type_annotation.as_ref().map(|t| t.name.as_str().to_string()),
                        raw_expr.span(),
                    );
                    scope_cell
                        .borrow_mut()
                        .insert(l.name.name, LexicalBinding::Expr(rewritten));
                }
                Some(LetValue::Node(child_elem)) => {
                    validate_node_type_annotation(
                        child_elem.name.as_str(),
                        child_elem.span,
                        l.type_annotation.as_ref(),
                        ctx.enums,
                        registry,
                    )?;
                    let cid = expand_single_wired_child_in_arm(
                        child_elem,
                        Some(l.name.as_str()),
                        ctx,
                        comp_def,
                        dir,
                        comp_scope_ports,
                        internal_scope_ports,
                        comp_shadowed_ports,
                        comp_ports,
                        declared_state_names,
                        num_consumer_children,
                        instantiated_children_ids,
                        local_scope,
                        entry,
                        &scope_cell,
                        arm_env,
                        prev_id,
                        has_next_in_arm,
                        registry,
                        doc,
                        node_fonts,
                    )?;
                    doc.get_node_mut(cid).unwrap().var_name = Some(l.name.as_str().to_string());
                    scope_cell
                        .borrow_mut()
                        .insert(l.name.name, LexicalBinding::Node(cid));
                    all_children_ids.push(cid);
                    roots.push(cid);
                    prev_id = Some(cid);
                }
                Some(LetValue::Match(nested)) => {
                    let mut nested_entry = entry.clone();
                    nested_entry.owned_caller_lexical_scope =
                        Some(std::rc::Rc::new(RefCell::new(scope_cell.borrow().clone())));
                    nested_entry.instantiated_ids.clear();
                    let slot = expand_structural_match_in_block_container(
                        nested,
                        Some(l.name.as_str()),
                        ctx,
                        comp_def,
                        dir,
                        comp_scope_ports,
                        internal_scope_ports,
                        comp_shadowed_ports,
                        comp_ports,
                        declared_state_names,
                        num_consumer_children,
                        instantiated_children_ids,
                        local_scope,
                        &nested_entry,
                        arm_env,
                        prev_id,
                        has_next_in_arm,
                        registry,
                        doc,
                        node_fonts,
                        all_children_ids,
                        dir_children_ids,
                    )?;
                    if let Some(sid) = slot {
                        scope_cell
                            .borrow_mut()
                            .insert(l.name.name, LexicalBinding::Node(sid));
                        roots.push(sid);
                        prev_id = Some(sid);
                    }
                }
            },
            ContentItem::Env(env_binding) => {
                if let Some(raw_expr) = &env_binding.value {
                    let rewritten = {
                        let sb = scope_cell.borrow();
                        let scope_ctx = ScopeContext::from_instance(
                            ctx,
                            &doc.nodes,
                            &sb,
                            arm_env,
                            node_fonts,
                            &[],
                        );
                        let pre = super::typecheck::pre_coerce_ast_for_type(
                            raw_expr,
                            env_binding.type_annotation.as_ref(),
                        );
                        rewrite_expr(&pre, &scope_ctx)?
                    };
                    let rewritten =
                        coerce_typed_binding_expr(rewritten, env_binding.type_annotation.as_ref());
                    arm_env.insert(
                        env_binding.name.as_str().to_string(),
                        EnvEntry::Bound(rewritten.clone()),
                    );
                    scope_cell
                        .borrow_mut()
                        .insert(env_binding.name.name, LexicalBinding::Expr(rewritten));
                }
            }
            ContentItem::Assert(assert_dir) => {
                let mut deferred = Vec::new();
                let sb = scope_cell.borrow();
                let scope_ctx = ScopeContext::from_instance(
                    ctx,
                    &doc.nodes,
                    &sb,
                    arm_env,
                    node_fonts,
                    &[],
                );
                let const_env = HashMap::new();
                super::builtins::eval_or_defer_assert_directive(
                    ctx.comp_node_id,
                    assert_dir,
                    &scope_ctx,
                    &const_env,
                    Some(&sb),
                    doc.defer_non_structural_asserts,
                    &mut deferred,
                )?;
                for la in deferred {
                    doc.push_layout_assert(la);
                }
            }
            ContentItem::Match(nested) => {
                let mut nested_entry = entry.clone();
                nested_entry.owned_caller_lexical_scope =
                    Some(std::rc::Rc::new(RefCell::new(scope_cell.borrow().clone())));
                nested_entry.instantiated_ids.clear();
                let slot = expand_structural_match_in_block_container(
                    nested,
                    None,
                    ctx,
                    comp_def,
                    dir,
                    comp_scope_ports,
                    internal_scope_ports,
                    comp_shadowed_ports,
                    comp_ports,
                    declared_state_names,
                    num_consumer_children,
                    instantiated_children_ids,
                    local_scope,
                    &nested_entry,
                    arm_env,
                    prev_id,
                    has_next_in_arm,
                    registry,
                    doc,
                    node_fonts,
                    all_children_ids,
                    dir_children_ids,
                )?;
                if let Some(sid) = slot {
                    roots.push(sid);
                    prev_id = Some(sid);
                }
            }
            ContentItem::Text(chunk) => {
                if !chunk.text.trim().is_empty() {
                    let synthetic_text = ElementNode {
                        name: Ident::new("Text", chunk.span),
                        key: None,
                        ports: Vec::new(),
                        content: Some(ContentSlot {
                            items: vec![ContentItem::Text(chunk.clone())],
                            span: chunk.span,
                        }),
                        span: chunk.span,
                        handle: None,
                    };
                    let cid = expand_single_wired_child_in_arm(
                        &synthetic_text,
                        None,
                        ctx,
                        comp_def,
                        dir,
                        comp_scope_ports,
                        internal_scope_ports,
                        comp_shadowed_ports,
                        comp_ports,
                        declared_state_names,
                        num_consumer_children,
                        instantiated_children_ids,
                        local_scope,
                        entry,
                        &scope_cell,
                        arm_env,
                        prev_id,
                        has_next_in_arm,
                        registry,
                        doc,
                        node_fonts,
                    )?;
                    all_children_ids.push(cid);
                    roots.push(cid);
                    prev_id = Some(cid);
                }
            }
            ContentItem::InlineExpr(ie) => {
                let synthetic_text = ElementNode {
                    name: Ident::new("Text", ie.span),
                    key: None,
                    ports: Vec::new(),
                    content: Some(ContentSlot {
                        items: vec![ContentItem::InlineExpr(ie.clone())],
                        span: ie.span,
                    }),
                    span: ie.span,
                    handle: None,
                };
                let cid = expand_single_wired_child_in_arm(
                    &synthetic_text,
                    None,
                    ctx,
                    comp_def,
                    dir,
                    comp_scope_ports,
                    internal_scope_ports,
                    comp_shadowed_ports,
                    comp_ports,
                    declared_state_names,
                    num_consumer_children,
                    instantiated_children_ids,
                    local_scope,
                    entry,
                    &scope_cell,
                    arm_env,
                    prev_id,
                    has_next_in_arm,
                    registry,
                    doc,
                    node_fonts,
                )?;
                all_children_ids.push(cid);
                roots.push(cid);
                prev_id = Some(cid);
            }
            ContentItem::ParagraphBreak(_)
            | ContentItem::Children(_)
            | ContentItem::Alias(_)
            | ContentItem::State(_) => {}
        }
    }

    *arm_scope = scope_cell.into_inner();
    Ok(roots)
}

#[allow(clippy::too_many_arguments)]
fn expand_single_wired_child_in_arm<'a>(
    child_elem: &ElementNode,
    var_name: Option<&str>,
    ctx: &InstanceContext<'a>,
    comp_def: &ComponentDef,
    dir: &ChildrenDirective,
    comp_scope_ports: &[String],
    internal_scope_ports: &[String],
    comp_shadowed_ports: &HashSet<String>,
    comp_ports: &HashMap<String, Expr>,
    declared_state_names: &HashSet<String>,
    num_consumer_children: usize,
    instantiated_children_ids: &RefCell<Vec<NodeId>>,
    local_scope: &RefCell<HashMap<Symbol, LexicalBinding>>,
    entry: &ConsumerChildEntry<'a>,
    arm_scope: &RefCell<HashMap<Symbol, LexicalBinding>>,
    arm_env: &HashMap<String, EnvEntry>,
    prev_id: Option<NodeId>,
    has_next: bool,
    registry: &HashMap<String, Vec<ComponentDef>>,
    doc: &mut ExpandedDocument,
    node_fonts: &mut HashMap<NodeId, NodeId>,
) -> Result<NodeId, CompileError> {
    let mut merged_ports = HashMap::new();
    let mut authored_ambient_ports = HashMap::new();
    let child_node_id = NodeId(doc.nodes.len());

    {
        let local_borrow = local_scope.borrow();
        let inst_borrow = instantiated_children_ids.borrow();
        let mut ambient_scope_ctx = ScopeContext::from_instance(
            ctx,
            &doc.nodes,
            &local_borrow,
            arm_env,
            node_fonts,
            &inst_borrow,
        )
        .with_parent(
            Some(ctx.comp_node_id),
            Some(comp_def.name.as_str()),
            internal_scope_ports,
        )
        .with_siblings(prev_id, has_next)
        .with_children(&inst_borrow, num_consumer_children)
        .with_child_node(Some(child_node_id))
        .with_shadowed_ports(Some(comp_shadowed_ports))
        .with_enclosing_component(Some(ctx.comp_node_id))
        .with_self_target(SelfTarget::Literal(child_node_id))
        .with_comp_state(Some(comp_ports), Some(declared_state_names));
        ambient_scope_ctx.current_node = child_node_id;

        for ambient in &dir.ports {
            ambient_scope_ctx.is_event_port = ambient.name.as_str().starts_with("on_");
            let rewritten = rewrite_expr(&ambient.expr, &ambient_scope_ctx)?;
            merged_ports.insert(ambient.name.as_str().to_string(), rewritten);
            authored_ambient_ports.insert(ambient.name.as_str().to_string(), ambient.expr.clone());
        }
    }

    for explicit in &child_elem.ports {
        merged_ports.insert(explicit.name.as_str().to_string(), explicit.expr.clone());
        authored_ambient_ports.remove(explicit.name.as_str());
    }

    let mut wired_elem = child_elem.clone();
    wired_elem.ports = merged_ports
        .into_iter()
        .map(|(name, expr)| PortBinding {
            name: Ident::new(name, child_elem.span),
            expr,
            span: child_elem.span,
        })
        .collect();

    let elem_ctx = ElementContext {
        parent_id: Some(ctx.comp_node_id),
        parent_name: Some(comp_def.name.as_str()),
        prev_sibling_id: prev_id,
        has_next_sibling: has_next,
        parent_ports: comp_scope_ports,
        lexical_scope: arm_scope,
        top_level_scope: ctx.top_level_scope,
        env_scope: arm_env,
        enclosing_component_id: entry.caller_enclosing_component_id,
        enclosing_num_children: entry.caller_enclosing_num_children,
        enclosing_instantiated_children: entry.caller_enclosing_instantiated_children,
        shadowed_ports: entry.effective_shadowed_ports(),
        is_let: var_name.is_some(),
        ambient_authored_ports: Some(&authored_ambient_ports),
        enums: ctx.enums,
        active_scope_id: ctx.active_scope_id,
        consumer_children: entry.caller_consumer_children,
        in_paged_flow: ctx.in_paged_flow,
        in_page_template: ctx.in_page_template,
        in_unbreakable_flow_container: ctx.in_unbreakable_flow_container,
        enclosing_comp_ports: None,
    };
    expand_element(&wired_elem, &elem_ctx, registry, doc, node_fonts)
}
