use crate::ast::{EnumDef, Ident};
use crate::compiler::expand::builtins::{BuiltinChildren, BuiltinDefault, SpecialBuiltinSpec};
use crate::span::Span;
use std::collections::HashMap;

/// Authoritative curve-overload schemas for `\Transition(target, duration, easing, interrupt)`.
pub const TRANSITION_CURVE_DISTANCE_SPEC: SpecialBuiltinSpec = SpecialBuiltinSpec {
    name: "Transition",
    accepted_ports: &[
        ("target", "Distance"),
        ("duration", "Duration"),
        ("easing", "Expr"),
        ("interrupt", "InterruptMode"),
    ],
    required_ports: &["target", "duration", "easing"],
    default_ports: &[(
        "interrupt",
        BuiltinDefault::Enum("InterruptMode", "Proportional"),
    )],
    output_ports: &[],
    children: BuiltinChildren::None,
};

pub const TRANSITION_CURVE_FLOAT_SPEC: SpecialBuiltinSpec = SpecialBuiltinSpec {
    name: "Transition",
    accepted_ports: &[
        ("target", "Float"),
        ("duration", "Duration"),
        ("easing", "Expr"),
        ("interrupt", "InterruptMode"),
    ],
    required_ports: &["target", "duration", "easing"],
    default_ports: &[(
        "interrupt",
        BuiltinDefault::Enum("InterruptMode", "Proportional"),
    )],
    output_ports: &[],
    children: BuiltinChildren::None,
};

pub const TRANSITION_CURVE_COLOR_SPEC: SpecialBuiltinSpec = SpecialBuiltinSpec {
    name: "Transition",
    accepted_ports: &[
        ("target", "Color"),
        ("duration", "Duration"),
        ("easing", "Expr"),
        ("interrupt", "InterruptMode"),
    ],
    required_ports: &["target", "duration", "easing"],
    default_ports: &[(
        "interrupt",
        BuiltinDefault::Enum("InterruptMode", "Proportional"),
    )],
    output_ports: &[],
    children: BuiltinChildren::None,
};

/// Authoritative spring-overload schemas for `\Transition(target, duration, bounce)`.
pub const TRANSITION_SPRING_DISTANCE_SPEC: SpecialBuiltinSpec = SpecialBuiltinSpec {
    name: "Transition",
    accepted_ports: &[
        ("target", "Distance"),
        ("duration", "Duration"),
        ("bounce", "Float"),
    ],
    required_ports: &["target", "duration", "bounce"],
    default_ports: &[],
    output_ports: &[],
    children: BuiltinChildren::None,
};

pub const TRANSITION_SPRING_FLOAT_SPEC: SpecialBuiltinSpec = SpecialBuiltinSpec {
    name: "Transition",
    accepted_ports: &[
        ("target", "Float"),
        ("duration", "Duration"),
        ("bounce", "Float"),
    ],
    required_ports: &["target", "duration", "bounce"],
    default_ports: &[],
    output_ports: &[],
    children: BuiltinChildren::None,
};

pub const TRANSITION_SPRING_COLOR_SPEC: SpecialBuiltinSpec = SpecialBuiltinSpec {
    name: "Transition",
    accepted_ports: &[
        ("target", "Color"),
        ("duration", "Duration"),
        ("bounce", "Float"),
    ],
    required_ports: &["target", "duration", "bounce"],
    default_ports: &[],
    output_ports: &[],
    children: BuiltinChildren::None,
};

/// Registers the built-in `InterruptMode` enum used by `\Transition`.
pub fn register_transition_types(enums: &mut HashMap<String, EnumDef>, span: Span) {
    enums
        .entry("InterruptMode".to_string())
        .or_insert_with(|| EnumDef {
            visibility: crate::ast::Visibility::Export,
            name: Ident::new("InterruptMode", span),
            variants: vec![
                Ident::new("Proportional", span),
                Ident::new("Fixed", span),
            ],
            span,
        });
}
