use crate::ast::{
    BinaryExpr, BinaryOp, ComponentDef, DistanceUnit, EnumDef, Expr, Ident, Literal,
    MemberAccessExpr,
};
use crate::compiler::error::CompileError;
use crate::compiler::expand::builtins::{
    default_builtin_port_type, BuiltinChildren, BuiltinDefault, BuiltinPrimitive,
    PrimitiveExpandState,
};
use crate::compiler::expand::typecheck::StaticType;
use crate::span::Span;
use std::collections::HashMap;

pub struct ParagraphStylePrimitive;

/// All child ports synthesized and forwarded by `\ParagraphStyle`.
pub const PARAGRAPH_STYLE_PORTS: &[&str] = &[
    "align",
    "indent",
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
    "min_width",
    "hyphens",
    "overflow_wrap",
];

const PARAGRAPH_STYLE_BASE_DEFAULTS: &[(&str, BuiltinDefault)] = &[
    ("align", BuiltinDefault::Enum("Align", "Left")),
    ("indent", BuiltinDefault::Px(0.0)),
    ("line_break", BuiltinDefault::Enum("LineBreak", "Greedy")),
    ("word_spacing", BuiltinDefault::Px(0.0)),
    ("space_stretch", BuiltinDefault::Float(0.5)),
    ("space_shrink", BuiltinDefault::Float(1.0 / 3.0)),
    ("tolerance", BuiltinDefault::Float(2.0)),
    ("hyphen_penalty", BuiltinDefault::Float(50.0)),
    ("line_penalty", BuiltinDefault::Float(10.0)),
    ("flagged_demerits", BuiltinDefault::Float(3000.0)),
    ("fitness_demerits", BuiltinDefault::Float(3000.0)),
    ("sentence_space", BuiltinDefault::Float(0.0)),
    ("looseness", BuiltinDefault::Integer(0)),
    ("min_width", BuiltinDefault::Px(0.0)),
    ("hyphens", BuiltinDefault::Enum("Hyphens", "Auto")),
    ("overflow_wrap", BuiltinDefault::Enum("OverflowWrap", "BreakWord")),
];

const PARAGRAPH_STYLE_DERIVED_DEFAULTS: &[(&str, BuiltinDefault)] = &[
    ("align", BuiltinDefault::Expr("paragraph_style.align")),
    ("indent", BuiltinDefault::Expr("paragraph_style.indent")),
    ("line_break", BuiltinDefault::Expr("paragraph_style.line_break")),
    ("word_spacing", BuiltinDefault::Expr("paragraph_style.word_spacing")),
    ("space_stretch", BuiltinDefault::Expr("paragraph_style.space_stretch")),
    ("space_shrink", BuiltinDefault::Expr("paragraph_style.space_shrink")),
    ("tolerance", BuiltinDefault::Expr("paragraph_style.tolerance")),
    ("hyphen_penalty", BuiltinDefault::Expr("paragraph_style.hyphen_penalty")),
    ("line_penalty", BuiltinDefault::Expr("paragraph_style.line_penalty")),
    ("flagged_demerits", BuiltinDefault::Expr("paragraph_style.flagged_demerits")),
    ("fitness_demerits", BuiltinDefault::Expr("paragraph_style.fitness_demerits")),
    ("sentence_space", BuiltinDefault::Expr("paragraph_style.sentence_space")),
    ("looseness", BuiltinDefault::Expr("paragraph_style.looseness")),
    ("min_width", BuiltinDefault::Expr("paragraph_style.min_width")),
    ("hyphens", BuiltinDefault::Expr("paragraph_style.hyphens")),
    ("overflow_wrap", BuiltinDefault::Expr("paragraph_style.overflow_wrap")),
];

pub fn default_paragraph_style_port_expr(port_name: &str, span: Span) -> Expr {
    PARAGRAPH_STYLE_BASE_DEFAULTS
        .iter()
        .find(|(name, _)| *name == port_name)
        .and_then(|(_, def)| def.to_literal_expr(span))
        .unwrap_or_else(|| Expr::Literal(Literal::Float(0.0, span)))
}

impl BuiltinPrimitive for ParagraphStylePrimitive {
    fn name(&self) -> &'static str {
        "ParagraphStyle"
    }

    fn is_non_spatial(&self) -> bool {
        true
    }

    fn register_types(
        &self,
        enums: &mut HashMap<String, EnumDef>,
        _registry: &mut HashMap<String, Vec<ComponentDef>>,
        span: Span,
    ) {
        enums
            .entry("LineBreak".to_string())
            .or_insert_with(|| EnumDef {
                visibility: crate::ast::Visibility::Export,
                name: Ident::new("LineBreak", span),
                variants: vec![Ident::new("Greedy", span), Ident::new("Optimal", span)],
                span,
            });
        enums
            .entry("Hyphens".to_string())
            .or_insert_with(|| EnumDef {
                visibility: crate::ast::Visibility::Export,
                name: Ident::new("Hyphens", span),
                variants: vec![
                    Ident::new("None", span),
                    Ident::new("Manual", span),
                    Ident::new("Auto", span),
                ],
                span,
            });
        enums
            .entry("OverflowWrap".to_string())
            .or_insert_with(|| EnumDef {
                visibility: crate::ast::Visibility::Export,
                name: Ident::new("OverflowWrap", span),
                variants: vec![
                    Ident::new("AllowOverflow", span),
                    Ident::new("BreakWord", span),
                ],
                span,
            });
    }

    fn accepted_ports(&self) -> &'static [&'static str] {
        &[
            "paragraph_style",
            "align",
            "indent",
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
            "min_width",
            "hyphens",
            "overflow_wrap",
        ]
    }

    fn required_port_sets(&self) -> &'static [&'static [&'static str]] {
        &[&[], &["paragraph_style"]]
    }

    fn default_port_sets(&self) -> &'static [&'static [(&'static str, BuiltinDefault)]] {
        &[PARAGRAPH_STYLE_BASE_DEFAULTS, PARAGRAPH_STYLE_DERIVED_DEFAULTS]
    }

    fn children_cardinality(&self) -> BuiltinChildren {
        BuiltinChildren::None
    }

    fn port_type(&self, port_name: &str) -> Option<StaticType> {
        match port_name {
            "paragraph_style" => Some(StaticType::Node("ParagraphStyle".to_string())),
            "align" => Some(StaticType::Enum("Align".to_string())),
            "indent" | "word_spacing" | "min_width" => Some(StaticType::Distance),
            "line_break" => Some(StaticType::Enum("LineBreak".to_string())),
            "hyphens" => Some(StaticType::Enum("Hyphens".to_string())),
            "overflow_wrap" => Some(StaticType::Enum("OverflowWrap".to_string())),
            "space_stretch"
            | "space_shrink"
            | "tolerance"
            | "hyphen_penalty"
            | "line_penalty"
            | "flagged_demerits"
            | "fitness_demerits"
            | "sentence_space" => Some(StaticType::Float),
            "looseness" => Some(StaticType::Integer),
            _ => default_builtin_port_type(port_name),
        }
    }

    fn scope_ports(&self) -> Vec<String> {
        PARAGRAPH_STYLE_PORTS.iter().map(|s| s.to_string()).collect()
    }

    fn finalize_ports(&self, state: &mut PrimitiveExpandState<'_, '_>) -> Result<(), CompileError> {
        let elem = state.elem;
        let span = elem.span;

        if let Some(base_expr) = state.ports.get("paragraph_style").cloned() {
            if let Expr::Literal(lit) = &base_expr {
                return Err(CompileError::TypeMismatch {
                    expected: "ParagraphStyle".to_string(),
                    actual: lit.type_name().to_string(),
                    span: lit.span(),
                });
            }
            if let Expr::Ident(id) = &base_expr {
                if let Some(nid) = id.node_id() {
                    if let Some(node) = state.doc.get_node(nid) {
                        if node.name != "ParagraphStyle" {
                            return Err(CompileError::TypeMismatch {
                                expected: "ParagraphStyle".to_string(),
                                actual: node.name.clone(),
                                span,
                            });
                        }
                    }
                }
            }

            for &pname in PARAGRAPH_STYLE_PORTS {
                if !state.ports.contains_key(pname) {
                    state.ports.insert(
                        pname.to_string(),
                        Expr::MemberAccess(MemberAccessExpr {
                            target: std::sync::Arc::new(base_expr.clone()),
                            member: Ident::new(pname, span),
                            span,
                        }),
                    );
                }
            }
        } else {
            for &pname in PARAGRAPH_STYLE_PORTS {
                state
                    .ports
                    .entry(pname.to_string())
                    .or_insert_with(|| default_paragraph_style_port_expr(pname, span));
            }
        }

        if state.elem.ports.iter().any(|p| p.name.as_str() == "min_width") {
            let self_ident = Expr::Ident(Ident::from_node(state.node_id, span));
            let nonneg_min_w = Expr::Binary(BinaryExpr {
                op: BinaryOp::Ge,
                left: std::sync::Arc::new(Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(self_ident),
                    member: Ident::new("min_width", span),
                    span,
                })),
                right: std::sync::Arc::new(Expr::Literal(Literal::Distance(
                    0.0,
                    DistanceUnit::Px,
                    span,
                ))),
                span,
            });
            state
                .doc
                .push_layout_assert(crate::compiler::expanded::LayoutAssert {
                    owner: state.node_id,
                    condition: nonneg_min_w,
                    message: Some("ParagraphStyle min_width must be non-negative".to_string()),
                    span,
                    is_implicit: false,
                    guard: state.doc.active_expand_guard,
                });
        }

        Ok(())
    }

    fn overload_params(&self, state: &PrimitiveExpandState<'_, '_>) -> Vec<String> {
        if state.ports.contains_key("paragraph_style") {
            vec!["paragraph_style".to_string()]
        } else {
            Vec::new()
        }
    }
}
