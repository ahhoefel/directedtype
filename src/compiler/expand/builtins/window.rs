use crate::ast::{ElementNode, EnumDef, Expr, Ident, Item, MemberAccessExpr, Symbol};
use crate::compiler::error::CompileError;
use crate::compiler::expand::builtins::{
    static_type_from_canonical_name, BuiltinChildren, BuiltinDefault, SpecialBuiltinSpec,
    DEFAULT_WINDOW_DPI, DEFAULT_WINDOW_HSCROLL, DEFAULT_WINDOW_MIN_HEIGHT,
    DEFAULT_WINDOW_MIN_WIDTH, DEFAULT_WINDOW_VSCROLL,
};
use crate::compiler::expand::context::{EnvEntry, LexicalBinding};
use crate::compiler::expand::rewrite::default_expr_for_state_with_enums;
use crate::compiler::expand::schema::collect_all_document_lets;
use crate::compiler::expanded::{ExpandedDocument, NodeId};
use std::collections::{HashMap, HashSet};

/// Authoritative port & ambient-property schema for `\Window(...)` and global `window.*`.
pub const WINDOW_SPEC: SpecialBuiltinSpec = SpecialBuiltinSpec {
    name: "Window",
    accepted_ports: &[
        ("title", "String"),
        ("vscroll", "Boolean"),
        ("hscroll", "Boolean"),
        ("dpi", "Float"),
        ("min_width", "Distance"),
        ("min_height", "Distance"),
        ("private", "Boolean"),
    ],
    required_ports: &[],
    default_ports: &[
        ("title", BuiltinDefault::String("")),
        ("vscroll", BuiltinDefault::Bool(DEFAULT_WINDOW_VSCROLL)),
        ("hscroll", BuiltinDefault::Bool(DEFAULT_WINDOW_HSCROLL)),
        ("dpi", BuiltinDefault::Float(DEFAULT_WINDOW_DPI)),
        ("min_width", BuiltinDefault::Px(DEFAULT_WINDOW_MIN_WIDTH)),
        ("min_height", BuiltinDefault::Px(DEFAULT_WINDOW_MIN_HEIGHT)),
        ("private", BuiltinDefault::Bool(false)),
    ],
    output_ports: &[
        ("x", "Distance"),
        ("y", "Distance"),
        ("width", "Distance"),
        ("height", "Distance"),
        ("left", "Distance"),
        ("top", "Distance"),
        ("right", "Distance"),
        ("bottom", "Distance"),
        ("z", "Integer"),
        ("clip", "Clip"),
        ("scroll_x", "Distance"),
        ("scroll_y", "Distance"),
        ("is_print", "Boolean"),
    ],
    children: BuiltinChildren::None,
};

/// Initializes default window port types, scope ports, and `env clip` binding, then processes
/// any top-level `\Window(...)` declaration and top-level `\state` / `\let` / `\env` pre-registrations.
pub(in crate::compiler::expand) fn init_window_and_top_level_declarations(
    doc: &crate::ast::Document,
    enums: &HashMap<String, EnumDef>,
    expanded_doc: &mut ExpandedDocument,
    global_scope: &mut HashMap<Symbol, LexicalBinding>,
    global_env_scope: &mut HashMap<String, EnvEntry>,
) -> Result<Vec<String>, CompileError> {
    // Default universal clip: window.clip
    global_env_scope.insert(
        "clip".to_string(),
        EnvEntry::Bound(Expr::MemberAccess(MemberAccessExpr {
            target: std::sync::Arc::new(Expr::Ident(Ident::from_node(
                NodeId::WINDOW,
                doc.span,
            ))),
            member: Ident::from_symbol(Symbol::CLIP, doc.span),
            span: doc.span,
        })),
    );

    for &(port_name, ty_name) in WINDOW_SPEC
        .output_ports
        .iter()
        .chain(WINDOW_SPEC.accepted_ports.iter())
    {
        expanded_doc
            .window_port_types
            .insert(port_name.to_string(), ty_name.to_string());
    }

    let mut window_scope_ports = vec![
        "x".to_string(),
        "y".to_string(),
        "width".to_string(),
        "height".to_string(),
        "z".to_string(),
        "clip".to_string(),
        "left".to_string(),
        "top".to_string(),
        "right".to_string(),
        "bottom".to_string(),
        "dpi".to_string(),
        "min_width".to_string(),
        "min_height".to_string(),
        "scroll_x".to_string(),
        "scroll_y".to_string(),
        "is_print".to_string(),
    ];

    // Pre-register top-level Window declaration
    let mut window_decl: Option<&ElementNode> = None;
    for item in &doc.items {
        if let Item::Node(elem) = item {
            if elem.name.as_str() == "Window" {
                if let Some(first) = window_decl {
                    return Err(CompileError::DuplicateWindowDeclaration {
                        span: first.span,
                        second_span: elem.span,
                    });
                }
                if let Some(content) = &elem.content {
                    return Err(CompileError::WindowContentNotAllowed {
                        span: content.span,
                    });
                }
                if let Some(key) = &elem.key {
                    return Err(CompileError::Custom {
                        message: "\\Window declaration does not accept a key".to_string(),
                        span: key.span,
                    });
                }
                window_decl = Some(elem);
            }
        }
    }

    if let Some(window_elem) = window_decl {
        expanded_doc.has_window_decl = true;
        let mut seen_window_ports = HashSet::new();
        for port in &window_elem.ports {
            let name = port.name.as_str().to_string();
            if !WINDOW_SPEC.accepts_port(&name) {
                return Err(CompileError::DisallowedWindowPort {
                    port: name,
                    span: port.name.span,
                });
            }
            if !seen_window_ports.insert(name.clone()) {
                return Err(CompileError::DuplicatePort {
                    node: "Window".to_string(),
                    port: name,
                    span: port.name.span,
                });
            }
            if !window_scope_ports.contains(&name) {
                window_scope_ports.push(name.clone());
            }
            expanded_doc.window_ports.insert(name, port.expr.clone());
        }
    }

    // Pre-register top-level state items
    let mut declared_top_states = HashMap::new();
    for item in &doc.items {
        if let Item::State(s) = item {
            let name = s.name.as_str().to_string();
            if name == "parent" || name == "window" || name == "self" {
                return Err(CompileError::ReservedPort {
                    node: "Document".to_string(),
                    port: name,
                    span: s.name.span,
                });
            }
            if declared_top_states.contains_key(&name)
                || expanded_doc.window_ports.contains_key(&name)
            {
                return Err(CompileError::DuplicatePort {
                    node: "Document".to_string(),
                    port: name,
                    span: s.name.span,
                });
            }
            declared_top_states.insert(name.clone(), s.clone());
            if !window_scope_ports.contains(&name) {
                window_scope_ports.push(name.clone());
            }
            let default_expr = default_expr_for_state_with_enums(s, enums);
            let window_ref = Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(Expr::Ident(Ident::from_node(
                    NodeId::WINDOW,
                    s.span,
                ))),
                member: s.name,
                span: s.span,
            });
            global_scope.insert(s.name.name, LexicalBinding::State(window_ref));
            let type_name = s
                .type_annotation
                .as_ref()
                .map(|t| t.name.as_str().to_string());
            if let Some(ref tn) = type_name {
                expanded_doc.window_port_types.insert(name.clone(), tn.clone());
            }
            expanded_doc.window_state_vars.insert(name.clone(), type_name);
            expanded_doc.window_ports.insert(name, default_expr);
        }
    }

    let all_doc_lets = collect_all_document_lets(doc);
    let mut all_doc_let_names: HashSet<String> = HashSet::new();
    for l in &all_doc_lets {
        let let_name = l.name.as_str().to_string();
        if let_name == "parent" || let_name == "window" || let_name == "self" {
            return Err(CompileError::ReservedPort {
                node: "Document".to_string(),
                port: let_name,
                span: l.name.span,
            });
        }
        if declared_top_states.contains_key(&let_name)
            || expanded_doc.window_ports.contains_key(&let_name)
            || all_doc_let_names.contains(&let_name)
        {
            return Err(CompileError::DuplicatePort {
                node: "Document".to_string(),
                port: let_name,
                span: l.name.span,
            });
        }
        all_doc_let_names.insert(let_name);
    }

    // Collect identifier names referenced inside top-level timer expressions so that
    // document-level condition bindings (e.g. `\let past_header = window.scroll_y > 380px;`)
    // become real DAG variables that short-circuit dirty propagation when unchanged.
    let mut timer_dep_names: HashSet<Symbol> = HashSet::new();
    for l in &all_doc_lets {
        if let Some(crate::ast::LetValue::Expr(raw_expr)) = &l.value {
            let is_timer_type = l
                .type_annotation
                .as_ref()
                .is_some_and(|t| matches!(t.name.as_str(), "Timer" | "IndefiniteTimer"));
            if is_timer_type || super::super::expr_contains_timer(raw_expr) {
                collect_expr_ident_names(raw_expr, &mut timer_dep_names);
            }
        }
    }

    // Pre-register uninitialized let and env items, and promote document-level timer lets
    // (and any document-level lets they depend on) to DAG window ports.
    for l in &all_doc_lets {
        if l.value.is_none() {
            global_scope.insert(l.name.name, LexicalBinding::Uninitialized);
            global_env_scope.insert(l.name.as_str().to_string(), EnvEntry::Tombstone);
        } else if let Some(crate::ast::LetValue::Expr(raw_expr)) = &l.value {
            let is_timer_type = l
                .type_annotation
                .as_ref()
                .is_some_and(|t| matches!(t.name.as_str(), "Timer" | "IndefiniteTimer"));
            if is_timer_type || super::super::expr_contains_timer(raw_expr) {
                let let_name = l.name.as_str().to_string();
                if !window_scope_ports.contains(&let_name) {
                    window_scope_ports.push(let_name.clone());
                }
                if let Some(ref ty) = l.type_annotation {
                    expanded_doc
                        .window_port_types
                        .insert(let_name.clone(), ty.name.as_str().to_string());
                }
                expanded_doc
                    .window_ports
                    .insert(let_name.clone(), raw_expr.clone());
                global_scope.insert(
                    l.name.name,
                    LexicalBinding::Expr(Expr::MemberAccess(crate::ast::MemberAccessExpr {
                        target: std::sync::Arc::new(Expr::Ident(Ident::from_node(
                            NodeId::WINDOW,
                            l.name.span,
                        ))),
                        member: l.name,
                        span: l.name.span,
                    })),
                );
            } else if timer_dep_names.contains(&l.name.name)
                && !matches!(raw_expr, Expr::ExprDef(_))
            {
                let hidden_port = format!("__doc_let_{}", l.name.as_str());
                if let Some(ref ty) = l.type_annotation {
                    expanded_doc
                        .window_port_types
                        .insert(hidden_port.clone(), ty.name.as_str().to_string());
                }
                expanded_doc
                    .window_ports
                    .insert(hidden_port.clone(), raw_expr.clone());
                global_scope.insert(
                    l.name.name,
                    LexicalBinding::Expr(Expr::MemberAccess(crate::ast::MemberAccessExpr {
                        target: std::sync::Arc::new(Expr::Ident(Ident::from_node(
                            NodeId::WINDOW,
                            l.name.span,
                        ))),
                        member: Ident::new(hidden_port, l.name.span),
                        span: l.name.span,
                    })),
                );
            }
        }
    }
    for item in &doc.items {
        if let Item::Env(e) = item {
            if e.value.is_none() {
                global_scope.insert(e.name.name, LexicalBinding::Uninitialized);
                global_env_scope.insert(e.name.as_str().to_string(), EnvEntry::Tombstone);
            }
        }
    }

    super::super::rewrite::set_window_port_types(&expanded_doc.window_port_types);

    Ok(window_scope_ports)
}

/// Returns the static type of a built-in port on the `\Window` root node, backed strictly by `WINDOW_SPEC`.
pub(in crate::compiler::expand) fn window_port_type(
    port_name: &str,
) -> Option<crate::compiler::expand::StaticType> {
    WINDOW_SPEC
        .port_type(port_name)
        .map(static_type_from_canonical_name)
}

fn collect_expr_ident_names(expr: &Expr, out: &mut HashSet<Symbol>) {
    match expr {
        Expr::Ident(id) => {
            out.insert(id.name);
        }
        Expr::MemberAccess(m) => {
            collect_expr_ident_names(&m.target, out);
        }
        Expr::Unary(u) => collect_expr_ident_names(&u.operand, out),
        Expr::Binary(b) => {
            collect_expr_ident_names(&b.left, out);
            collect_expr_ident_names(&b.right, out);
        }
        Expr::Ternary(t) => {
            collect_expr_ident_names(&t.condition, out);
            collect_expr_ident_names(&t.then_expr, out);
            collect_expr_ident_names(&t.else_expr, out);
        }
        Expr::Call(c) => {
            for arg in &c.args {
                collect_expr_ident_names(arg, out);
            }
        }
        Expr::MethodCall(mc) => {
            collect_expr_ident_names(&mc.target, out);
            for arg in &mc.args {
                collect_expr_ident_names(arg, out);
            }
        }
        Expr::Paren(inner, _) => collect_expr_ident_names(inner, out),
        Expr::Node(n) => {
            for p in &n.ports {
                collect_expr_ident_names(&p.expr, out);
            }
        }
        Expr::Match(m) => {
            if let Some(s) = &m.scrutinee {
                collect_expr_ident_names(s, out);
            }
            for arm in &m.arms {
                if let crate::ast::MatchPattern::Condition(c) = &arm.pattern {
                    collect_expr_ident_names(c, out);
                }
                collect_expr_ident_names(&arm.body, out);
            }
        }
        _ => {}
    }
}
