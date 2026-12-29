pub mod anchor;
pub mod box_prim;
pub mod clip;
pub mod font;
pub mod image;
pub mod line;
pub mod pagination;
pub mod paragraph_style;
pub mod rect;
pub mod text;
pub mod timer;
pub mod transition;
pub mod window;

use crate::ast::{
    AssertDirective, BinaryExpr, BinaryOp, ChildrenDirective, ComponentDef, ContentItem,
    DistanceUnit, ElementNode, EnumDef, Expr, Ident, LetBinding, LetValue, Literal,
    MemberAccessExpr, PortBinding, Symbol,
};
use crate::compiler::error::CompileError;
use crate::compiler::expand::children::apply_forwarded_directives;
use crate::compiler::expand::context::{
    ElementContext, EnvEntry, LexicalBinding, ScopeContext, SelfTarget,
};
use crate::compiler::expand::expand_element;
use crate::compiler::expand::rewrite::{extract_event_binding, rewrite_expr};
use crate::compiler::expand::text_flow::{
    coalesce_block_content_items, is_non_flow_decl_name, is_non_layout_pagination_directive,
    CoalescedBlockItem,
};
use crate::compiler::expand::typecheck::{
    validate_and_coerce_primitive_port_literal, validate_node_type_annotation, StaticType,
};
use crate::compiler::expanded::{ExpandedDocument, NodeId};
use crate::compiler::scope::ScopeId;
use crate::compiler::text::{InlineBoxSpan, TextSpan};
use crate::component::EventHandlerBinding;
use crate::span::Span;
use std::collections::HashMap;

use self::anchor::wire_wrapper_child_origin;
use self::clip::default_inherited_clip_expr;
use self::font::{pre_resolve_primitive_font, PreResolvedFont};

/// Shared mutable state passed to `BuiltinPrimitive::finalize_ports`.
pub(in crate::compiler::expand) struct PrimitiveExpandState<'a, 'ctx> {
    pub node_id: NodeId,
    pub elem: &'a ElementNode,
    pub ctx: &'a ElementContext<'ctx>,
    pub registry: &'a HashMap<String, Vec<ComponentDef>>,
    pub doc: &'a mut ExpandedDocument,
    pub node_fonts: &'a mut HashMap<NodeId, NodeId>,
    pub active_scope_for_children: ScopeId,
    pub font_node_id: Option<NodeId>,
    pub is_inline_span: bool,
    pub child_ids: Vec<NodeId>,
    pub ports: HashMap<String, Expr>,
    pub authored_ports: HashMap<String, Expr>,
    pub event_handlers: HashMap<String, EventHandlerBinding>,
}

/// How many children a built-in primitive or special built-in accepts inside `{ ... }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinChildren {
    /// Leaf built-in: `{ ... }` content slot is rejected.
    None,
    /// Requires a single child payload (e.g. `\Deposit`).
    Single,
    /// Accepts zero or more children inside `{ ... }`.
    Multiple,
}

/// Authoritative default value for an optional non-`env` port on a built-in primitive
/// or special built-in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BuiltinDefault {
    Px(f64),
    Integer(i64),
    Float(f64),
    Bool(bool),
    String(&'static str),
    Color(&'static str),
    Enum(&'static str, &'static str),
    Unset,
    /// Symbolic or constructor expression (e.g. `"parent.left"`, `"box.x"`, `"window.dpi"`,
    /// `"font.size"`, `"\\Shadow()"`, `"\\Pagination()"`, `"\\Pagination(breakable: true)"`).
    Expr(&'static str),
}

impl BuiltinDefault {
    /// Converts a literal `BuiltinDefault` into an AST `Expr` for direct use during expansion.
    /// Returns `None` for `Unset` and symbolic `Expr(...)` defaults.
    pub fn to_literal_expr(self, span: Span) -> Option<Expr> {
        match self {
            BuiltinDefault::Px(v) => Some(Expr::Literal(Literal::Distance(v, DistanceUnit::Px, span))),
            BuiltinDefault::Integer(v) => Some(Expr::Literal(Literal::Integer(v, span))),
            BuiltinDefault::Float(v) => Some(Expr::Literal(Literal::Float(v, span))),
            BuiltinDefault::Bool(v) => Some(Expr::Literal(Literal::Bool(v, span))),
            BuiltinDefault::String(s) => Some(Expr::Literal(Literal::String(s.to_string(), span))),
            BuiltinDefault::Color(c) => Some(Expr::Literal(Literal::Color(c.to_string(), span))),
            BuiltinDefault::Enum(en, var) => Some(Expr::Literal(Literal::Enum(
                en.to_string(),
                var.to_string(),
                span,
            ))),
            BuiltinDefault::Unset | BuiltinDefault::Expr(_) => None,
        }
    }
}

/// Shared consumer-side default constants referenced by both built-in schemas and runtime/renderer code.
pub const DEFAULT_WINDOW_DPI: f64 = 96.0;
pub const DEFAULT_WINDOW_VSCROLL: bool = true;
pub const DEFAULT_WINDOW_HSCROLL: bool = true;
pub const DEFAULT_WINDOW_MIN_WIDTH: f64 = 0.0;
pub const DEFAULT_WINDOW_MIN_HEIGHT: f64 = 0.0;
pub const DEFAULT_BORDER_COLOR: &str = "#000000";
pub const DEFAULT_OUTLINE_LEVEL: i64 = 1;
pub const DEFAULT_OPACITY: f64 = 1.0;

/// Encapsulates the schema, scope behavior, content-slot hooks, and port finalization of a built-in primitive element.
pub(in crate::compiler::expand) trait BuiltinPrimitive: Sync {
    /// Canonical primitive name (e.g. `"Rect"`, `"Line"`, `"Text"`).
    fn name(&self) -> &'static str;

    /// Returns true if this primitive has no spatial bounding box (`\Font`).
    fn is_non_spatial(&self) -> bool {
        false
    }

    /// Exact static allowlist of non-event input ports accepted by this primitive.
    /// Every built-in primitive must enumerate its ports here so both expansion and drift tests
    /// share a single source of truth.
    fn accepted_ports(&self) -> &'static [&'static str];

    /// Exact static list of read-only computed alias ports exported by this primitive
    /// (beyond the implicit spatial aliases `left`, `top`, `right`, `bottom` on spatial primitives).
    fn output_aliases(&self) -> &'static [&'static str] {
        &[]
    }

    /// Required non-env port sets for each overload of this primitive (in canonical overload order).
    /// For single-overload primitives (`len() == 1`), `PrimitiveExpander` enforces these required
    /// ports centrally before `finalize_ports`.
    fn required_port_sets(&self) -> &'static [&'static [&'static str]];

    /// Default values for every optional non-`env` port, indexed by overload (matching
    /// `required_port_sets()`). Standard interactive `on_*` handler ports implicitly default
    /// to `BuiltinDefault::Unset` when `accepts_event_handlers()` is `true`.
    fn default_port_sets(&self) -> &'static [&'static [(&'static str, BuiltinDefault)]];

    /// Declares how many children this primitive accepts inside `{ ... }`.
    /// `PrimitiveExpander` enforces `BuiltinChildren::None` centrally.
    fn children_cardinality(&self) -> BuiltinChildren;

    /// Returns true if this primitive also accepts `on_*` event handler ports.
    fn accepts_event_handlers(&self) -> bool {
        false
    }

    /// Constructs the compile error emitted when `port_name` is rejected by `accepts_port`.
    fn rejected_port_error(&self, elem: &ElementNode, port_name: &str, span: Span) -> CompileError {
        CompileError::Custom {
            message: format!(
                "Node '{}' does not accept property '{}'",
                elem.name.as_str(),
                port_name
            ),
            span,
        }
    }

    /// Returns true if child elements inside this primitive's content slot default `x`/`y` to `self.left`/`self.top` (`\Anchor`, `\AnchorScope`).
    fn wires_child_origin_to_self(&self) -> bool {
        false
    }

    /// Returns true if an explicit or ambient `font` on this primitive is forwarded into `env font` for its content slot (`\Text`).
    fn forwards_font_to_content_env(&self) -> bool {
        false
    }

    /// Returns true if this primitive coalesces block prose runs into synthetic `\Text` paragraphs (`\PagedFlow`).
    fn coalesces_block_content(&self) -> bool {
        false
    }

    /// Returns true if this primitive opens a `\PagedFlow` context for its children.
    fn sets_paged_flow(&self) -> bool {
        false
    }

    /// Returns true if this primitive captures `{ ... }` content lazily without eager expansion (`\Deposit`).
    fn defers_content_slot(&self) -> bool {
        false
    }

    /// Registers any built-in enums or auxiliary struct-like components owned by this primitive.
    fn register_types(
        &self,
        _enums: &mut HashMap<String, EnumDef>,
        _registry: &mut HashMap<String, Vec<ComponentDef>>,
        _span: Span,
    ) {
    }

    /// Static type of a built-in port on this primitive.
    fn port_type(&self, port_name: &str) -> Option<StaticType> {
        default_builtin_port_type(port_name)
    }

    /// Default ports exposed in scope to children inside this primitive's content slot.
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
        ]
    }

    /// Hook invoked before expanding children in the primitive's content slot.
    /// Returns the active `ScopeId` to pass down to children.
    fn pre_expand_children(
        &self,
        _node_id: NodeId,
        _elem: &ElementNode,
        ctx: &ElementContext<'_>,
        _doc: &mut ExpandedDocument,
        _registry: &HashMap<String, Vec<ComponentDef>>,
        _node_fonts: &HashMap<NodeId, NodeId>,
    ) -> Result<ScopeId, CompileError> {
        Ok(ctx.active_scope_id)
    }

    /// Validates whether `child_elem` is permitted inside this primitive's content slot.
    fn validate_content_child(
        &self,
        _child_elem: &ElementNode,
        _registry: &HashMap<String, Vec<ComponentDef>>,
    ) -> Result<(), CompileError> {
        Ok(())
    }

    /// Hook invoked when a blank-line paragraph break appears in this primitive's content slot.
    fn on_paragraph_break(&self, _span: Span) -> Result<(), CompileError> {
        Ok(())
    }

    /// Hook invoked when a plain text chunk appears in this primitive's content slot.
    fn on_content_text(&self, _text: &str, _full_text: &mut String, _text_spans: &mut Vec<TextSpan>) {}

    /// Hook invoked after a child element in this primitive's content slot has been expanded.
    #[allow(clippy::too_many_arguments)]
    fn on_content_child(
        &self,
        _doc: &mut ExpandedDocument,
        _node_id: NodeId,
        _child_id: NodeId,
        _child_elem: &ElementNode,
        _full_text: &mut String,
        _text_spans: &mut Vec<TextSpan>,
        _inline_boxes: &mut Vec<InlineBoxSpan>,
        _apply_own_style: bool,
    ) {
    }

    /// Hook invoked after all items in this primitive's content slot have been expanded.
    fn finish_content(
        &self,
        node_id: NodeId,
        doc: &mut ExpandedDocument,
        _full_text: String,
        _text_spans: Vec<TextSpan>,
        _inline_boxes: Vec<InlineBoxSpan>,
    ) {
        if let Some(tc) = &doc.nodes[node_id.0].text_content {
            doc.nodes[node_id.0].text_spans = vec![TextSpan::new(0..tc.len())];
        }
    }

    /// Validates required ports and synthesizes primitive-specific default and derived ports.
    fn finalize_ports(&self, state: &mut PrimitiveExpandState<'_, '_>) -> Result<(), CompileError>;

    /// Returns the canonical overload parameter names for this primitive node.
    fn overload_params(&self, _state: &PrimitiveExpandState<'_, '_>) -> Vec<String> {
        vec![
            "x".to_string(),
            "y".to_string(),
            "width".to_string(),
            "height".to_string(),
        ]
    }
}

impl dyn BuiltinPrimitive {
    /// Non-overridable immutable-alias check backed strictly by `output_aliases()`
    /// (plus implicit spatial aliases `left`, `top`, `right`, `bottom` on spatial primitives).
    pub(in crate::compiler::expand) fn is_immutable_alias_port(&self, port_name: &str) -> bool {
        (!self.is_non_spatial() && matches!(port_name, "left" | "top" | "right" | "bottom"))
            || self.output_aliases().contains(&port_name)
    }

    /// Non-overridable port acceptance check backed strictly by `accepted_ports()` and
    /// `accepts_event_handlers()`.
    pub(in crate::compiler::expand) fn accepts_port(&self, port_name: &str) -> bool {
        self.accepted_ports().contains(&port_name)
            || (self.accepts_event_handlers() && port_name.starts_with("on_"))
    }
}

/// Returns the static type of standard built-in spatial, typographic, visual, and handler ports.
pub(in crate::compiler::expand) fn default_builtin_port_type(port_name: &str) -> Option<StaticType> {
    match port_name {
        "x"
        | "y"
        | "x1"
        | "y1"
        | "x2"
        | "y2"
        | "width"
        | "height"
        | "left"
        | "top"
        | "right"
        | "bottom"
        | "size"
        | "line_height"
        | "letter_spacing"
        | "baseline"
        | "cap_height"
        | "x_height"
        | "ascent"
        | "descent"
        | "em_top"
        | "line_gap"
        | "gap_bottom"
        | "radius"
        | "radius_left"
        | "radius_right"
        | "radius_top"
        | "radius_bottom"
        | "radius_top_left"
        | "radius_top_right"
        | "radius_bottom_right"
        | "radius_bottom_left"
        | "border_width"
        | "thickness"
        | "head_length"
        | "head_width"
        | "length"
        | "shadow_offset_x"
        | "shadow_offset_y"
        | "shadow_blur"
        | "shadow_spread"
        | "scroll_x"
        | "scroll_y"
        | "indent"
        | "word_spacing"
        | "min_width"
        | "min_height"
        | "__flow_body_width" => Some(StaticType::Distance),
        "z" | "weight" | "page" | "end_page" | "page_count" | "orphans" | "widows"
        | "start_page" | "looseness" => Some(StaticType::Integer),
        "opacity"
        | "dpi"
        | "aspect_ratio"
        | "file_dpi"
        | "space_stretch"
        | "space_shrink"
        | "tolerance"
        | "hyphen_penalty"
        | "line_penalty"
        | "flagged_demerits"
        | "fitness_demerits"
        | "sentence_space" => Some(StaticType::Float),
        "color" | "border_color" | "shadow_color" => {
            Some(StaticType::Color)
        }
        "src" => Some(StaticType::Path),
        "family" | "cursor" | "url" | "name" | "path" | "id" | "alt" | "lang" => {
            Some(StaticType::String)
        }
        p if p == "__text" || p.starts_with("__inline_") => Some(StaticType::String),
        "underline" | "italic" | "small_caps" | "selectable" => Some(StaticType::Boolean),
        "clip" | "up" => Some(StaticType::Node("Clip".to_string())),
        "pagination" => Some(StaticType::Node("Pagination".to_string())),
        "paragraph_style" => Some(StaticType::Node("ParagraphStyle".to_string())),
        "font" => Some(StaticType::Node("Font".to_string())),
        "text_bounds" => Some(StaticType::Node("TextBounds".to_string())),
        "shadow" => Some(StaticType::Node("Shadow".to_string())),
        "start_at" => Some(StaticType::Enum("TextStart".to_string())),
        "end_at" => Some(StaticType::Enum("TextEnd".to_string())),
        "cap" => Some(StaticType::Enum("LineCap".to_string())),
        "line_break" => Some(StaticType::Enum("LineBreak".to_string())),
        "hyphens" => Some(StaticType::Enum("Hyphens".to_string())),
        "overflow_wrap" => Some(StaticType::Enum("OverflowWrap".to_string())),
        p if p.starts_with("on_") => Some(StaticType::Handler),
        _ => None,
    }
}

/// Evaluates an `\assert(...)` directive in the given `scope_ctx` and constant environment.
/// Returns `true` if `raw_expr` references `children.len` (structural arity invariant),
/// meaning it must still be checked at expansion time even when layout assertions are deferred.
pub(in crate::compiler::expand) fn is_structural_children_len_assert(expr: &Expr) -> bool {
    match expr {
        Expr::MemberAccess(m) => {
            if matches!(m.target.as_ref(), Expr::Ident(id) if id.as_str() == "children")
                && m.member.as_str() == "len"
            {
                true
            } else {
                is_structural_children_len_assert(&m.target)
            }
        }
        Expr::Paren(inner, _) => is_structural_children_len_assert(inner),
        Expr::Binary(b) => {
            is_structural_children_len_assert(&b.left)
                || is_structural_children_len_assert(&b.right)
        }
        Expr::Unary(u) => is_structural_children_len_assert(&u.operand),
        Expr::Ternary(t) => {
            is_structural_children_len_assert(&t.condition)
                || is_structural_children_len_assert(&t.then_expr)
                || is_structural_children_len_assert(&t.else_expr)
        }
        Expr::Call(c) => c.args.iter().any(is_structural_children_len_assert),
        Expr::MethodCall(m) => {
            is_structural_children_len_assert(&m.target)
                || m.args.iter().any(is_structural_children_len_assert)
        }
        Expr::Match(m) => {
            m.scrutinee
                .as_deref()
                .is_some_and(is_structural_children_len_assert)
                || m.arms.iter().any(|arm| {
                    matches!(&arm.pattern, crate::ast::MatchPattern::Condition(c) if is_structural_children_len_assert(c))
                        || is_structural_children_len_assert(&arm.body)
                })
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
/// Appends implicit non-negativity (`width >= 0px` and/or `height >= 0px`) layout assertions
/// for a spatial primitive node.
pub(in crate::compiler::expand) fn push_implicit_nonneg_asserts(
    state: &mut PrimitiveExpandState<'_, '_>,
    check_width: bool,
    check_height: bool,
) {
    let span = state.elem.span;
    let self_ident = Expr::Ident(Ident::from_node(state.node_id, span));
    let zero = Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, span));
    for (enabled, port) in [(check_width, "width"), (check_height, "height")] {
        if !enabled || !state.ports.contains_key(port) {
            continue;
        }
        let cond = Expr::Binary(BinaryExpr {
            op: BinaryOp::Ge,
            left: std::sync::Arc::new(Expr::MemberAccess(MemberAccessExpr {
                target: std::sync::Arc::new(self_ident.clone()),
                member: Ident::new(port, span),
                span,
            })),
            right: std::sync::Arc::new(zero.clone()),
            span,
        });
        state.doc.push_layout_assert(crate::compiler::expanded::LayoutAssert {
            owner: state.node_id,
            condition: cond,
            message: Some(format!(
                "{} {} must be non-negative",
                state.elem.name.as_str(),
                port
            )),
            span,
            is_implicit: true,
            guard: state.doc.active_expand_guard,
        });
    }
}

pub(in crate::compiler::expand) fn eval_or_defer_assert_directive(
    owner: NodeId,
    assert_dir: &AssertDirective,
    scope_ctx: &ScopeContext<'_>,
    const_env: &HashMap<crate::compiler::graph::VarId, crate::compiler::value::Value>,
    forward_scope: Option<&HashMap<Symbol, LexicalBinding>>,
    defer_non_structural: bool,
    deferred_out: &mut Vec<crate::compiler::expanded::LayoutAssert>,
) -> Result<(), CompileError> {
    let mut rewritten = rewrite_expr(&assert_dir.condition, scope_ctx)?;
    if let Some(scope) = forward_scope {
        if crate::compiler::expand::rewrite::expr_has_scope_ref(&rewritten, scope) {
            rewritten =
                crate::compiler::expand::rewrite::resolve_forward_scope_refs(&rewritten, scope);
        }
    }

    if defer_non_structural && !is_structural_children_len_assert(&assert_dir.condition) {
        deferred_out.push(crate::compiler::expanded::LayoutAssert {
            owner,
            condition: rewritten,
            message: assert_dir.message.clone(),
            span: assert_dir.span,
            is_implicit: false,
            guard: crate::compiler::match_graph::GuardId::UNCONDITIONAL,
        });
        return Ok(());
    }

    match crate::compiler::eval::eval_expr_for_node(&rewritten, owner, const_env) {
        Ok(val) => match val.as_truthy() {
            Some(true) => Ok(()),
            Some(false) => {
                let msg = assert_dir
                    .message
                    .clone()
                    .unwrap_or_else(|| format!("Assertion failed: {}", assert_dir.condition));
                Err(CompileError::AssertionFailed {
                    message: msg,
                    span: assert_dir.span,
                })
            }
            None => Err(CompileError::TypeMismatch {
                expected: "Boolean".to_string(),
                actual: val.type_name().to_string(),
                span: assert_dir.condition.span(),
            }),
        },
        Err(CompileError::AssertionFailed { message, span }) => {
            Err(CompileError::AssertionFailed { message, span })
        }
        Err(CompileError::TypeMismatch {
            expected,
            actual,
            span,
        }) => Err(CompileError::TypeMismatch {
            expected,
            actual,
            span,
        }),
        Err(_) => {
            deferred_out.push(crate::compiler::expanded::LayoutAssert {
                owner,
                condition: rewritten,
                message: assert_dir.message.clone(),
                span: assert_dir.span,
                is_implicit: false,
                guard: crate::compiler::match_graph::GuardId::UNCONDITIONAL,
            });
            Ok(())
        }
    }
}

/// Authoritative port and read-only output schema for non-primitive built-ins
/// (`Window`, `Page`, `Timer`, `IndefiniteTimer`).
///
/// Both the compiler (`window.rs`, `pagination.rs`, `typecheck.rs`, `eval.rs`) and the
/// `components/lang/` drift tests read from these tables directly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpecialBuiltinSpec {
    pub name: &'static str,
    pub accepted_ports: &'static [(&'static str, &'static str)],
    pub required_ports: &'static [&'static str],
    pub default_ports: &'static [(&'static str, BuiltinDefault)],
    pub output_ports: &'static [(&'static str, &'static str)],
    pub children: BuiltinChildren,
}

impl SpecialBuiltinSpec {
    pub fn accepts_port(&self, port_name: &str) -> bool {
        self.accepted_ports.iter().any(|(p, _)| *p == port_name)
    }

    pub fn accepted_port_type(&self, port_name: &str) -> Option<&'static str> {
        self.accepted_ports
            .iter()
            .find(|(p, _)| *p == port_name)
            .map(|(_, ty)| *ty)
    }

    pub fn output_port_type(&self, port_name: &str) -> Option<&'static str> {
        self.output_ports
            .iter()
            .find(|(p, _)| *p == port_name)
            .map(|(_, ty)| *ty)
    }

    pub fn port_type(&self, port_name: &str) -> Option<&'static str> {
        self.accepted_port_type(port_name)
            .or_else(|| self.output_port_type(port_name))
    }
}

/// All non-primitive special built-in specifications checked against `components/lang/`.
pub const ALL_SPECIAL_BUILTINS: &[&SpecialBuiltinSpec] = &[
    &window::WINDOW_SPEC,
    &pagination::PAGE_SPEC,
    &timer::TIMER_SPEC,
    &timer::INDEFINITE_TIMER_SPEC,
    &transition::TRANSITION_CURVE_DISTANCE_SPEC,
    &transition::TRANSITION_CURVE_FLOAT_SPEC,
    &transition::TRANSITION_CURVE_COLOR_SPEC,
    &transition::TRANSITION_SPRING_DISTANCE_SPEC,
    &transition::TRANSITION_SPRING_FLOAT_SPEC,
    &transition::TRANSITION_SPRING_COLOR_SPEC,
];

/// Maps a canonical type name used in `SpecialBuiltinSpec` tables to its `StaticType`.
pub(in crate::compiler::expand) fn static_type_from_canonical_name(ty: &str) -> StaticType {
    match ty {
        "Integer" => StaticType::Integer,
        "Float" => StaticType::Float,
        "Distance" => StaticType::Distance,
        "Area" => StaticType::Area,
        "Duration" => StaticType::Duration,
        "String" => StaticType::String,
        "Path" => StaticType::Path,
        "Boolean" => StaticType::Boolean,
        "Color" => StaticType::Color,
        "Handler" => StaticType::Handler,
        "Expr" | "Expression" => StaticType::Expr,
        "InterruptMode" => StaticType::Enum("InterruptMode".to_string()),
        "Timer" => StaticType::Timer,
        "IndefiniteTimer" => StaticType::IndefiniteTimer,
        other => StaticType::Node(other.to_string()),
    }
}

const ALL_BUILTINS: &[&dyn BuiltinPrimitive] = &[
    &rect::RectPrimitive,
    &line::LinePrimitive,
    &text::TextPrimitive,
    &image::ImagePrimitive,
    &font::FontPrimitive,
    &paragraph_style::ParagraphStylePrimitive,
    &clip::ClipPrimitive,
    &box_prim::BoxPrimitive,
    &anchor::AnchorPrimitive,
    &anchor::AnchorScopePrimitive,
    &anchor::BookmarkPrimitive,
    &box_prim::LinkPrimitive,
    &pagination::PagedFlowPrimitive,
    &pagination::FlowBodyPrimitive,
    &pagination::PaginationPrimitive,
    &pagination::PageBreakPrimitive,
    &pagination::PageValuePrimitive,
    &pagination::PageListPrimitive,
    &pagination::DepositPrimitive,
    &pagination::CollectPrimitive,
];

/// Looks up a built-in primitive handler by element name.
pub(in crate::compiler::expand) fn lookup_builtin(
    name: &str,
    is_inline_span: bool,
) -> Option<&'static dyn BuiltinPrimitive> {
    match name {
        "Rect" => Some(&rect::RectPrimitive),
        "Line" => Some(&line::LinePrimitive),
        "Text" => Some(&text::TextPrimitive),
        "Image" => Some(&image::ImagePrimitive),
        "Font" => Some(&font::FontPrimitive),
        "ParagraphStyle" => Some(&paragraph_style::ParagraphStylePrimitive),
        "Clip" => Some(&clip::ClipPrimitive),
        "Box" => Some(&box_prim::BoxPrimitive),
        "Anchor" => Some(&anchor::AnchorPrimitive),
        "AnchorScope" => Some(&anchor::AnchorScopePrimitive),
        "Bookmark" => Some(&anchor::BookmarkPrimitive),
        "Link" if is_inline_span => Some(&box_prim::LinkPrimitive),
        "PagedFlow" => Some(&pagination::PagedFlowPrimitive),
        "FlowBody" => Some(&pagination::FlowBodyPrimitive),
        "Pagination" => Some(&pagination::PaginationPrimitive),
        "PageBreak" => Some(&pagination::PageBreakPrimitive),
        "PageValue" => Some(&pagination::PageValuePrimitive),
        "PageList" => Some(&pagination::PageListPrimitive),
        "Deposit" => Some(&pagination::DepositPrimitive),
        "Collect" => Some(&pagination::CollectPrimitive),
        _ => None,
    }
}

/// Registers built-in standard enums (`TextEnd`, `TextStart`, `LineCap`) and built-in struct-like
/// components (`TextBounds`, `Shadow`) into `enums` and `registry`.
pub fn register_builtin_enums_and_components(
    enums: &mut HashMap<String, EnumDef>,
    registry: &mut HashMap<String, Vec<ComponentDef>>,
    span: Span,
) {
    for prim in ALL_BUILTINS {
        prim.register_types(enums, registry, span);
    }
    transition::register_transition_types(enums, span);
}

/// Returns the canonical names of all compiler built-in primitives (excluding the internal
/// inline-only `Link` fallback, which is publicly provided by `components/text/Link.dt`).
pub fn public_builtin_primitive_names() -> Vec<&'static str> {
    ALL_BUILTINS
        .iter()
        .map(|p| p.name())
        .filter(|&name| name != "Link")
        .collect()
}

/// Returns whether the named built-in primitive accepts `port_name` as an input port.
/// Returns `None` if `name` is not a registered `BuiltinPrimitive`.
pub fn builtin_primitive_accepts_port(name: &str, port_name: &str) -> Option<bool> {
    let prim = lookup_builtin(name, false)?;
    Some(prim.accepts_port(port_name))
}

/// Returns the exact static slice of non-event input ports accepted by the named built-in primitive.
pub fn builtin_primitive_accepted_ports(name: &str) -> Option<&'static [&'static str]> {
    let prim = lookup_builtin(name, false)?;
    Some(prim.accepted_ports())
}

/// Returns whether the named built-in primitive accepts `on_*` event handler ports.
pub fn builtin_primitive_accepts_event_handlers(name: &str) -> Option<bool> {
    let prim = lookup_builtin(name, false)?;
    Some(prim.accepts_event_handlers())
}

/// Returns the exact static slice of explicit read-only output aliases exported by the named primitive.
pub fn builtin_primitive_output_aliases(name: &str) -> Option<&'static [&'static str]> {
    let prim = lookup_builtin(name, false)?;
    Some(prim.output_aliases())
}

/// Returns the children cardinality accepted by the named built-in primitive.
pub fn builtin_primitive_children_cardinality(name: &str) -> Option<BuiltinChildren> {
    let prim = lookup_builtin(name, false)?;
    Some(prim.children_cardinality())
}

/// Returns the required non-env port sets for each overload of the named built-in primitive.
pub fn builtin_primitive_required_port_sets(
    name: &str,
) -> Option<&'static [&'static [&'static str]]> {
    let prim = lookup_builtin(name, false)?;
    Some(prim.required_port_sets())
}

/// Returns the default values for every optional non-env port per overload of the named built-in primitive.
pub fn builtin_primitive_default_port_sets(
    name: &str,
) -> Option<&'static [&'static [(&'static str, BuiltinDefault)]]> {
    let prim = lookup_builtin(name, false)?;
    Some(prim.default_port_sets())
}

/// Returns the canonical static type name for `port_name` on the named built-in primitive, if known.
pub fn builtin_primitive_port_type_name(name: &str, port_name: &str) -> Option<String> {
    let prim = lookup_builtin(name, false)?;
    prim.port_type(port_name).map(|st| st.canonical_name())
}

/// Returns whether `port_name` is a read-only immutable alias port on the named built-in primitive.
pub fn builtin_primitive_is_immutable_alias(name: &str, port_name: &str) -> Option<bool> {
    let prim = lookup_builtin(name, false)?;
    Some(prim.is_immutable_alias_port(port_name))
}

/// Inserts default spatial alias ports (`left`, `top`, `right`, `bottom`) onto `ports` and `authored_ports`
/// when their corresponding `x`/`y`/`width`/`height` inputs exist and no explicit alias was declared.
/// Shared by both primitive elements and user-defined components.
pub fn insert_default_spatial_aliases(
    node_id: NodeId,
    span: Span,
    ports: &mut HashMap<String, Expr>,
    authored_ports: &mut HashMap<String, Expr>,
) {
    let self_ident = Expr::Ident(Ident::from_node(node_id, span));
    let self_x = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(self_ident.clone()),
        member: Ident::from_symbol(Symbol::X, span),
        span,
    });
    let self_y = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(self_ident.clone()),
        member: Ident::from_symbol(Symbol::Y, span),
        span,
    });
    let self_width = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(self_ident.clone()),
        member: Ident::from_symbol(Symbol::WIDTH, span),
        span,
    });
    let self_height = Expr::MemberAccess(MemberAccessExpr {
        target: std::sync::Arc::new(self_ident.clone()),
        member: Ident::from_symbol(Symbol::HEIGHT, span),
        span,
    });

    if !ports.contains_key("left") && ports.contains_key("x") {
        ports.insert("left".to_string(), self_x.clone());
        authored_ports.insert("left".to_string(), Expr::Ident(Ident::new("x", span)));
    }
    if !ports.contains_key("top") && ports.contains_key("y") {
        ports.insert("top".to_string(), self_y.clone());
        authored_ports.insert("top".to_string(), Expr::Ident(Ident::new("y", span)));
    }
    if !ports.contains_key("right")
        && (ports.contains_key("x") || ports.contains_key("left"))
        && ports.contains_key("width")
    {
        let (left_base, left_authored) = if ports.contains_key("x") {
            (self_x, "x")
        } else {
            (
                Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(self_ident.clone()),
                    member: Ident::new("left", span),
                    span,
                }),
                "left",
            )
        };
        ports.insert(
            "right".to_string(),
            Expr::Binary(BinaryExpr {
                op: BinaryOp::Add,
                left: std::sync::Arc::new(left_base),
                right: std::sync::Arc::new(self_width),
                span,
            }),
        );
        authored_ports.insert(
            "right".to_string(),
            Expr::Binary(BinaryExpr {
                op: BinaryOp::Add,
                left: std::sync::Arc::new(Expr::Ident(Ident::new(left_authored, span))),
                right: std::sync::Arc::new(Expr::Ident(Ident::new("width", span))),
                span,
            }),
        );
    }
    if !ports.contains_key("bottom")
        && (ports.contains_key("y") || ports.contains_key("top"))
        && ports.contains_key("height")
    {
        let (top_base, top_authored) = if ports.contains_key("y") {
            (self_y, "y")
        } else {
            (
                Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(self_ident),
                    member: Ident::new("top", span),
                    span,
                }),
                "top",
            )
        };
        ports.insert(
            "bottom".to_string(),
            Expr::Binary(BinaryExpr {
                op: BinaryOp::Add,
                left: std::sync::Arc::new(top_base),
                right: std::sync::Arc::new(self_height),
                span,
            }),
        );
        authored_ports.insert(
            "bottom".to_string(),
            Expr::Binary(BinaryExpr {
                op: BinaryOp::Add,
                left: std::sync::Arc::new(Expr::Ident(Ident::new(top_authored, span))),
                right: std::sync::Arc::new(Expr::Ident(Ident::new("height", span))),
                span,
            }),
        );
    }
}


/// Applies default `x` and `y` origin ports when an element is an inline span or direct child of an `\InlineBox`.
pub(super) fn apply_inline_origin_defaults(state: &mut PrimitiveExpandState<'_, '_>) {
    let elem = state.elem;
    let ctx = state.ctx;
    let parent_is_inline_box = ctx
        .parent_id
        .is_some_and(|p| state.doc.get_node(p).is_some_and(|n| n.is_inline_box));

    if state.is_inline_span {
        state
            .ports
            .entry("x".to_string())
            .or_insert_with(|| Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, elem.span)));
        state
            .ports
            .entry("y".to_string())
            .or_insert_with(|| Expr::Literal(Literal::Distance(0.0, DistanceUnit::Px, elem.span)));
    } else if parent_is_inline_box {
        if let Some(pid) = ctx.parent_id {
            let p_ident = Expr::Ident(Ident::from_node(pid, elem.span));
            state.ports.entry("x".to_string()).or_insert_with(|| {
                Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(p_ident.clone()),
                    member: Ident::from_symbol(Symbol::X, elem.span),
                    span: elem.span,
                })
            });
            state.ports.entry("y".to_string()).or_insert_with(|| {
                Expr::MemberAccess(MemberAccessExpr {
                    target: std::sync::Arc::new(p_ident),
                    member: Ident::from_symbol(Symbol::Y, elem.span),
                    span: elem.span,
                })
            });
        }
    }
}

/// Stateful template pipeline for expanding a single built-in primitive element.
struct PrimitiveExpander<'a, 'ctx> {
    primitive: &'static dyn BuiltinPrimitive,
    node_id: NodeId,
    elem: &'a ElementNode,
    ctx: &'a ElementContext<'ctx>,
    registry: &'a HashMap<String, Vec<ComponentDef>>,
    doc: &'a mut ExpandedDocument,
    node_fonts: &'a mut HashMap<NodeId, NodeId>,

    active_scope_for_children: ScopeId,
    primitive_scope_ports: Vec<String>,
    font_node_id: Option<NodeId>,
    pre_expanded_font_expr: Option<Expr>,
    pre_rewritten_font_expr: Option<Expr>,
    ambient_font_port_expr: Option<Expr>,

    child_ids: Vec<NodeId>,
    last_child_id: Option<NodeId>,
    full_text: String,
    text_spans: Vec<TextSpan>,
    inline_boxes: Vec<InlineBoxSpan>,
    inline_expr_ports: Vec<(String, Expr)>,
    just_expanded_zero_width_deposit: bool,
}

impl<'a, 'ctx> PrimitiveExpander<'a, 'ctx> {
    fn new(
        primitive: &'static dyn BuiltinPrimitive,
        node_id: NodeId,
        elem: &'a ElementNode,
        ctx: &'a ElementContext<'ctx>,
        registry: &'a HashMap<String, Vec<ComponentDef>>,
        doc: &'a mut ExpandedDocument,
        node_fonts: &'a mut HashMap<NodeId, NodeId>,
    ) -> Result<Box<Self>, CompileError> {
        // Validate that caller or container does not attempt to override immutable spatial alias ports
        // or pass unsupported properties to this primitive.
        for port in &elem.ports {
            if primitive.is_immutable_alias_port(port.name.as_str()) {
                return Err(CompileError::ImmutableAliasPort {
                    node: elem.name.as_str().to_string(),
                    port: port.name.as_str().to_string(),
                    span: port.name.span,
                });
            }
            if !primitive.accepts_port(port.name.as_str()) {
                return Err(primitive.rejected_port_error(
                    elem,
                    port.name.as_str(),
                    port.name.span,
                ));
            }
        }

        // Centrally enforce content-slot prohibition for leaf primitives.
        if primitive.children_cardinality() == BuiltinChildren::None {
            if let Some(slot) = &elem.content {
                return Err(CompileError::Custom {
                    message: format!(
                        "'\\{}' does not accept a {{ ... }} content slot",
                        elem.name.as_str()
                    ),
                    span: slot.span,
                });
            }
        }

        let active_scope_for_children =
            primitive.pre_expand_children(node_id, elem, ctx, doc, registry, node_fonts)?;

        let mut primitive_scope_ports = primitive.scope_ports();
        for p in &elem.ports {
            let pname = p.name.as_str().to_string();
            if !primitive_scope_ports.contains(&pname) {
                primitive_scope_ports.push(pname);
            }
        }

        let mut child_ids = Vec::new();
        let mut last_child_id = None;
        let PreResolvedFont {
            font_node_id,
            pre_expanded_font_expr,
            pre_rewritten_font_expr,
            ambient_font_port_expr,
        } = pre_resolve_primitive_font(
            node_id,
            elem,
            ctx,
            &primitive_scope_ports,
            registry,
            doc,
            node_fonts,
            &mut child_ids,
            &mut last_child_id,
        )?;

        Ok(Box::new(Self {
            primitive,
            node_id,
            elem,
            ctx,
            registry,
            doc,
            node_fonts,
            active_scope_for_children,
            primitive_scope_ports,
            font_node_id,
            pre_expanded_font_expr,
            pre_rewritten_font_expr,
            ambient_font_port_expr,
            child_ids,
            last_child_id,
            full_text: String::new(),
            text_spans: Vec::new(),
            inline_boxes: Vec::new(),
            inline_expr_ports: Vec::new(),
            just_expanded_zero_width_deposit: false,
        }))
    }

    fn expand_content_slot(&mut self) -> Result<(), CompileError> {
        if self.primitive.defers_content_slot() {
            return Ok(());
        }
        let mut custom_env_scope: Option<HashMap<String, EnvEntry>> = None;
        if self.primitive.forwards_font_to_content_env() {
            if let Some(fid) = self.font_node_id {
                let env_clone = custom_env_scope.get_or_insert_with(|| self.ctx.env_scope.clone());
                env_clone.insert(
                    "font".to_string(),
                    EnvEntry::Bound(Expr::Ident(Ident::from_node(
                        fid,
                        self.elem.span,
                    ))),
                );
            } else if let Some(ref font_expr) = self.pre_rewritten_font_expr {
                let env_clone = custom_env_scope.get_or_insert_with(|| self.ctx.env_scope.clone());
                env_clone.insert("font".to_string(), EnvEntry::Bound(font_expr.clone()));
            }
        }
        if self.primitive.name() != "Clip" {
            if let Some(clip_port) = self.elem.ports.iter().find(|p| p.name.as_str() == "clip") {
                let lexical_borrow = self.ctx.lexical_scope.borrow();
                let scope_ctx = ScopeContext::from_element(
                    self.node_id,
                    self.ctx,
                    &self.doc.nodes,
                    &lexical_borrow,
                    self.node_fonts,
                    &self.child_ids,
                );
                if let Ok(rewritten_clip) = rewrite_expr(&clip_port.expr, &scope_ctx) {
                    let env_clone =
                        custom_env_scope.get_or_insert_with(|| self.ctx.env_scope.clone());
                    env_clone.insert("clip".to_string(), EnvEntry::Bound(rewritten_clip));
                }
            }
        }
        let content_env_scope: &HashMap<String, EnvEntry> =
            custom_env_scope.as_ref().unwrap_or(self.ctx.env_scope);

        if self.primitive.coalesces_block_content() {
            self.expand_coalesced_flow_content(content_env_scope)?;
            let full_text = std::mem::take(&mut self.full_text);
            let text_spans = std::mem::take(&mut self.text_spans);
            let inline_boxes = std::mem::take(&mut self.inline_boxes);
            self.primitive
                .finish_content(self.node_id, self.doc, full_text, text_spans, inline_boxes);
            return Ok(());
        }

        if let Some(slot) = &self.elem.content {
            for item in &slot.items {
                match item {
                    ContentItem::Text(chunk) => {
                        let text = if self.just_expanded_zero_width_deposit
                            && self.full_text.ends_with(' ')
                            && chunk.text.starts_with(' ')
                        {
                            &chunk.text[1..]
                        } else {
                            chunk.text.as_str()
                        };
                        self.just_expanded_zero_width_deposit = false;
                        self.primitive.on_content_text(
                            text,
                            &mut self.full_text,
                            &mut self.text_spans,
                        );
                    }
                    ContentItem::InlineExpr(ie) => {
                        self.just_expanded_zero_width_deposit = false;
                        self.expand_content_inline_expr(ie, content_env_scope)?;
                    }
                    ContentItem::Node(child_elem) => {
                        self.expand_content_node(child_elem, content_env_scope)?;
                    }
                    ContentItem::Let(l) => {
                        self.expand_content_let(l, content_env_scope)?;
                    }
                    ContentItem::ParagraphBreak(span) => {
                        self.just_expanded_zero_width_deposit = false;
                        self.primitive.on_paragraph_break(*span)?;
                    }
                    ContentItem::Alias(_)
                    | ContentItem::State(_)
                    | ContentItem::Env(_)
                    | ContentItem::Assert(_) => {}
                    ContentItem::Children(dir) => {
                        self.just_expanded_zero_width_deposit = false;
                        self.expand_content_children(dir, content_env_scope)?;
                    }
                    ContentItem::Match(smatch) => {
                        self.just_expanded_zero_width_deposit = false;
                        self.expand_content_match(smatch, content_env_scope)?;
                    }
                }
            }
        }

        let full_text = std::mem::take(&mut self.full_text);
        let text_spans = std::mem::take(&mut self.text_spans);
        let inline_boxes = std::mem::take(&mut self.inline_boxes);
        self.primitive
            .finish_content(self.node_id, self.doc, full_text, text_spans, inline_boxes);
        Ok(())
    }

    fn expand_coalesced_flow_content(
        &mut self,
        content_env_scope: &HashMap<String, EnvEntry>,
    ) -> Result<(), CompileError> {
        let Some(slot) = &self.elem.content else {
            return Ok(());
        };
        let coalesced = coalesce_block_content_items(&slot.items, self.registry);
        let is_layout_flags: Vec<bool> = coalesced
            .iter()
            .map(|c| match c {
                CoalescedBlockItem::Element { elem, .. } => {
                    !is_non_layout_pagination_directive(elem.name.as_str())
                }
                _ => false,
            })
            .collect();
        let child_in_paged_flow = self.ctx.in_paged_flow || self.primitive.sets_paged_flow();

        for (idx, item) in coalesced.into_iter().enumerate() {
            match item {
                CoalescedBlockItem::NonFlowLet(l) => {
                    self.expand_content_let(l, content_env_scope)?;
                }
                CoalescedBlockItem::Children(dir) => {
                    self.expand_content_children(dir, content_env_scope)?;
                }
                CoalescedBlockItem::Element {
                    elem: mut child_elem,
                    var_name,
                    type_annotation,
                    ..
                } => {
                    if child_elem.name.as_str() == "Text" && child_elem.ports.is_empty() {
                        if let Some(ref mut cslot) = child_elem.content {
                            let has_unrewritten_inline = cslot.items.iter().any(|it| {
                                matches!(it, ContentItem::InlineExpr(ie) if !ie.pre_rewritten)
                            });
                            if has_unrewritten_inline {
                                let empty_children: [NodeId; 0] = [];
                                let lexical_borrow = self.ctx.lexical_scope.borrow();
                                let inst_borrow = self
                                    .ctx
                                    .enclosing_instantiated_children
                                    .map(|c| c.borrow());
                                let enc_child_ids: &[NodeId] = match &inst_borrow {
                                    Some(b) => b.as_slice(),
                                    None => &empty_children,
                                };
                                let scope_ctx = ScopeContext::from_element(
                                    self.node_id,
                                    self.ctx,
                                    &self.doc.nodes,
                                    &lexical_borrow,
                                    self.node_fonts,
                                    enc_child_ids,
                                )
                                .with_env_scope(content_env_scope);
                                for it in &mut cslot.items {
                                    if let ContentItem::InlineExpr(ie) = it {
                                        if !ie.pre_rewritten {
                                            ie.expr = rewrite_expr(&ie.expr, &scope_ctx)?;
                                            ie.pre_rewritten = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let Some(ref ty) = type_annotation {
                        validate_node_type_annotation(
                            child_elem.name.as_str(),
                            child_elem.span,
                            Some(ty),
                            self.ctx.enums,
                            self.registry,
                        )?;
                    }
                    let is_layout = is_layout_flags[idx];
                    let has_next_layout = is_layout
                        && is_layout_flags[idx + 1..].iter().any(|&flag| flag);

                    let wired_child;
                    let target_elem = if is_layout {
                        wired_child = pagination::wire_paged_flow_child_elem(
                            self.node_id,
                            &child_elem,
                            self.last_child_id,
                            self.registry,
                        );
                        &wired_child
                    } else {
                        &child_elem
                    };

                    let child_ctx = ElementContext {
                        parent_id: Some(self.node_id),
                        parent_name: Some(self.elem.name.as_str()),
                        prev_sibling_id: self.last_child_id,
                        has_next_sibling: has_next_layout,
                        parent_ports: &self.primitive_scope_ports,
                        lexical_scope: self.ctx.lexical_scope,
                        top_level_scope: self.ctx.top_level_scope,
                        env_scope: content_env_scope,
                        enclosing_component_id: self.ctx.enclosing_component_id,
                        enclosing_num_children: self.ctx.enclosing_num_children,
                        enclosing_instantiated_children: self.ctx.enclosing_instantiated_children,
                        shadowed_ports: self.ctx.shadowed_ports,
                        is_let: var_name.is_some(),
                        ambient_authored_ports: None,
                        enums: self.ctx.enums,
                        active_scope_id: self.active_scope_for_children,
                        consumer_children: self.ctx.consumer_children,
                        in_paged_flow: child_in_paged_flow,
                        in_page_template: self.ctx.in_page_template,
                        in_unbreakable_flow_container: self.ctx.in_unbreakable_flow_container,
                        enclosing_comp_ports: self.ctx.enclosing_comp_ports,
                    };

                    let child_id = expand_element(
                        target_elem,
                        &child_ctx,
                        self.registry,
                        self.doc,
                        self.node_fonts,
                    )?;
                    if let Some(v_name) = var_name {
                        self.doc.get_node_mut(child_id).unwrap().var_name = Some(v_name.clone());
                        self.ctx
                            .lexical_scope
                            .borrow_mut()
                            .insert(Symbol::new(&v_name), LexicalBinding::Node(child_id));
                    }
                    if is_layout {
                        if let Some(prev_id) = self.last_child_id {
                            if crate::compiler::expand::rewrite::has_any_pending_fwd_refs() {
                                self.ctx.lexical_scope.borrow_mut().insert(
                                    Symbol::next_of(prev_id),
                                    LexicalBinding::Node(child_id),
                                );
                            }
                        }
                        self.last_child_id = Some(child_id);
                    }
                    self.child_ids.push(child_id);
                }
            }
        }
        Ok(())
    }

    fn expand_content_node(
        &mut self,
        child_elem: &ElementNode,
        content_env_scope: &HashMap<String, EnvEntry>,
    ) -> Result<(), CompileError> {
        self.primitive
            .validate_content_child(child_elem, self.registry)?;
        let child_ctx = ElementContext {
            parent_id: Some(self.node_id),
            parent_name: Some(self.elem.name.as_str()),
            prev_sibling_id: self.last_child_id,
            has_next_sibling: false,
            parent_ports: &self.primitive_scope_ports,
            lexical_scope: self.ctx.lexical_scope,
            top_level_scope: self.ctx.top_level_scope,
            env_scope: content_env_scope,
            enclosing_component_id: self.ctx.enclosing_component_id,
            enclosing_num_children: self.ctx.enclosing_num_children,
            enclosing_instantiated_children: self.ctx.enclosing_instantiated_children,
            shadowed_ports: self.ctx.shadowed_ports,
            is_let: false,
            ambient_authored_ports: None,
            enums: self.ctx.enums,
            active_scope_id: self.active_scope_for_children,
            consumer_children: self.ctx.consumer_children,
            in_paged_flow: self.ctx.in_paged_flow,
            in_page_template: self.ctx.in_page_template,
            in_unbreakable_flow_container: self.ctx.in_unbreakable_flow_container,
            enclosing_comp_ports: self.ctx.enclosing_comp_ports,
        };

        let wired_child_elem;
        let target_elem = if self.primitive.wires_child_origin_to_self() {
            wired_child_elem =
                wire_wrapper_child_origin(self.node_id, self.elem, child_elem, self.registry);
            &wired_child_elem
        } else {
            child_elem
        };

        let child_id = expand_element(
            target_elem,
            &child_ctx,
            self.registry,
            self.doc,
            self.node_fonts,
        )?;
        self.child_ids.push(child_id);
        if child_elem.name.as_str() == "Deposit" {
            self.just_expanded_zero_width_deposit = true;
        } else {
            self.just_expanded_zero_width_deposit = false;
            if !is_non_layout_pagination_directive(child_elem.name.as_str()) {
                self.last_child_id = Some(child_id);
            }
        }

        self.primitive.on_content_child(
            self.doc,
            self.node_id,
            child_id,
            child_elem,
            &mut self.full_text,
            &mut self.text_spans,
            &mut self.inline_boxes,
            true,
        );
        Ok(())
    }

    fn expand_content_match(
        &mut self,
        smatch: &crate::ast::StructuralMatchNode,
        content_env_scope: &HashMap<String, EnvEntry>,
    ) -> Result<(), CompileError> {
        let header = {
            let scope_borrow = self.ctx.lexical_scope.borrow();
            let scope_ctx = ScopeContext::from_element(
                self.node_id,
                self.ctx,
                &self.doc.nodes,
                &scope_borrow,
                self.node_fonts,
                &self.child_ids,
            )
            .with_env_scope(content_env_scope);
            super::structural_match::rewrite_match_header(smatch, &scope_ctx)?
        };
        let analyzed = super::structural_match::analyze_match_site(
            smatch,
            header,
            self.ctx.enums,
            self.doc,
            Some(self.node_id),
        )?;

        if let Some(single_ast_idx) = analyzed.specialized_single_arm {
            for item in &smatch.arms[single_ast_idx].body {
                match item {
                    ContentItem::Text(chunk) => {
                        self.primitive.on_content_text(
                            &chunk.text,
                            &mut self.full_text,
                            &mut self.text_spans,
                        );
                    }
                    ContentItem::InlineExpr(ie) => {
                        self.expand_content_inline_expr(ie, content_env_scope)?;
                    }
                    ContentItem::Node(n) => self.expand_content_node(n, content_env_scope)?,
                    ContentItem::Let(l) => self.expand_content_let(l, content_env_scope)?,
                    ContentItem::Children(d) => self.expand_content_children(d, content_env_scope)?,
                    ContentItem::Match(nested) => {
                        self.expand_content_match(nested, content_env_scope)?
                    }
                    _ => {}
                }
            }
            return Ok(());
        }

        let prev_before = self.last_child_id;
        let mut arm_roots = Vec::with_capacity(analyzed.reachable_arms.len());
        for &(ast_idx, arm_id, arm_guard) in &analyzed.reachable_arms {
            let saved_guard = self.doc.active_expand_guard;
            self.doc.active_expand_guard = arm_guard;
            let start_node_idx = self.doc.nodes.len();
            let start_children_len = self.child_ids.len();
            let saved_last = self.last_child_id;
            self.last_child_id = prev_before;

            let mut res = Ok(());
            for item in &smatch.arms[ast_idx].body {
                let r = match item {
                    ContentItem::Node(n) => self.expand_content_node(n, content_env_scope),
                    ContentItem::Let(l) => self.expand_content_let(l, content_env_scope),
                    ContentItem::Children(d) => self.expand_content_children(d, content_env_scope),
                    ContentItem::Match(nested) => {
                        self.expand_content_match(nested, content_env_scope)
                    }
                    _ => Ok(()),
                };
                if let Err(e) = r {
                    res = Err(e);
                    break;
                }
            }
            self.doc.active_expand_guard = saved_guard;
            self.last_child_id = saved_last;
            res?;

            super::structural_match::stamp_arm_nodes_guard(
                self.doc,
                start_node_idx,
                analyzed.parent_guard,
                arm_guard,
            );
            let emitted: Vec<NodeId> = self.child_ids[start_children_len..].to_vec();
            arm_roots.push((arm_id, emitted));
        }

        super::structural_match::wire_match_slot_ports(
            self.doc,
            analyzed.site_id,
            analyzed.slot_node_id,
            &arm_roots,
            prev_before,
            false,
            smatch.span,
        )?;
        self.child_ids.push(analyzed.slot_node_id);
        self.last_child_id = Some(analyzed.slot_node_id);
        Ok(())
    }

    fn expand_content_inline_expr(
        &mut self,
        ie: &crate::ast::InlineExpr,
        content_env_scope: &HashMap<String, EnvEntry>,
    ) -> Result<(), CompileError> {
        if !self.primitive.forwards_font_to_content_env() {
            return Err(CompileError::Custom {
                message: format!(
                    "Inline interpolation '\\(...)' is not allowed inside '\\{}'",
                    self.elem.name.as_str()
                ),
                span: ie.span,
            });
        }
        let rewritten = if ie.pre_rewritten {
            ie.expr.clone()
        } else {
            let empty_children: [NodeId; 0] = [];
            let lexical_borrow = self.ctx.lexical_scope.borrow();
            let inst_borrow = self
                .ctx
                .enclosing_instantiated_children
                .map(|c| c.borrow());
            let enc_child_ids: &[NodeId] = match &inst_borrow {
                Some(b) => b.as_slice(),
                None => &empty_children,
            };
            let scope_ctx = ScopeContext::from_element(
                self.node_id,
                self.ctx,
                &self.doc.nodes,
                &lexical_borrow,
                self.node_fonts,
                enc_child_ids,
            )
            .with_env_scope(content_env_scope);
            rewrite_expr(&ie.expr, &scope_ctx)?
        };
        let wrapped = super::text_flow::wrap_inline_str(rewritten, ie.span);
        let port_name = format!("__inline_{}", self.inline_expr_ports.len());
        self.inline_expr_ports.push((port_name.clone(), wrapped));
        let pos = self.full_text.len();
        self.text_spans
            .push(TextSpan::new(pos..pos).with_dynamic_text_port(self.node_id, port_name));
        Ok(())
    }

    fn expand_content_let(
        &mut self,
        let_binding: &LetBinding,
        content_env_scope: &HashMap<String, EnvEntry>,
    ) -> Result<(), CompileError> {
        if let Some(LetValue::Node(child_elem)) = &let_binding.value {
            validate_node_type_annotation(
                child_elem.name.as_str(),
                child_elem.span,
                let_binding.type_annotation.as_ref(),
                self.ctx.enums,
                self.registry,
            )?;
            self.primitive
                .validate_content_child(child_elem, self.registry)?;
            let child_ctx = ElementContext {
                parent_id: Some(self.node_id),
                parent_name: Some(self.elem.name.as_str()),
                prev_sibling_id: self.last_child_id,
                has_next_sibling: false,
                parent_ports: &self.primitive_scope_ports,
                lexical_scope: self.ctx.lexical_scope,
                top_level_scope: self.ctx.top_level_scope,
                env_scope: content_env_scope,
                enclosing_component_id: self.ctx.enclosing_component_id,
                enclosing_num_children: self.ctx.enclosing_num_children,
                enclosing_instantiated_children: self.ctx.enclosing_instantiated_children,
                shadowed_ports: self.ctx.shadowed_ports,
                is_let: true,
                ambient_authored_ports: None,
                enums: self.ctx.enums,
                active_scope_id: self.active_scope_for_children,
                consumer_children: self.ctx.consumer_children,
                in_paged_flow: self.ctx.in_paged_flow,
                in_page_template: self.ctx.in_page_template,
                in_unbreakable_flow_container: self.ctx.in_unbreakable_flow_container,
                enclosing_comp_ports: self.ctx.enclosing_comp_ports,
            };

            let wired_child_elem;
            let target_elem = if self.primitive.wires_child_origin_to_self() {
                wired_child_elem =
                    wire_wrapper_child_origin(self.node_id, self.elem, child_elem, self.registry);
                &wired_child_elem
            } else {
                child_elem
            };

            let child_id = expand_element(
                target_elem,
                &child_ctx,
                self.registry,
                self.doc,
                self.node_fonts,
            )?;
            self.doc.get_node_mut(child_id).unwrap().var_name =
                Some(let_binding.name.as_str().to_string());
            self.ctx.lexical_scope.borrow_mut().insert(
                let_binding.name.name,
                LexicalBinding::Node(child_id),
            );
            if !is_non_flow_decl_name(child_elem.name.as_str()) {
                self.child_ids.push(child_id);
                if !is_non_layout_pagination_directive(child_elem.name.as_str()) {
                    self.last_child_id = Some(child_id);
                }

                if child_elem.name.as_str() == "Font" {
                    self.node_fonts.insert(child_id, child_id);
                }

                self.primitive.on_content_child(
                    self.doc,
                    self.node_id,
                    child_id,
                    child_elem,
                    &mut self.full_text,
                    &mut self.text_spans,
                    &mut self.inline_boxes,
                    true,
                );
            }
        } else if let Some(LetValue::Expr(raw_expr)) = &let_binding.value {
            let empty_children: [NodeId; 0] = [];
            let rewritten = {
                let lexical_borrow = self.ctx.lexical_scope.borrow();
                let inst_borrow = self
                    .ctx
                    .enclosing_instantiated_children
                    .map(|c| c.borrow());
                let enc_child_ids: &[NodeId] = match &inst_borrow {
                    Some(b) => b.as_slice(),
                    None => &empty_children,
                };
                let scope_ctx = ScopeContext::from_element(
                    self.node_id,
                    self.ctx,
                    &self.doc.nodes,
                    &lexical_borrow,
                    self.node_fonts,
                    enc_child_ids,
                )
                .with_env_scope(content_env_scope);
                let pre = crate::compiler::expand::typecheck::pre_coerce_ast_for_type(
                    raw_expr,
                    let_binding.type_annotation.as_ref(),
                );
                rewrite_expr(&pre, &scope_ctx)?
            };
            let rewritten =
                super::coerce_typed_binding_expr(rewritten, let_binding.type_annotation.as_ref());
            let is_expr_def = matches!(rewritten, Expr::ExprDef(_));
            if self.ctx.enclosing_component_id.is_none()
                && self
                    .doc
                    .window_ports
                    .contains_key(let_binding.name.as_str())
            {
                if is_expr_def {
                    self.ctx.lexical_scope.borrow_mut().insert(
                        let_binding.name.name,
                        LexicalBinding::Expr(rewritten.clone()),
                    );
                }
                self.doc
                    .window_ports
                    .insert(let_binding.name.as_str().to_string(), rewritten);
            } else if is_expr_def
                || matches!(
                    self.ctx.lexical_scope.borrow().get(&let_binding.name.name),
                    None | Some(LexicalBinding::Uninitialized)
                )
            {
                self.doc.push_local_binding(
                    rewritten.clone(),
                    let_binding
                        .type_annotation
                        .as_ref()
                        .map(|t| t.name.as_str().to_string()),
                    raw_expr.span(),
                );
                self.ctx.lexical_scope.borrow_mut().insert(
                    let_binding.name.name,
                    LexicalBinding::Expr(rewritten),
                );
            }
        }
        Ok(())
    }

    fn expand_content_children(
        &mut self,
        dir: &ChildrenDirective,
        content_env_scope: &HashMap<String, EnvEntry>,
    ) -> Result<(), CompileError> {
        for port in &dir.ports {
            if port.name.as_str() == "parent" {
                return Err(CompileError::ReservedPort {
                    node: "Children".to_string(),
                    port: "parent".to_string(),
                    span: port.name.span,
                });
            }
        }
        let Some(consumer_items) = self.ctx.consumer_children else {
            return Ok(());
        };

        let num_consumer_children = consumer_items.len();
        let empty_children: [NodeId; 0] = [];
        for (child_idx, entry) in consumer_items.iter().enumerate() {
            if let Some(chunk) = &entry.raw_text {
                if self.primitive.forwards_font_to_content_env()
                    && dir.ports.is_empty()
                    && entry.forwarded_directives.is_empty()
                {
                    self.primitive.on_content_text(
                        &chunk.text,
                        &mut self.full_text,
                        &mut self.text_spans,
                    );
                    continue;
                }
            }

            if let Some(ie) = &entry.inline_expr {
                if self.primitive.forwards_font_to_content_env()
                    && dir.ports.is_empty()
                    && entry.forwarded_directives.is_empty()
                {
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
                            &self.doc.nodes,
                            self.node_fonts,
                            self.ctx.enums,
                            self.ctx.in_page_template,
                        )?
                    } else {
                        ie.expr.clone()
                    };
                    let wrapped = super::text_flow::wrap_inline_str(rewritten, ie.span);
                    let port_name = format!("__inline_{}", self.inline_expr_ports.len());
                    self.inline_expr_ports.push((port_name.clone(), wrapped));
                    let pos = self.full_text.len();
                    self.text_spans.push(
                        TextSpan::new(pos..pos).with_dynamic_text_port(self.node_id, port_name),
                    );
                    continue;
                }
            }

            let has_next_sibling = child_idx + 1 < num_consumer_children;
            let child_elem = &entry.elem;
            if entry.raw_text.is_none() {
                self.primitive
                    .validate_content_child(child_elem, self.registry)?;
            }

            let mut merged_ports = HashMap::new();
            let mut authored_ambient_ports = HashMap::new();
            let child_node_id = NodeId(self.doc.nodes.len());

            {
                let lexical_borrow = self.ctx.lexical_scope.borrow();
                let inst_borrow = self
                    .ctx
                    .enclosing_instantiated_children
                    .map(|c| c.borrow());
                let enc_child_ids: &[NodeId] = match &inst_borrow {
                    Some(b) => b.as_slice(),
                    None => &empty_children,
                };
                let mut ambient_scope_ctx = ScopeContext::from_element(
                    child_node_id,
                    self.ctx,
                    &self.doc.nodes,
                    &lexical_borrow,
                    self.node_fonts,
                    enc_child_ids,
                )
                .with_parent(
                    Some(self.node_id),
                    Some(self.elem.name.as_str()),
                    &self.primitive_scope_ports,
                )
                .with_siblings(self.last_child_id, has_next_sibling)
                .with_child_node(Some(child_node_id))
                .with_self_target(SelfTarget::Literal(child_node_id))
                .with_env_scope(content_env_scope);
                for ambient in &dir.ports {
                    ambient_scope_ctx.is_event_port = ambient.name.as_str().starts_with("on_");
                    let rewritten = rewrite_expr(&ambient.expr, &ambient_scope_ctx)?;
                    merged_ports.insert(ambient.name.as_str().to_string(), rewritten);
                    authored_ambient_ports
                        .insert(ambient.name.as_str().to_string(), ambient.expr.clone());
                }
            }

            apply_forwarded_directives(
                &entry.forwarded_directives,
                child_node_id,
                self.last_child_id,
                has_next_sibling,
                &self.doc.nodes,
                self.node_fonts,
                self.ctx.enums,
                &mut merged_ports,
                &mut authored_ambient_ports,
            )?;

            for explicit in &child_elem.ports {
                merged_ports.insert(explicit.name.as_str().to_string(), explicit.expr.clone());
                authored_ambient_ports.remove(explicit.name.as_str());
            }

            if self.primitive.wires_child_origin_to_self() {
                if !merged_ports.contains_key("x") {
                    merged_ports.insert(
                        "x".to_string(),
                        Expr::MemberAccess(MemberAccessExpr {
                            target: std::sync::Arc::new(Expr::Ident(Ident::from_node(
                                self.node_id,
                                child_elem.span,
                            ))),
                            member: Ident::from_symbol(Symbol::LEFT, child_elem.span),
                            span: child_elem.span,
                        }),
                    );
                }
                if !merged_ports.contains_key("y") {
                    merged_ports.insert(
                        "y".to_string(),
                        Expr::MemberAccess(MemberAccessExpr {
                            target: std::sync::Arc::new(Expr::Ident(Ident::from_node(
                                self.node_id,
                                child_elem.span,
                            ))),
                            member: Ident::from_symbol(Symbol::TOP, child_elem.span),
                            span: child_elem.span,
                        }),
                    );
                }
                for dim in ["width", "height"] {
                    if self.elem.ports.iter().any(|p| p.name.as_str() == dim)
                        && !merged_ports.contains_key(dim)
                        && anchor::child_accepts_port(child_elem, dim, self.registry)
                    {
                        merged_ports.insert(
                            dim.to_string(),
                            Expr::MemberAccess(MemberAccessExpr {
                                target: std::sync::Arc::new(Expr::Ident(Ident::from_node(
                                    self.node_id,
                                    child_elem.span,
                                ))),
                                member: Ident::new(dim, child_elem.span),
                                span: child_elem.span,
                            }),
                        );
                    }
                }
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

            let text_child_env_storage;
            let child_env_scope = if self.primitive.forwards_font_to_content_env() {
                if let Some(font_entry) = content_env_scope.get("font") {
                    let mut env_clone = entry.caller_env_scope.clone();
                    env_clone.insert("font".to_string(), font_entry.clone());
                    text_child_env_storage = Some(env_clone);
                    text_child_env_storage.as_ref().unwrap()
                } else {
                    &entry.caller_env_scope
                }
            } else {
                &entry.caller_env_scope
            };

            let child_ctx = ElementContext {
                parent_id: Some(self.node_id),
                parent_name: Some(self.elem.name.as_str()),
                prev_sibling_id: self.last_child_id,
                has_next_sibling,
                parent_ports: &self.primitive_scope_ports,
                lexical_scope: entry.effective_lexical_scope(),
                top_level_scope: self.ctx.top_level_scope,
                env_scope: child_env_scope,
                enclosing_component_id: entry.caller_enclosing_component_id,
                enclosing_num_children: entry.caller_enclosing_num_children,
                enclosing_instantiated_children: entry.caller_enclosing_instantiated_children,
                shadowed_ports: entry.effective_shadowed_ports(),
                is_let: entry.var_name.is_some(),
                ambient_authored_ports: Some(&authored_ambient_ports),
                enums: self.ctx.enums,
                active_scope_id: self.active_scope_for_children,
                consumer_children: None,
                in_paged_flow: self.ctx.in_paged_flow,
                in_page_template: self.ctx.in_page_template,
                in_unbreakable_flow_container: self.ctx.in_unbreakable_flow_container,
                enclosing_comp_ports: self.ctx.enclosing_comp_ports,
            };
            let child_id = expand_element(
                &wired_elem,
                &child_ctx,
                self.registry,
                self.doc,
                self.node_fonts,
            )?;
            if let Some(prev_id) = self.last_child_id {
                if crate::compiler::expand::rewrite::has_any_pending_fwd_refs() {
                    self.ctx.lexical_scope.borrow_mut().insert(
                        Symbol::next_of(prev_id),
                        LexicalBinding::Node(child_id),
                    );
                }
            }
            if let Some(v_name) = &entry.var_name {
                self.doc.get_node_mut(child_id).unwrap().var_name = Some(v_name.clone());
                entry
                    .effective_lexical_scope()
                    .borrow_mut()
                    .insert(Symbol::new(v_name), LexicalBinding::Node(child_id));
            }
            if child_elem.name.as_str() == "Font" {
                self.node_fonts.insert(child_id, child_id);
            }
            for inst_list in &entry.instantiated_ids {
                inst_list.borrow_mut().push(child_id);
            }
            self.child_ids.push(child_id);
            if child_elem.name.as_str() == "Deposit" {
                self.just_expanded_zero_width_deposit = true;
            } else {
                self.just_expanded_zero_width_deposit = false;
                if !is_non_layout_pagination_directive(child_elem.name.as_str()) {
                    self.last_child_id = Some(child_id);
                }
            }
            self.primitive.on_content_child(
                self.doc,
                self.node_id,
                child_id,
                child_elem,
                &mut self.full_text,
                &mut self.text_spans,
                &mut self.inline_boxes,
                false,
            );
        }

        Ok(())
    }

    fn expand_inline_port_nodes(&mut self) -> Result<Vec<(String, Expr)>, CompileError> {
        let mut resolved_port_exprs = Vec::with_capacity(self.elem.ports.len() + 1);
        for port in &self.elem.ports {
            if self.elem.name.as_str() == "PagedFlow" && port.name.as_str() == "page" {
                continue;
            }
            if port.name.as_str() == "font" {
                if let Some(ref pre_expr) = self.pre_expanded_font_expr {
                    resolved_port_exprs.push(("font".to_string(), pre_expr.clone()));
                    continue;
                }
            }
            match &port.expr {
                Expr::Node(inline_elem)
                    if !super::is_value_node_name(inline_elem.name.as_str()) =>
                {
                    let child_ctx = ElementContext {
                        parent_id: Some(self.node_id),
                        parent_name: Some(self.elem.name.as_str()),
                        prev_sibling_id: self.last_child_id,
                        has_next_sibling: false,
                        parent_ports: &self.primitive_scope_ports,
                        lexical_scope: self.ctx.lexical_scope,
                        top_level_scope: self.ctx.top_level_scope,
                        env_scope: self.ctx.env_scope,
                        enclosing_component_id: self.ctx.enclosing_component_id,
                        enclosing_num_children: self.ctx.enclosing_num_children,
                        enclosing_instantiated_children: self.ctx.enclosing_instantiated_children,
                        shadowed_ports: self.ctx.shadowed_ports,
                        is_let: self.ctx.is_let,
                        ambient_authored_ports: None,
                        enums: self.ctx.enums,
                        active_scope_id: self.ctx.active_scope_id,
                        consumer_children: None,
                        in_paged_flow: false,
                        in_page_template: self.ctx.in_page_template,
                        in_unbreakable_flow_container: self.ctx.in_unbreakable_flow_container,
                        enclosing_comp_ports: self.ctx.enclosing_comp_ports,
                    };
                    let child_id = expand_element(
                        inline_elem,
                        &child_ctx,
                        self.registry,
                        self.doc,
                        self.node_fonts,
                    )?;
                    if !matches!(
                        inline_elem.name.as_str(),
                        "Font"
                            | "TextBounds"
                            | "Shadow"
                            | "Pagination"
                            | "ParagraphStyle"
                            | "PageValue"
                            | "PageList"
                    ) {
                        self.child_ids.push(child_id);
                        self.last_child_id = Some(child_id);
                    }
                    resolved_port_exprs.push((
                        port.name.as_str().to_string(),
                        Expr::Ident(Ident::from_node(child_id, inline_elem.span)),
                    ));
                }
                other => {
                    resolved_port_exprs.push((port.name.as_str().to_string(), other.clone()));
                }
            }
        }
        if let Some(amb_font) = self.ambient_font_port_expr.take() {
            resolved_port_exprs.push(("font".to_string(), amb_font));
        }
        Ok(resolved_port_exprs)
    }

    #[allow(clippy::type_complexity)]
    fn rewrite_ports_and_eval_asserts(
        &mut self,
        resolved_port_exprs: Vec<(String, Expr)>,
    ) -> Result<
        (
            HashMap<String, Expr>,
            HashMap<String, Expr>,
            HashMap<String, EventHandlerBinding>,
        ),
        CompileError,
    > {
        let empty_enclosing_children: [NodeId; 0] = [];
        let enclosing_children_borrow = self
            .ctx
            .enclosing_instantiated_children
            .map(|c| c.borrow());
        let enclosing_child_ids: &[NodeId] = match &enclosing_children_borrow {
            Some(b) => b.as_slice(),
            None => &empty_enclosing_children,
        };

        // Fallback check if `font` referenced a `\let` declared inside `elem.content`
        if self.font_node_id.is_none() {
            if let Some((_, raw_font_expr)) =
                resolved_port_exprs.iter().find(|(name, _)| name == "font")
            {
                let lexical_borrow = self.ctx.lexical_scope.borrow();
                let temp_scope_ctx = ScopeContext::from_element(
                    self.node_id,
                    self.ctx,
                    &self.doc.nodes,
                    &lexical_borrow,
                    self.node_fonts,
                    enclosing_child_ids,
                );
                if let Ok(Expr::Ident(id)) = rewrite_expr(raw_font_expr, &temp_scope_ctx) {
                    if let Some(fid) = id.node_id() {
                        self.font_node_id = Some(fid);
                    }
                }
            }
        }

        if let Some(fid) = self.font_node_id {
            self.node_fonts.insert(self.node_id, fid);
            self.doc.get_node_mut(self.node_id).unwrap().font = Some(fid);
        } else if self.primitive.is_non_spatial() {
            self.node_fonts.insert(self.node_id, self.node_id);
            self.doc.get_node_mut(self.node_id).unwrap().font = Some(self.node_id);
        }

        let mut ports = HashMap::new();
        let mut authored_ports = HashMap::new();
        let mut event_handlers = HashMap::new();

        let mut deferred_asserts = Vec::new();
        {
            let lexical_borrow = self.ctx.lexical_scope.borrow();
            let scope_ctx = ScopeContext::from_element(
                self.node_id,
                self.ctx,
                &self.doc.nodes,
                &lexical_borrow,
                self.node_fonts,
                enclosing_child_ids,
            );

            if let Some(content_slot) = &self.elem.content {
                let has_slot_assert = content_slot
                    .items
                    .iter()
                    .any(|it| matches!(it, ContentItem::Assert(_)));
                if has_slot_assert {
                    let assert_scope_ctx = scope_ctx
                        .clone()
                        .with_siblings(self.last_child_id, false);
                    for item in &content_slot.items {
                        if let ContentItem::Assert(assert_dir) = item {
                            eval_or_defer_assert_directive(
                                self.node_id,
                                assert_dir,
                                &assert_scope_ctx,
                                &HashMap::new(),
                                None,
                                self.doc.defer_non_structural_asserts,
                                &mut deferred_asserts,
                            )?;
                        }
                    }
                }
            }

            for (port_name, expr) in resolved_port_exprs {
                if let Some(ambient_expr) = self
                    .ctx
                    .ambient_authored_ports
                    .and_then(|m| m.get(&port_name))
                {
                    authored_ports.insert(port_name.clone(), ambient_expr.clone());
                } else if let Some(orig_port) = self
                    .elem
                    .ports
                    .iter()
                    .find(|p| p.name.as_str() == port_name)
                {
                    authored_ports.insert(port_name.clone(), orig_port.expr.clone());
                } else if port_name == "font" {
                    authored_ports.insert(
                        port_name.clone(),
                        Expr::Ident(Ident::new("font", self.elem.span)),
                    );
                } else {
                    authored_ports.insert(port_name.clone(), expr.clone());
                }

                if port_name.starts_with("on_") {
                    let mut event_scope_ctx = scope_ctx.clone();
                    event_scope_ctx.is_event_port = true;
                    let rewritten = rewrite_expr(&expr, &event_scope_ctx)?;
                    if let Some(binding) = extract_event_binding(&port_name, &rewritten) {
                        event_handlers.insert(port_name, binding);
                        continue;
                    }
                }

                let pre_expr = if self.primitive.port_type(&port_name) == Some(StaticType::Path) {
                    std::borrow::Cow::Owned(
                        crate::compiler::expand::typecheck::coerce_syntactic_path_expr(&expr),
                    )
                } else {
                    std::borrow::Cow::Borrowed(&expr)
                };
                let mut rewritten = rewrite_expr(&pre_expr, &scope_ctx)?;
                validate_and_coerce_primitive_port_literal(
                    &port_name,
                    &pre_expr,
                    &mut rewritten,
                    &scope_ctx,
                )?;
                ports.insert(port_name, rewritten);
            }
        }
        for la in deferred_asserts {
            self.doc.push_layout_assert(la);
        }
        crate::compiler::expand::rewrite::sync_materialized_expr_ports_for_node(
            self.node_id,
            &mut ports,
        );

        Ok((ports, authored_ports, event_handlers))
    }

    fn finish(
        mut self: Box<Self>,
        mut ports: HashMap<String, Expr>,
        authored_ports: HashMap<String, Expr>,
        event_handlers: HashMap<String, EventHandlerBinding>,
    ) -> Result<(), CompileError> {
        let mut private_port_names: Vec<String> = Vec::new();
        for (pname, pexpr) in std::mem::take(&mut self.inline_expr_ports) {
            private_port_names.push(pname.clone());
            ports.insert(pname, pexpr);
        }
        let is_inline_span = self
            .ctx
            .parent_id
            .is_some_and(|p| self.doc.get_node(p).is_some_and(|n| n.name == "Text" || n.is_span));
        let child_ids = std::mem::take(&mut self.child_ids);

        let mut state = PrimitiveExpandState {
            node_id: self.node_id,
            elem: self.elem,
            ctx: self.ctx,
            registry: self.registry,
            doc: self.doc,
            node_fonts: self.node_fonts,
            active_scope_for_children: self.active_scope_for_children,
            font_node_id: self.font_node_id,
            is_inline_span,
            child_ids,
            ports,
            authored_ports,
            event_handlers,
        };

        // Centrally enforce required ports for single-overload primitives.
        // (`PagedFlow.page` is intentionally skipped from `state.ports` because it is
        // captured as a raw AST template in `pre_expand_children`, so check `elem.ports`.)
        let req_sets = self.primitive.required_port_sets();
        if req_sets.len() == 1 {
            for &req in req_sets[0] {
                let is_present = state.ports.contains_key(req)
                    || (self.primitive.name() == "PagedFlow"
                        && req == "page"
                        && self.elem.ports.iter().any(|p| p.name.as_str() == "page"));
                if !is_present {
                    return Err(CompileError::MissingPort {
                        node: self.primitive.name().to_string(),
                        port: req.to_string(),
                        span: self.elem.span,
                    });
                }
            }
        }

        if self.primitive.is_non_spatial() {
            self.primitive.finalize_ports(&mut state)?;
            let overload_params = std::sync::Arc::new(self.primitive.overload_params(&state));
            let node = state.doc.get_node_mut(self.node_id).unwrap();
            node.overload_params = overload_params;
            node.children = state.child_ids;
            node.ports = state.ports;
            node.authored_ports =
                crate::compiler::expanded::AuthoredPorts::from_map(state.authored_ports);
            node.font = Some(self.node_id);
            state.node_fonts.insert(self.node_id, self.node_id);
            return Ok(());
        }

        if self.primitive.name() != "Clip" && !state.ports.contains_key("clip") {
            let default_clip = default_inherited_clip_expr(
                self.node_id,
                self.ctx.parent_id,
                self.ctx.env_scope,
                self.elem.span,
            );
            state.ports.insert("clip".to_string(), default_clip);
        }

        self.primitive.finalize_ports(&mut state)?;

        if self.primitive.name() != "Text" {
            apply_inline_origin_defaults(&mut state);
        }

        insert_default_spatial_aliases(
            self.node_id,
            self.elem.span,
            &mut state.ports,
            &mut state.authored_ports,
        );

        let pagination_spec = self::pagination::merge_pagination_specs(
            None,
            state.ports.get("pagination"),
            state.doc,
            self.primitive.name() == "Text",
        );

        if self.primitive.name() != "PagedFlow" {
            state
                .ports
                .entry("page".to_string())
                .or_insert_with(|| Expr::Literal(Literal::Integer(1, self.elem.span)));
        }
        state
            .ports
            .entry("end_page".to_string())
            .or_insert_with(|| Expr::Literal(Literal::Integer(1, self.elem.span)));

        let overload_params = std::sync::Arc::new(self.primitive.overload_params(&state));
        if state.ports.contains_key("__text") {
            private_port_names.push("__text".to_string());
        }
        let node = state.doc.get_node_mut(self.node_id).unwrap();
        node.overload_params = overload_params;
        node.children = state.child_ids;
        node.ports = state.ports;
        if !private_port_names.is_empty() {
            let mut priv_set = (*node.private_ports).clone();
            for pname in private_port_names {
                priv_set.insert(pname);
            }
            node.private_ports = std::sync::Arc::new(priv_set);
        }
        node.authored_ports =
            crate::compiler::expanded::AuthoredPorts::from_map(state.authored_ports);
        node.event_handlers = state.event_handlers;
        node.pagination = pagination_spec;

        Ok(())
    }
}

/// Expands a primitive element (e.g. `\Rect`, `\Text`, `\Font`, `\Line`, `\Clip`, `\Box`, `\Anchor`, `\AnchorScope`).
pub(in crate::compiler::expand) fn expand_primitive_element(
    node_id: NodeId,
    elem: &ElementNode,
    ctx: &ElementContext<'_>,
    registry: &HashMap<String, Vec<ComponentDef>>,
    doc: &mut ExpandedDocument,
    node_fonts: &mut HashMap<NodeId, NodeId>,
) -> Result<(), CompileError> {
    let is_inline_span = ctx
        .parent_id
        .is_some_and(|p| doc.get_node(p).is_some_and(|n| n.name == "Text"));

    let Some(primitive) = lookup_builtin(elem.name.as_str(), is_inline_span) else {
        return Err(CompileError::UndefinedComponent {
            name: elem.name.as_str().to_string(),
            span: elem.name.span,
        });
    };

    let mut expander =
        PrimitiveExpander::new(primitive, node_id, elem, ctx, registry, doc, node_fonts)?;
    expander.expand_content_slot()?;
    let resolved_port_exprs = expander.expand_inline_port_nodes()?;
    let (ports, authored_ports, event_handlers) =
        expander.rewrite_ports_and_eval_asserts(resolved_port_exprs)?;
    expander.finish(ports, authored_ports, event_handlers)
}
