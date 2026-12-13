use crate::ast::{
    ComponentDef, ComponentKind, DistanceUnit, EnumDef, Expr, Ident, Literal, MemberAccessExpr,
    ParamDef, TypeRef,
};
use crate::compiler::error::CompileError;
use crate::compiler::expand::builtins::{
    default_builtin_port_type, BuiltinChildren, BuiltinDefault, BuiltinPrimitive,
    PrimitiveExpandState, DEFAULT_BORDER_COLOR, DEFAULT_OPACITY,
};
use crate::compiler::expand::typecheck::StaticType;
use crate::span::Span;
use std::collections::HashMap;

pub struct RectPrimitive;

impl BuiltinPrimitive for RectPrimitive {
    fn name(&self) -> &'static str {
        "Rect"
    }

    fn accepted_ports(&self) -> &'static [&'static str] {
        &[
            "x",
            "y",
            "width",
            "height",
            "z",
            "color",
            "border_color",
            "border_width",
            "radius",
            "radius_left",
            "radius_right",
            "radius_top",
            "radius_bottom",
            "radius_top_left",
            "radius_top_right",
            "radius_bottom_right",
            "radius_bottom_left",
            "shadow",
            "scroll_x",
            "scroll_y",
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

    fn required_port_sets(&self) -> &'static [&'static [&'static str]] {
        &[&["x", "y", "width", "height", "color"]]
    }

    fn default_port_sets(&self) -> &'static [&'static [(&'static str, BuiltinDefault)]] {
        &[&[
            ("z", BuiltinDefault::Integer(0)),
            ("border_color", BuiltinDefault::Color(DEFAULT_BORDER_COLOR)),
            ("border_width", BuiltinDefault::Px(0.0)),
            ("radius", BuiltinDefault::Px(0.0)),
            ("radius_left", BuiltinDefault::Unset),
            ("radius_right", BuiltinDefault::Unset),
            ("radius_top", BuiltinDefault::Unset),
            ("radius_bottom", BuiltinDefault::Unset),
            ("radius_top_left", BuiltinDefault::Unset),
            ("radius_top_right", BuiltinDefault::Unset),
            ("radius_bottom_right", BuiltinDefault::Unset),
            ("radius_bottom_left", BuiltinDefault::Unset),
            ("shadow", BuiltinDefault::Expr("\\Shadow()")),
            ("scroll_x", BuiltinDefault::Px(0.0)),
            ("scroll_y", BuiltinDefault::Px(0.0)),
            ("pagination", BuiltinDefault::Expr("\\Pagination()")),
            ("cursor", BuiltinDefault::String("Default")),
            ("opacity", BuiltinDefault::Float(DEFAULT_OPACITY)),
            ("name", BuiltinDefault::String("")),
            ("path", BuiltinDefault::String("")),
            ("id", BuiltinDefault::String("")),
        ]]
    }

    fn children_cardinality(&self) -> BuiltinChildren {
        BuiltinChildren::Multiple
    }

    fn register_types(
        &self,
        _enums: &mut HashMap<String, EnumDef>,
        registry: &mut HashMap<String, Vec<ComponentDef>>,
        span: Span,
    ) {
        registry.entry("Shadow".to_string()).or_insert_with(|| {
            vec![ComponentDef {
                visibility: crate::ast::Visibility::Export,
                kind: ComponentKind::Component,
                name: Ident::new("Shadow", span),
                params: vec![
                    ParamDef {
                        name: Ident::new("offset_x", span),
                        type_annotation: Some(TypeRef {
                            name: Ident::new("Distance", span),
                            span,
                        }),
                        default_edge: Some(Expr::Literal(Literal::Distance(
                            0.0,
                            DistanceUnit::Px,
                            span,
                        ))),
                        is_env: false,
                        span,
                    },
                    ParamDef {
                        name: Ident::new("offset_y", span),
                        type_annotation: Some(TypeRef {
                            name: Ident::new("Distance", span),
                            span,
                        }),
                        default_edge: Some(Expr::Literal(Literal::Distance(
                            0.0,
                            DistanceUnit::Px,
                            span,
                        ))),
                        is_env: false,
                        span,
                    },
                    ParamDef {
                        name: Ident::new("blur", span),
                        type_annotation: Some(TypeRef {
                            name: Ident::new("Distance", span),
                            span,
                        }),
                        default_edge: Some(Expr::Literal(Literal::Distance(
                            0.0,
                            DistanceUnit::Px,
                            span,
                        ))),
                        is_env: false,
                        span,
                    },
                    ParamDef {
                        name: Ident::new("spread", span),
                        type_annotation: Some(TypeRef {
                            name: Ident::new("Distance", span),
                            span,
                        }),
                        default_edge: Some(Expr::Literal(Literal::Distance(
                            0.0,
                            DistanceUnit::Px,
                            span,
                        ))),
                        is_env: false,
                        span,
                    },
                    ParamDef {
                        name: Ident::new("color", span),
                        type_annotation: Some(TypeRef {
                            name: Ident::new("Color", span),
                            span,
                        }),
                        default_edge: Some(Expr::Literal(Literal::Color(
                            "#00000000".to_string(),
                            span,
                        ))),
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

    fn port_type(&self, port_name: &str) -> Option<StaticType> {
        match port_name {
            "radius"
            | "radius_left"
            | "radius_right"
            | "radius_top"
            | "radius_bottom"
            | "radius_top_left"
            | "radius_top_right"
            | "radius_bottom_right"
            | "radius_bottom_left"
            | "border_width"
            | "shadow_offset_x"
            | "shadow_offset_y"
            | "shadow_blur"
            | "shadow_spread"
            | "scroll_x"
            | "scroll_y" => Some(StaticType::Distance),
            "border_color" | "shadow_color" => Some(StaticType::Color),
            "shadow" => Some(StaticType::Node("Shadow".to_string())),
            _ => default_builtin_port_type(port_name),
        }
    }

    fn finalize_ports(&self, state: &mut PrimitiveExpandState<'_, '_>) -> Result<(), CompileError> {
        let elem = state.elem;

        if let Some(sh_target) = state.ports.get("shadow").cloned() {
            for field in ["offset_x", "offset_y", "blur", "spread", "color"] {
                let prop_name = format!("shadow_{field}");
                if !state.ports.contains_key(&prop_name) {
                    let member_expr = Expr::MemberAccess(MemberAccessExpr {
                        target: std::sync::Arc::new(sh_target.clone()),
                        member: Ident::new(field, elem.span),
                        span: elem.span,
                    });
                    state.ports.insert(prop_name.clone(), member_expr.clone());
                    state.authored_ports.insert(prop_name, member_expr);
                }
            }
        }

        crate::compiler::expand::builtins::push_implicit_nonneg_asserts(state, true, true);
        Ok(())
    }

    fn overload_params(&self, _state: &PrimitiveExpandState<'_, '_>) -> Vec<String> {
        vec![
            "x".to_string(),
            "y".to_string(),
            "width".to_string(),
            "height".to_string(),
            "color".to_string(),
        ]
    }
}

