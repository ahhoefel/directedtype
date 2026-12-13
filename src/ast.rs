use std::collections::HashSet;
use std::fmt;

use crate::dom::NodeHandle;
use crate::span::Span;
pub use crate::symbol::Symbol;

/// An identifier with its source span.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ident {
    pub name: Symbol,
    pub span: Span,
}

impl Ident {
    #[inline]
    pub fn new(name: impl Into<Symbol>, span: Span) -> Self {
        Self {
            name: name.into(),
            span,
        }
    }

    #[inline]
    pub const fn from_symbol(name: Symbol, span: Span) -> Self {
        Self { name, span }
    }

    #[inline]
    pub const fn from_node(id: crate::compiler::expanded::NodeId, span: Span) -> Self {
        Self {
            name: Symbol::from_node(id),
            span,
        }
    }

    #[inline]
    pub const fn next_of(id: crate::compiler::expanded::NodeId, span: Span) -> Self {
        Self {
            name: Symbol::next_of(id),
            span,
        }
    }

    #[inline]
    pub const fn agg_child_of(
        parent: crate::compiler::expanded::NodeId,
        idx: usize,
        span: Span,
    ) -> Self {
        Self {
            name: Symbol::agg_child_of(parent, idx),
            span,
        }
    }

    #[inline]
    pub const fn node_id(&self) -> Option<crate::compiler::expanded::NodeId> {
        self.name.node_id()
    }

    #[inline]
    pub const fn is_canonical_node_ref(&self) -> bool {
        self.name.is_canonical_node_ref()
    }

    #[inline]
    pub const fn next_of_node(&self) -> Option<crate::compiler::expanded::NodeId> {
        self.name.next_of_node()
    }

    #[inline]
    pub const fn agg_child_of_node(&self) -> Option<(crate::compiler::expanded::NodeId, usize)> {
        self.name.agg_child_of_node()
    }

    #[inline]
    pub fn as_str(&self) -> &'static str {
        self.name.as_str()
    }

    #[inline]
    pub const fn symbol(&self) -> Symbol {
        self.name
    }
}

impl From<Ident> for Symbol {
    #[inline]
    fn from(id: Ident) -> Self {
        id.name
    }
}

impl From<&Ident> for Symbol {
    #[inline]
    fn from(id: &Ident) -> Self {
        id.name
    }
}

/// A parsed translation unit containing top-level component definitions and node instantiations.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub items: Vec<Item>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Component(ComponentDef),
    Node(ElementNode),
    Let(LetBinding),
    Env(EnvBinding),
    State(StateBinding),
    Use(UseDeclaration),
    Enum(EnumDef),
    Assert(AssertDirective),
    Match(StructuralMatchNode),
}

impl Item {
    pub fn span(&self) -> Span {
        match self {
            Item::Component(c) => c.span,
            Item::Node(n) => n.span,
            Item::Let(l) => l.span,
            Item::Env(e) => e.span,
            Item::State(s) => s.span,
            Item::Use(u) => u.span,
            Item::Enum(e) => e.span,
            Item::Assert(a) => a.span,
            Item::Match(m) => m.span,
        }
    }
}

/// Visibility tier of a top-level named declaration.
///
/// - `Export` (`\export`): package-public (importable externally via `pkg:...` and internally via `/...`).
/// - `Internal` (default): package-internal (importable within the same package via `/...`, hidden externally).
/// - `Private` (`\private`): file-private (visible only within the declaring `.dt` file).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Visibility {
    Private,
    #[default]
    Internal,
    Export,
}

impl fmt::Display for Visibility {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Visibility::Private => write!(f, "\\private"),
            Visibility::Internal => write!(f, "package-internal"),
            Visibility::Export => write!(f, "\\export"),
        }
    }
}

/// Enum definition: `[\\export|\\private] \\Enum Name { Variant1, Variant2, ... }`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumDef {
    pub visibility: Visibility,
    pub name: Ident,
    pub variants: Vec<Ident>,
    pub span: Span,
}

impl EnumDef {
    pub fn has_variant(&self, variant_name: &str) -> bool {
        self.variants.iter().any(|v| v.as_str() == variant_name)
    }
}

/// Single imported item in a named import declaration: `symbol [as alias]`
#[derive(Debug, Clone, PartialEq)]
pub struct UseItem {
    pub name: Ident,
    pub alias: Option<Ident>,
    pub span: Span,
}

impl UseItem {
    /// Returns the name this symbol will be bound to in the importing scope.
    pub fn bound_name(&self) -> &str {
        self.alias.as_ref().map(|a| a.as_str()).unwrap_or(self.name.as_str())
    }
}

/// Anchor root of a package-rooted module path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ModuleRoot {
    /// Current package root: `/path/to/File`
    CurrentPackage,
    /// Named package root: `std:layout/VStack`, `material:Button`
    Package(String),
}

/// Structured package-rooted module path in a `\use` declaration.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModulePath {
    pub root: ModuleRoot,
    pub segments: Vec<String>,
    /// True when referencing a document-level `.wasm` transform bundle (e.g. `\use /transform.wasm`).
    pub is_wasm: bool,
    pub span: Span,
}

impl ModulePath {
    /// Returns the final path segment (the file stem, without `.dt` or `.wasm`).
    pub fn stem(&self) -> &str {
        self.segments.last().map(|s| s.as_str()).unwrap_or("")
    }

    /// Formats the canonical source representation (e.g. `std:layout/VStack`, `/theme/default`).
    pub fn display_path(&self) -> String {
        let joined = self.segments.join("/");
        let ext = if self.is_wasm { ".wasm" } else { "" };
        match &self.root {
            ModuleRoot::CurrentPackage => format!("/{joined}{ext}"),
            ModuleRoot::Package(pkg) => format!("{pkg}:{joined}{ext}"),
        }
    }

    /// Returns the relative filesystem path beneath the target package root (e.g. `layout/VStack.dt`).
    pub fn relative_file_path(&self) -> std::path::PathBuf {
        let mut p = std::path::PathBuf::new();
        for (i, seg) in self.segments.iter().enumerate() {
            if i + 1 == self.segments.len() {
                let ext = if self.is_wasm { "wasm" } else { "dt" };
                p.push(format!("{seg}.{ext}"));
            } else {
                p.push(seg);
            }
        }
        p
    }
}

impl fmt::Display for ModulePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.display_path())
    }
}

/// Module import declaration:
/// - Form 1 (primary symbol matching file stem): `\use std:layout/VStack [as Alias];`
/// - Form 2 (explicit named symbols): `\use { card_dark, button_primary as btn } from /theme/default;`
#[derive(Debug, Clone, PartialEq)]
pub struct UseDeclaration {
    pub module_path: ModulePath,
    pub alias: Option<Ident>,
    pub items: Vec<UseItem>,
    pub span: Span,
}

impl UseDeclaration {
    pub fn is_named(&self) -> bool {
        !self.items.is_empty()
    }

    /// Returns the canonical display form of the import path (e.g. `std:layout/VStack`).
    pub fn path_str(&self) -> String {
        self.module_path.display_path()
    }
}

/// Kind of a component definition: `\Component`, `\Span`, `\InlineBox`, or `\BuiltIn`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ComponentKind {
    #[default]
    Component,
    Span,
    InlineBox,
    BuiltIn,
}

/// Component definition: `\Component Name(params) { body }` or `\Span Name(params) { body }`
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentDef {
    pub visibility: Visibility,
    pub kind: ComponentKind,
    pub name: Ident,
    pub params: Vec<ParamDef>,
    pub body: Vec<ComponentBodyItem>,
    pub span: Span,
    pub schema_cache: crate::compiler::expand::schema::CachedComponentSchema,
}

impl ComponentDef {
    /// Returns the set of all parameter names for this component signature.
    pub fn param_names(&self) -> HashSet<String> {
        self.params
            .iter()
            .map(|p| p.name.as_str().to_string())
            .collect()
    }

    /// Returns the set of required parameter names (parameters without a default expression).
    pub fn required_param_names(&self) -> HashSet<String> {
        self.params
            .iter()
            .filter(|p| p.default_edge.is_none())
            .map(|p| p.name.as_str().to_string())
            .collect()
    }

    /// Returns the set of optional parameter names (parameters with a default expression).
    pub fn optional_param_names(&self) -> HashSet<String> {
        self.params
            .iter()
            .filter(|p| p.default_edge.is_some())
            .map(|p| p.name.as_str().to_string())
            .collect()
    }

    /// Returns true if this signature declares any parameters with default values.
    pub fn has_defaults(&self) -> bool {
        self.params.iter().any(|p| p.default_edge.is_some())
    }
}

pub type ComponentBodyItem = ContentItem;

/// Reactive state variable binding: `\state name = expr;`, `\state name: Type = expr;`, `\state name: Type: expr;`, or uninitialized `\state name: Type;` / `\state name;`
#[derive(Debug, Clone, PartialEq)]
pub struct StateBinding {
    pub visibility: Visibility,
    pub name: Ident,
    pub type_annotation: Option<TypeRef>,
    pub default: Option<Expr>,
    pub span: Span,
}

/// Component identity key: structured list of expressions, e.g. `(row, col)` or `"submit_btn"`
#[derive(Debug, Clone)]
pub struct ComponentKey {
    pub parts: Vec<Expr>,
    pub span: Span,
}

impl ComponentKey {
    pub fn new(parts: Vec<Expr>, span: Span) -> Self {
        Self { parts, span }
    }

    pub fn single(expr: Expr) -> Self {
        let span = expr.span();
        Self {
            parts: vec![expr],
            span,
        }
    }

    pub fn string(s: impl Into<String>) -> Self {
        Self {
            parts: vec![Expr::Literal(Literal::String(s.into(), Span::default()))],
            span: Span::default(),
        }
    }

    pub fn integer(n: i64) -> Self {
        Self {
            parts: vec![Expr::Literal(Literal::Integer(n, Span::default()))],
            span: Span::default(),
        }
    }

    pub fn number(n: f64) -> Self {
        if n.fract() == 0.0 && n.abs() < 1e15 {
            Self::integer(n as i64)
        } else {
            Self {
                parts: vec![Expr::Literal(Literal::Float(n, Span::default()))],
                span: Span::default(),
            }
        }
    }

    pub fn tuple(parts: &[Expr]) -> Self {
        let span = parts.first().map(|p| p.span()).unwrap_or_default();
        Self {
            parts: parts.to_vec(),
            span,
        }
    }

    /// Formats the key for tree and badge display (e.g. `main` for single string `"main"`, `(0, 0)` for tuple).
    pub fn format_key(&self) -> String {
        if self.parts.len() == 1 {
            match &self.parts[0] {
                Expr::Literal(Literal::String(s, _)) => s.clone(),
                Expr::Literal(Literal::Integer(n, _)) => format!("{n}"),
                Expr::Literal(Literal::Float(n, _)) => format!("{n}"),
                Expr::Literal(Literal::Distance(n, u, _)) => format!("{n}{u}"),
                Expr::Literal(Literal::Duration(us, u, _)) => u.format_micros(*us),
                Expr::Ident(id) => id.as_str().to_string(),
                other => format!("{other}"),
            }
        } else {
            let inner: Vec<String> = self
                .parts
                .iter()
                .map(|p| match p {
                    Expr::Literal(Literal::String(s, _)) => format!("\"{s}\""),
                    Expr::Literal(Literal::Integer(n, _)) => format!("{n}"),
                    Expr::Literal(Literal::Float(n, _)) => format!("{n}"),
                    Expr::Literal(Literal::Distance(n, u, _)) => format!("{n}{u}"),
                    Expr::Literal(Literal::Duration(us, u, _)) => u.format_micros(*us),
                    Expr::Ident(id) => id.as_str().to_string(),
                    other => format!("{other}"),
                })
                .collect();
            format!("({})", inner.join(", "))
        }
    }
}

impl PartialEq for ComponentKey {
    fn eq(&self, other: &Self) -> bool {
        self.parts.len() == other.parts.len()
            && self
                .parts
                .iter()
                .zip(&other.parts)
                .all(|(a, b)| expr_eq_ignore_span(a, b))
    }
}

impl Eq for ComponentKey {}

impl fmt::Display for ComponentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "(")?;
        for (i, p) in self.parts.iter().enumerate() {
            if i > 0 {
                write!(f, ", ")?;
            }
            write!(f, "{}", p)?;
        }
        write!(f, ")")
    }
}

/// Helper to compare two AST expressions for semantic equivalence, ignoring source spans.
pub fn expr_eq_ignore_span(a: &Expr, b: &Expr) -> bool {
    match (a, b) {
        (Expr::Literal(l1), Expr::Literal(l2)) => match (l1, l2) {
            (Literal::Integer(i1, _), Literal::Integer(i2, _)) => i1 == i2,
            (Literal::Float(n1, _), Literal::Float(n2, _)) => (n1 - n2).abs() < f64::EPSILON,
            (Literal::Integer(i1, _), Literal::Float(n2, _))
            | (Literal::Float(n2, _), Literal::Integer(i1, _)) => (*i1 as f64 - n2).abs() < f64::EPSILON,
            (Literal::Distance(d1, u1, _), Literal::Distance(d2, u2, _))
            | (Literal::Area(d1, u1, _), Literal::Area(d2, u2, _)) => {
                u1 == u2 && (d1 - d2).abs() < f64::EPSILON
            }
            (Literal::Duration(d1, _, _), Literal::Duration(d2, _, _)) => d1 == d2,
            (Literal::String(s1, _), Literal::String(s2, _)) => s1 == s2,
            (Literal::Path(p1, _), Literal::Path(p2, _)) => p1 == p2,
            (Literal::Bool(b1, _), Literal::Bool(b2, _)) => b1 == b2,
            (Literal::Color(c1, _), Literal::Color(c2, _)) => c1 == c2,
            (Literal::Enum(e1, v1, _), Literal::Enum(e2, v2, _)) => e1 == e2 && v1 == v2,
            _ => false,
        },
        (Expr::Ident(id1), Expr::Ident(id2)) => id1.as_str() == id2.as_str(),
        (Expr::MemberAccess(m1), Expr::MemberAccess(m2)) => {
            m1.member.as_str() == m2.member.as_str() && expr_eq_ignore_span(&m1.target, &m2.target)
        }
        (Expr::Index(i1), Expr::Index(i2)) => {
            expr_eq_ignore_span(&i1.target, &i2.target) && expr_eq_ignore_span(&i1.index, &i2.index)
        }
        (Expr::Binary(b1), Expr::Binary(b2)) => {
            b1.op == b2.op
                && expr_eq_ignore_span(&b1.left, &b2.left)
                && expr_eq_ignore_span(&b1.right, &b2.right)
        }
        (Expr::Unary(u1), Expr::Unary(u2)) => {
            u1.op == u2.op && expr_eq_ignore_span(&u1.operand, &u2.operand)
        }
        (Expr::Paren(p1, _), other) => expr_eq_ignore_span(p1, other),
        (other, Expr::Paren(p2, _)) => expr_eq_ignore_span(other, p2),
        (Expr::Ternary(t1), Expr::Ternary(t2)) => {
            expr_eq_ignore_span(&t1.condition, &t2.condition)
                && expr_eq_ignore_span(&t1.then_expr, &t2.then_expr)
                && expr_eq_ignore_span(&t1.else_expr, &t2.else_expr)
        }
        (Expr::Call(c1), Expr::Call(c2)) => {
            c1.callee.as_str() == c2.callee.as_str()
                && c1.args.len() == c2.args.len()
                && c1
                    .args
                    .iter()
                    .zip(&c2.args)
                    .all(|(a1, a2)| expr_eq_ignore_span(a1, a2))
        }
        (Expr::MethodCall(m1), Expr::MethodCall(m2)) => {
            m1.method.as_str() == m2.method.as_str()
                && expr_eq_ignore_span(&m1.target, &m2.target)
                && m1.args.len() == m2.args.len()
                && m1
                    .args
                    .iter()
                    .zip(&m2.args)
                    .all(|(a1, a2)| expr_eq_ignore_span(a1, a2))
        }
        (Expr::ExprDef(e1), Expr::ExprDef(e2)) => {
            e1.params.len() == e2.params.len()
                && e1
                    .params
                    .iter()
                    .zip(&e2.params)
                    .all(|(p1, p2)| {
                        p1.name.as_str() == p2.name.as_str()
                            && p1.type_annotation.as_ref().map(|t| t.name.as_str())
                                == p2.type_annotation.as_ref().map(|t| t.name.as_str())
                            && match (&p1.default_edge, &p2.default_edge) {
                                (Some(d1), Some(d2)) => expr_eq_ignore_span(d1, d2),
                                (None, None) => true,
                                _ => false,
                            }
                    })
                && expr_eq_ignore_span(&e1.body, &e2.body)
        }
        (Expr::Match(m1), Expr::Match(m2)) => {
            let scrutinee_eq = match (&m1.scrutinee, &m2.scrutinee) {
                (Some(s1), Some(s2)) => expr_eq_ignore_span(s1, s2),
                (None, None) => true,
                _ => false,
            };
            scrutinee_eq
                && m1.arms.len() == m2.arms.len()
                && m1.arms.iter().zip(&m2.arms).all(|(a1, a2)| {
                    let pat_eq = match (&a1.pattern, &a2.pattern) {
                        (MatchPattern::Wildcard(_), MatchPattern::Wildcard(_)) => true,
                        (MatchPattern::Condition(c1), MatchPattern::Condition(c2)) => {
                            expr_eq_ignore_span(c1, c2)
                        }
                        (MatchPattern::Variants(v1), MatchPattern::Variants(v2)) => {
                            v1.len() == v2.len()
                                && v1.iter().zip(v2).all(|(p1, p2)| {
                                    p1.enum_name.as_ref().map(|e| e.as_str())
                                        == p2.enum_name.as_ref().map(|e| e.as_str())
                                        && p1.variant.as_str() == p2.variant.as_str()
                                })
                        }
                        _ => false,
                    };
                    pat_eq && expr_eq_ignore_span(&a1.body, &a2.body)
                })
        }
        (Expr::SlotMux(s1), Expr::SlotMux(s2)) => {
            s1.match_site == s2.match_site
                && s1.arms.len() == s2.arms.len()
                && s1
                    .arms
                    .iter()
                    .zip(&s2.arms)
                    .all(|((id1, e1), (id2, e2))| id1 == id2 && expr_eq_ignore_span(e1, e2))
        }
        (Expr::DomNodeRef(h1, _), Expr::DomNodeRef(h2, _)) => h1 == h2,
        _ => false,
    }
}

/// Public immutable alias port binding: `\alias name = expr;`, `\alias name: Type = expr;`,
/// or (only inside `\BuiltIn` declarations) bodyless `\alias name: Type;`.
#[derive(Debug, Clone, PartialEq)]
pub struct AliasBinding {
    pub name: Ident,
    pub type_annotation: Option<TypeRef>,
    pub value: Option<Expr>,
    pub span: Span,
}

/// Local variable or element binding: `\let name = expr;`, `\let name = \Node(...);`, or uninitialized `\let name;`
#[derive(Debug, Clone, PartialEq)]
pub struct LetBinding {
    pub visibility: Visibility,
    pub name: Ident,
    pub type_annotation: Option<TypeRef>,
    pub value: Option<LetValue>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LetValue {
    Expr(Expr),
    Node(ElementNode),
    Match(StructuralMatchNode),
}

impl LetValue {
    pub fn span(&self) -> Span {
        match self {
            LetValue::Expr(e) => e.span(),
            LetValue::Node(n) => n.span,
            LetValue::Match(m) => m.span,
        }
    }
}

/// Environmental variable binding: `\env name = expr;` or uninitialized `\env name;`
#[derive(Debug, Clone, PartialEq)]
pub struct EnvBinding {
    pub visibility: Visibility,
    pub name: Ident,
    pub type_annotation: Option<TypeRef>,
    pub value: Option<Expr>,
    pub span: Span,
}

/// Parameter definition in a component signature:
/// e.g. `bg_color: Color`, `gap: Number: 16`, `env theme: String`, or `width: max(children.width) + 32`
#[derive(Debug, Clone, PartialEq)]
pub struct ParamDef {
    pub is_env: bool,
    pub name: Ident,
    pub type_annotation: Option<TypeRef>,
    pub default_edge: Option<Expr>,
    pub span: Span,
}

/// A type reference, e.g. `Color`, `Number`, `String`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TypeRef {
    pub name: Ident,
    pub span: Span,
}

/// Element node instantiation: `\Name [ ( [ key ; ] ports ) ] [ { content } ]`
#[derive(Debug, Clone, PartialEq)]
pub struct ElementNode {
    pub name: Ident,
    pub key: Option<ComponentKey>,
    pub ports: Vec<PortBinding>,
    pub content: Option<ContentSlot>,
    pub span: Span,
    pub handle: Option<NodeHandle>,
}

/// The `\Children` directive: `\Children(x: parent.left, y: prev ? prev.bottom + gap : parent.top)`
#[derive(Debug, Clone, PartialEq)]
pub struct ChildrenDirective {
    pub ports: Vec<PortBinding>,
    pub span: Span,
}

/// Port binding: strictly `name: expr`
#[derive(Debug, Clone, PartialEq)]
pub struct PortBinding {
    pub name: Ident,
    pub expr: Expr,
    pub span: Span,
}

/// Content slot delimited by `{ ... }`
#[derive(Debug, Clone, PartialEq)]
pub struct ContentSlot {
    pub items: Vec<ContentItem>,
    pub span: Span,
}

/// Inline expression interpolation inside a content slot: `\(expr)`.
#[derive(Debug, Clone, PartialEq)]
pub struct InlineExpr {
    pub expr: Expr,
    pub span: Span,
    /// Set to `true` when already rewritten into the caller's scope (e.g. during
    /// synthetic paragraph coalescing in a block container).
    pub pre_rewritten: bool,
}

/// Content items inside a content slot: raw text runs interleaved with inline nodes and expressions.
#[derive(Debug, Clone, PartialEq)]
pub enum ContentItem {
    Text(TextChunk),
    InlineExpr(InlineExpr),
    ParagraphBreak(Span),
    Node(ElementNode),
    Children(ChildrenDirective),
    Let(LetBinding),
    Alias(AliasBinding),
    State(StateBinding),
    Env(EnvBinding),
    Assert(AssertDirective),
    Match(StructuralMatchNode),
}

impl ContentItem {
    pub fn span(&self) -> Span {
        match self {
            ContentItem::Text(t) => t.span,
            ContentItem::InlineExpr(e) => e.span,
            ContentItem::ParagraphBreak(s) => *s,
            ContentItem::Node(n) => n.span,
            ContentItem::Children(c) => c.span,
            ContentItem::Let(l) => l.span,
            ContentItem::Alias(a) => a.span,
            ContentItem::State(s) => s.span,
            ContentItem::Env(e) => e.span,
            ContentItem::Assert(a) => a.span,
            ContentItem::Match(m) => m.span,
        }
    }
}

/// Structural `\match` node performing DOM subtree substitution across finite branches.
#[derive(Debug, Clone, PartialEq)]
pub struct StructuralMatchNode {
    pub scrutinee: Option<Expr>,
    pub arms: Vec<StructuralMatchArm>,
    pub span: Span,
}

/// A single arm inside a structural `\match` (`pattern => \Elem` or `pattern => { ... }`).
#[derive(Debug, Clone, PartialEq)]
pub struct StructuralMatchArm {
    pub pattern: MatchPattern,
    pub body: Vec<ContentItem>,
    pub span: Span,
}

/// An assertion directive: `\assert condition as "message";` or `\assert condition;`
#[derive(Debug, Clone, PartialEq)]
pub struct AssertDirective {
    pub condition: Expr,
    pub message: Option<String>,
    pub span: Span,
}

/// A normalized raw text chunk inside a content slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextChunk {
    pub text: String,
    pub span: Span,
}

/// Late-bound algebraic expression representing an edge in the layout DAG.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Literal(Literal),
    Ident(Ident),
    MemberAccess(MemberAccessExpr),
    Index(IndexExpr),
    Ternary(TernaryExpr),
    Call(CallExpr),
    MethodCall(MethodCallExpr),
    Binary(BinaryExpr),
    Unary(UnaryExpr),
    Paren(std::sync::Arc<Expr>, Span),
    Node(Box<ElementNode>),
    ExprDef(std::sync::Arc<ExprDef>),
    Match(std::sync::Arc<MatchExpr>),
    SlotMux(std::sync::Arc<SlotMuxExpr>),
    DomNodeRef(crate::dom::NodeHandle, Span),
}

/// Compiler-internal multiplexer selecting the value from whichever arm of a
/// structural `\match` site is currently active.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotMuxExpr {
    pub match_site: u32,
    pub arms: Vec<(u16, std::sync::Arc<Expr>)>,
    pub span: Span,
}

/// Reusable expression literal: `\Expr(param1: Type1, ...) { <body_expr> }` or `\Expr { <body_expr> }`.
#[derive(Debug, Clone, PartialEq)]
pub struct ExprDef {
    pub params: Vec<ParamDef>,
    pub body: std::sync::Arc<Expr>,
    pub span: Span,
}

/// A single enum variant pattern in a `match` arm: either bare `H1` or qualified `TypographyVariant.H1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumVariantPattern {
    pub enum_name: Option<Ident>,
    pub variant: Ident,
    pub span: Span,
}

/// Pattern on the left-hand side of `=>` in a `match` arm.
#[derive(Debug, Clone, PartialEq)]
pub enum MatchPattern {
    /// One or more enum variants separated by `|` (`H1 | H2 => ...`).
    Variants(Vec<EnumVariantPattern>),
    /// A boolean condition expression (`x < 100px => ...`).
    Condition(Expr),
    /// Catch-all wildcard (`_ => ...`).
    Wildcard(Span),
}

impl MatchPattern {
    pub fn span(&self) -> Span {
        match self {
            MatchPattern::Variants(vars) => {
                if let (Some(first), Some(last)) = (vars.first(), vars.last()) {
                    first.span.merge(last.span)
                } else {
                    Span::default()
                }
            }
            MatchPattern::Condition(expr) => expr.span(),
            MatchPattern::Wildcard(span) => *span,
        }
    }
}

/// A single arm inside a `match` expression (`pattern => body`).
#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pattern: MatchPattern,
    pub body: Expr,
    pub span: Span,
}

/// Match expression:
/// - Enum match: `match scrutinee { H1 => 96px, H2 | H3 => 60px, _ => 16px }`
/// - Boolean condition match: `match { x < 100px => 10px, _ => 20px }`
#[derive(Debug, Clone, PartialEq)]
pub struct MatchExpr {
    pub scrutinee: Option<std::sync::Arc<Expr>>,
    pub arms: Vec<MatchArm>,
    pub span: Span,
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::Literal(lit) => lit.span(),
            Expr::Ident(id) => id.span,
            Expr::MemberAccess(m) => m.span,
            Expr::Index(ix) => ix.span,
            Expr::Ternary(t) => t.span,
            Expr::Call(c) => c.span,
            Expr::MethodCall(m) => m.span,
            Expr::Binary(b) => b.span,
            Expr::Unary(u) => u.span,
            Expr::Paren(_, span) => *span,
            Expr::Node(n) => n.span,
            Expr::ExprDef(e) => e.span,
            Expr::Match(m) => m.span,
            Expr::SlotMux(m) => m.span,
            Expr::DomNodeRef(_, span) => *span,
        }
    }

    pub fn integer(val: i64) -> Self {
        Expr::Literal(Literal::Integer(val, Span::default()))
    }

    pub fn float(val: f64) -> Self {
        Expr::Literal(Literal::Float(val, Span::default()))
    }

    pub fn distance(val: f64, unit: DistanceUnit) -> Self {
        Expr::Literal(Literal::Distance(val, unit, Span::default()))
    }

    pub fn distance_px(val: f64) -> Self {
        Expr::Literal(Literal::Distance(val, DistanceUnit::Px, Span::default()))
    }

    pub fn duration(micros: i64, unit: DurationUnit) -> Self {
        Expr::Literal(Literal::Duration(micros, unit, Span::default()))
    }

    pub fn duration_secs(secs: i64) -> Self {
        Expr::Literal(Literal::Duration(secs * 1_000_000, DurationUnit::S, Span::default()))
    }

    pub fn duration_ms(ms: i64) -> Self {
        Expr::Literal(Literal::Duration(ms * 1_000, DurationUnit::Ms, Span::default()))
    }

    pub fn number(val: f64) -> Self {
        if val.fract() == 0.0 && val.abs() < 1e15 {
            Self::integer(val as i64)
        } else {
            Self::float(val)
        }
    }

    pub fn lit(val: f64) -> Self {
        Self::number(val)
    }

    pub fn string(val: impl Into<String>) -> Self {
        Expr::Literal(Literal::String(val.into(), Span::default()))
    }

    pub fn bool(val: bool) -> Self {
        Expr::Literal(Literal::Bool(val, Span::default()))
    }

    pub fn color(val: impl Into<String>) -> Self {
        Expr::Literal(Literal::Color(val.into(), Span::default()))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MemberAccessExpr {
    pub target: std::sync::Arc<Expr>,
    pub member: Ident,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IndexExpr {
    pub target: std::sync::Arc<Expr>,
    pub index: std::sync::Arc<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TernaryExpr {
    pub condition: std::sync::Arc<Expr>,
    pub then_expr: std::sync::Arc<Expr>,
    pub else_expr: std::sync::Arc<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CallExpr {
    pub callee: Ident,
    pub args: Vec<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MethodCallExpr {
    pub target: std::sync::Arc<Expr>,
    pub method: Ident,
    pub args: Vec<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BinaryExpr {
    pub op: BinaryOp,
    pub left: std::sync::Arc<Expr>,
    pub right: std::sync::Arc<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UnaryExpr {
    pub op: UnaryOp,
    pub operand: std::sync::Arc<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DistanceUnit {
    Px,
    Pt,
    Em,
    In,
    Pc,
    Mm,
    Cm,
}

impl DistanceUnit {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "px" => Some(Self::Px),
            "pt" => Some(Self::Pt),
            "em" => Some(Self::Em),
            "in" => Some(Self::In),
            "pc" => Some(Self::Pc),
            "mm" => Some(Self::Mm),
            "cm" => Some(Self::Cm),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Px => "px",
            Self::Pt => "pt",
            Self::Em => "em",
            Self::In => "in",
            Self::Pc => "pc",
            Self::Mm => "mm",
            Self::Cm => "cm",
        }
    }

    /// Exact PostScript point multiplier for DPI-scaled physical print units (`pt`, `in`, `pc`, `mm`, `cm`).
    pub const fn points_per_unit(&self) -> Option<f64> {
        match self {
            Self::Pt => Some(1.0),
            Self::In => Some(72.0),
            Self::Pc => Some(12.0),
            Self::Mm => Some(72.0 / 25.4),
            Self::Cm => Some(72.0 / 2.54),
            Self::Px | Self::Em => None,
        }
    }

    /// Resolves a distance conversion function or method name (`to_px`, `to_pt`, `to_in`, `to_pc`, `to_mm`, `to_cm`).
    pub fn from_conversion_fn(name: &str) -> Option<Self> {
        match name {
            "to_px" => Some(Self::Px),
            "to_pt" => Some(Self::Pt),
            "to_in" => Some(Self::In),
            "to_pc" => Some(Self::Pc),
            "to_mm" => Some(Self::Mm),
            "to_cm" => Some(Self::Cm),
            _ => None,
        }
    }
}

impl fmt::Display for DistanceUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DurationUnit {
    S,
    Ms,
}

impl DurationUnit {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "s" => Some(Self::S),
            "ms" => Some(Self::Ms),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::S => "s",
            Self::Ms => "ms",
        }
    }

    /// Maximum number of base-10 decimal places supported for this unit.
    pub fn max_decimals(&self) -> usize {
        match self {
            Self::S => 6,
            Self::Ms => 3,
        }
    }

    /// Microseconds per 1 whole unit.
    pub fn micros_per_unit(&self) -> i64 {
        match self {
            Self::S => 1_000_000,
            Self::Ms => 1_000,
        }
    }

    /// Parses a base-10 numeric literal string (without the unit suffix) into exact `i64` microseconds.
    /// Rejects scientific notation or decimal digits exceeding `self.max_decimals()`.
    pub fn parse_micros(&self, num_str: &str) -> Result<i64, String> {
        let max_dec = self.max_decimals();
        let scale = self.micros_per_unit();

        if num_str.contains(['e', 'E']) {
            return Err(format!(
                "Duration literal '{}{}' cannot use scientific notation; use base-10 decimals up to {} decimal places",
                num_str,
                self.as_str(),
                max_dec
            ));
        }

        let (whole_str, frac_str) = match num_str.split_once('.') {
            Some((w, f)) => (w, f),
            None => (num_str, ""),
        };

        if frac_str.len() > max_dec {
            return Err(format!(
                "Duration literal '{}{}' has {} decimal places, exceeding the maximum of {} decimal places for '{}'",
                num_str,
                self.as_str(),
                frac_str.len(),
                max_dec,
                self.as_str()
            ));
        }

        let whole = whole_str.parse::<i64>().map_err(|_| {
            format!("Invalid duration literal '{}{}'", num_str, self.as_str())
        })?;
        let whole_micros = whole.checked_mul(scale).ok_or_else(|| {
            format!("Duration literal '{}{}' overflows i64 microseconds", num_str, self.as_str())
        })?;

        if frac_str.is_empty() {
            return Ok(whole_micros);
        }

        let frac = frac_str.parse::<i64>().map_err(|_| {
            format!("Invalid duration literal '{}{}'", num_str, self.as_str())
        })?;
        let frac_scale = 10_i64.pow((max_dec - frac_str.len()) as u32);
        let frac_micros = frac.checked_mul(frac_scale).ok_or_else(|| {
            format!("Duration literal '{}{}' overflows i64 microseconds", num_str, self.as_str())
        })?;

        whole_micros.checked_add(frac_micros).ok_or_else(|| {
            format!("Duration literal '{}{}' overflows i64 microseconds", num_str, self.as_str())
        })
    }

    /// Formats an `i64` microsecond value in this unit (`s` or `ms`), preserving exact base-10 decimals.
    pub fn format_micros(&self, micros: i64) -> String {
        let scale = self.micros_per_unit() as u64;
        let width = self.max_decimals();
        let sign = if micros < 0 { "-" } else { "" };
        let abs = micros.unsigned_abs();
        let whole = abs / scale;
        let rem = abs % scale;
        if rem == 0 {
            format!("{}{}{}", sign, whole, self.as_str())
        } else {
            let frac_padded = format!("{:0width$}", rem, width = width);
            let frac_trimmed = frac_padded.trim_end_matches('0');
            format!("{}{}.{}{}", sign, whole, frac_trimmed, self.as_str())
        }
    }
}

impl fmt::Display for DurationUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    Integer(i64, Span),
    Float(f64, Span),
    Distance(f64, DistanceUnit, Span),
    Area(f64, DistanceUnit, Span),
    Duration(i64, DurationUnit, Span),
    String(String, Span),
    Path(String, Span),
    Bool(bool, Span),
    Color(String, Span),
    Enum(String, String, Span),
}

impl Literal {
    pub fn span(&self) -> Span {
        match self {
            Literal::Integer(_, span)
            | Literal::Float(_, span)
            | Literal::Distance(_, _, span)
            | Literal::Area(_, _, span)
            | Literal::Duration(_, _, span)
            | Literal::String(_, span)
            | Literal::Path(_, span)
            | Literal::Bool(_, span)
            | Literal::Color(_, span)
            | Literal::Enum(_, _, span) => *span,
        }
    }

    pub fn type_name(&self) -> &str {
        match self {
            Literal::Integer(..) => "Integer",
            Literal::Float(..) => "Float",
            Literal::Distance(..) => "Distance",
            Literal::Area(..) => "Area",
            Literal::Duration(..) => "Duration",
            Literal::String(..) => "String",
            Literal::Path(..) => "Path",
            Literal::Bool(..) => "Boolean",
            Literal::Color(..) => "Color",
            Literal::Enum(enum_name, ..) => enum_name.as_str(),
        }
    }

    pub fn matches_type_name(&self, expected: &str) -> bool {
        match expected {
            "Integer" => matches!(self, Literal::Integer(..)),
            "Float" => matches!(self, Literal::Float(..) | Literal::Integer(..)),
            "Distance" => matches!(self, Literal::Distance(..) | Literal::Integer(0, _)),
            "Area" => matches!(self, Literal::Area(..) | Literal::Integer(0, _)),
            "Duration" => matches!(self, Literal::Duration(..) | Literal::Integer(0, _)),
            "String" => matches!(self, Literal::String(..)),
            "Path" => matches!(self, Literal::Path(..)),
            "Boolean" => matches!(self, Literal::Bool(..)),
            "Color" => matches!(self, Literal::Color(..)),
            "Expr" | "Expression" => false,
            custom => match self {
                Literal::Enum(enum_name, ..) => enum_name == custom,
                _ => false,
            },
        }
    }
}

impl fmt::Display for Ident {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name)
    }
}

impl fmt::Display for BinaryOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BinaryOp::Add => write!(f, "+"),
            BinaryOp::Sub => write!(f, "-"),
            BinaryOp::Mul => write!(f, "*"),
            BinaryOp::Div => write!(f, "/"),
            BinaryOp::Rem => write!(f, "%"),
            BinaryOp::Eq => write!(f, "=="),
            BinaryOp::Ne => write!(f, "!="),
            BinaryOp::Lt => write!(f, "<"),
            BinaryOp::Le => write!(f, "<="),
            BinaryOp::Gt => write!(f, ">"),
            BinaryOp::Ge => write!(f, ">="),
            BinaryOp::And => write!(f, "&&"),
            BinaryOp::Or => write!(f, "||"),
        }
    }
}

impl fmt::Display for UnaryOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UnaryOp::Neg => write!(f, "-"),
            UnaryOp::Not => write!(f, "!"),
        }
    }
}

impl fmt::Display for Literal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Literal::Integer(n, _) => write!(f, "{}", n),
            Literal::Float(n, _) => write!(f, "{}", n),
            Literal::Distance(n, u, _) => {
                if n.fract() == 0.0 && n.abs() < 1e15 {
                    write!(f, "{}{}", *n as i64, u)
                } else {
                    write!(f, "{}{}", n, u)
                }
            }
            Literal::Area(n, u, _) => {
                if n.fract() == 0.0 && n.abs() < 1e15 {
                    write!(f, "{}{}^2", *n as i64, u)
                } else {
                    write!(f, "{}{}^2", n, u)
                }
            }
            Literal::Duration(us, u, _) => write!(f, "{}", u.format_micros(*us)),
            Literal::String(s, _) | Literal::Path(s, _) => write!(f, "\"{}\"", s),
            Literal::Bool(b, _) => write!(f, "{}", b),
            Literal::Color(c, _) => write!(f, "{}", c),
            Literal::Enum(e, v, _) => write!(f, "{}.{}", e, v),
        }
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Expr::Literal(lit) => write!(f, "{}", lit),
            Expr::Ident(id) => write!(f, "{}", id),
            Expr::MemberAccess(m) => write!(f, "{}.{}", m.target, m.member),
            Expr::Index(ix) => write!(f, "{}[{}]", ix.target, ix.index),
            Expr::Ternary(t) => write!(f, "{} ? {} : {}", t.condition, t.then_expr, t.else_expr),
            Expr::Call(c) => {
                write!(f, "{}(", c.callee)?;
                for (i, arg) in c.args.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", arg)?;
                }
                write!(f, ")")
            }
            Expr::MethodCall(m) => {
                write!(f, "{}.{}(", m.target, m.method)?;
                for (i, arg) in m.args.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", arg)?;
                }
                write!(f, ")")
            }
            Expr::Binary(b) => write!(f, "{} {} {}", b.left, b.op, b.right),
            Expr::Unary(u) => write!(f, "{}{}", u.op, u.operand),
            Expr::Paren(inner, _) => write!(f, "({})", inner),
            Expr::Node(node) => write!(f, "\\{}(...)", node.name),
            Expr::ExprDef(def) => {
                if def.params.is_empty() {
                    write!(f, "\\Expr {{ {} }}", def.body)
                } else {
                    write!(f, "\\Expr(")?;
                    for (i, p) in def.params.iter().enumerate() {
                        if i > 0 {
                            write!(f, ", ")?;
                        }
                        write!(f, "{}", p.name)?;
                        if let Some(ty) = &p.type_annotation {
                            write!(f, ": {}", ty.name)?;
                        }
                        if let Some(def_val) = &p.default_edge {
                            write!(f, " = {}", def_val)?;
                        }
                    }
                    write!(f, ") {{ {} }}", def.body)
                }
            }
            Expr::Match(m) => {
                if let Some(scrutinee) = &m.scrutinee {
                    write!(f, "match {} {{ ", scrutinee)?;
                } else {
                    write!(f, "match {{ ")?;
                }
                for (i, arm) in m.arms.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    match &arm.pattern {
                        MatchPattern::Wildcard(_) => write!(f, "_ => {}", arm.body)?,
                        MatchPattern::Condition(cond) => write!(f, "{} => {}", cond, arm.body)?,
                        MatchPattern::Variants(vars) => {
                            for (vi, v) in vars.iter().enumerate() {
                                if vi > 0 {
                                    write!(f, " | ")?;
                                }
                                if let Some(en) = &v.enum_name {
                                    write!(f, "{}.{}", en, v.variant)?;
                                } else {
                                    write!(f, "{}", v.variant)?;
                                }
                            }
                            write!(f, " => {}", arm.body)?;
                        }
                    }
                }
                write!(f, " }}")
            }
            Expr::SlotMux(m) => {
                write!(f, "__slot_mux(S_{} {{ ", m.match_site)?;
                for (i, (arm_id, expr)) in m.arms.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{} => {}", arm_id, expr)?;
                }
                write!(f, " }})")
            }
            Expr::DomNodeRef(h, _) => write!(f, "__dom_node({}:{})", h.index(), h.generation()),
        }
    }
}
