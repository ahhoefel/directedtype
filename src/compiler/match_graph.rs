//! Structural `\match` guards, scrutinee domains, viewport-domain algebra,
//! and SCC-factored topological schedule types.

use crate::ast::{BinaryOp, DistanceUnit, Expr, Literal, UnaryOp};
use crate::compiler::expanded::NodeId;
use crate::compiler::graph::{VarId, VarIndex};
use crate::span::Span;
use std::fmt;

/// Unique identifier for a structural `\match` decision site in the expanded document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MatchSiteId(pub u32);

/// Arm index within a `MatchSiteId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MatchArmId(pub u16);

/// Interned handle for a conjunctive `MatchGuard` (`GuardId::UNCONDITIONAL = GuardId(0)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct GuardId(pub u32);

impl GuardId {
    pub const UNCONDITIONAL: Self = Self(0);

    #[inline]
    pub const fn is_unconditional(self) -> bool {
        self.0 == 0
    }
}

/// Atomic arm assumption: match site `site` selected arm `arm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArmChoice {
    pub site: MatchSiteId,
    pub arm: MatchArmId,
}

/// Conjunctive path guard (sorted, deduplicated list of `ArmChoice`s; empty = unconditional).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct MatchGuard {
    pub choices: Vec<ArmChoice>,
}

impl MatchGuard {
    pub fn unconditional() -> Self {
        Self {
            choices: Vec::new(),
        }
    }

    pub fn is_unconditional(&self) -> bool {
        self.choices.is_empty()
    }

    /// Returns a new guard conjoining `self` with `choice`, or `None` if `self` already
    /// fixes `choice.site` to a different arm (contradiction).
    pub fn with_choice(&self, choice: ArmChoice) -> Option<Self> {
        for existing in &self.choices {
            if existing.site == choice.site {
                if existing.arm == choice.arm {
                    return Some(self.clone());
                } else {
                    return None;
                }
            }
        }
        let mut choices = self.choices.clone();
        choices.push(choice);
        choices.sort();
        Some(Self { choices })
    }

    /// Conjoins two guards, returning `None` if they assign different arms to the same site.
    pub fn conjoin(&self, other: &Self) -> Option<Self> {
        let mut acc = self.clone();
        for &c in &other.choices {
            acc = acc.with_choice(c)?;
        }
        Some(acc)
    }

    /// Checks whether every arm choice in `self` is currently active in `active_arms`.
    #[inline]
    pub fn is_active(&self, active_arms: &[u16]) -> bool {
        self.choices.iter().all(|c| {
            active_arms
                .get(c.site.0 as usize)
                .is_some_and(|&active| active == c.arm.0)
        })
    }
}

/// Canonical independent decision variable driving one or more structural `\match` sites.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ScrutineeKey {
    /// A root finite `\state` variable (`Boolean` or `\Enum`).
    StateVar(VarId),
    /// The continuous viewport + print domain `(window.width, window.height, window.is_print)`.
    ViewportDomain,
    /// Fallback key for a scrutinee expression whose root cannot be reduced to a single
    /// state variable or viewport predicate.
    MatchSite(MatchSiteId),
}

impl fmt::Display for ScrutineeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScrutineeKey::StateVar(v) => write!(f, "{v}"),
            ScrutineeKey::ViewportDomain => write!(f, "window"),
            ScrutineeKey::MatchSite(s) => write!(f, "match_site_{}", s.0),
        }
    }
}

/// Concrete discrete value for a `ScrutineeKey::StateVar` or `ScrutineeKey::MatchSite`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DiscreteVal {
    Bool(bool),
    Enum(String, String),
    Arm(u16),
}

impl fmt::Display for DiscreteVal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiscreteVal::Bool(b) => write!(f, "{b}"),
            DiscreteVal::Enum(e, v) => write!(f, "{e}.{v}"),
            DiscreteVal::Arm(a) => write!(f, "arm_{a}"),
        }
    }
}

const EPS: f64 = 1e-9;

/// Convex octagon region over `(window.width, window.height, window.is_print)`:
/// - `w` in `(w_lo, w_hi)` (inclusive or exclusive)
/// - `h` in `(h_lo, h_hi)`
/// - `w - h` in `(wh_diff_lo, wh_diff_hi)` (for orientation comparisons)
/// - `is_print` optionally pinned to `true` or `false`
#[derive(Debug, Clone, PartialEq)]
pub struct ViewportRegion {
    pub w_lo: f64,
    pub w_lo_inc: bool,
    pub w_hi: f64,
    pub w_hi_inc: bool,
    pub h_lo: f64,
    pub h_lo_inc: bool,
    pub h_hi: f64,
    pub h_hi_inc: bool,
    pub wh_diff_lo: f64,
    pub wh_diff_lo_inc: bool,
    pub wh_diff_hi: f64,
    pub wh_diff_hi_inc: bool,
    pub is_print: Option<bool>,
}

impl ViewportRegion {
    pub fn full(min_w: f64, min_h: f64) -> Self {
        Self {
            w_lo: min_w.max(0.0),
            w_lo_inc: true,
            w_hi: f64::INFINITY,
            w_hi_inc: false,
            h_lo: min_h.max(0.0),
            h_lo_inc: true,
            h_hi: f64::INFINITY,
            h_hi_inc: false,
            wh_diff_lo: f64::NEG_INFINITY,
            wh_diff_lo_inc: false,
            wh_diff_hi: f64::INFINITY,
            wh_diff_hi_inc: false,
            is_print: None,
        }
    }

    pub fn unbounded() -> Self {
        Self::full(0.0, 0.0)
    }

    /// Exact emptiness check for octagon constraints `(w, h, w - h)` and `is_print`.
    pub fn is_empty(&self) -> bool {
        if interval_empty(self.w_lo, self.w_lo_inc, self.w_hi, self.w_hi_inc) {
            return true;
        }
        if interval_empty(self.h_lo, self.h_lo_inc, self.h_hi, self.h_hi_inc) {
            return true;
        }
        if interval_empty(
            self.wh_diff_lo,
            self.wh_diff_lo_inc,
            self.wh_diff_hi,
            self.wh_diff_hi_inc,
        ) {
            return true;
        }
        // Tightest bounds on (w - h) implied by the [w_lo, w_hi] x [h_lo, h_hi] box:
        let box_diff_lo = if self.h_hi.is_infinite() {
            f64::NEG_INFINITY
        } else {
            self.w_lo - self.h_hi
        };
        let box_diff_lo_inc = !self.h_hi.is_infinite() && self.w_lo_inc && self.h_hi_inc;

        let box_diff_hi = if self.w_hi.is_infinite() {
            f64::INFINITY
        } else {
            self.w_hi - self.h_lo
        };
        let box_diff_hi_inc = !self.w_hi.is_infinite() && self.w_hi_inc && self.h_lo_inc;

        let (eff_lo, eff_lo_inc) = max_lower(
            self.wh_diff_lo,
            self.wh_diff_lo_inc,
            box_diff_lo,
            box_diff_lo_inc,
        );
        let (eff_hi, eff_hi_inc) = min_upper(
            self.wh_diff_hi,
            self.wh_diff_hi_inc,
            box_diff_hi,
            box_diff_hi_inc,
        );
        interval_empty(eff_lo, eff_lo_inc, eff_hi, eff_hi_inc)
    }

    pub fn intersect(&self, other: &Self) -> Option<Self> {
        let is_print = match (self.is_print, other.is_print) {
            (Some(a), Some(b)) if a != b => return None,
            (Some(a), _) | (_, Some(a)) => Some(a),
            (None, None) => None,
        };
        let (w_lo, w_lo_inc) = max_lower(self.w_lo, self.w_lo_inc, other.w_lo, other.w_lo_inc);
        let (w_hi, w_hi_inc) = min_upper(self.w_hi, self.w_hi_inc, other.w_hi, other.w_hi_inc);
        let (h_lo, h_lo_inc) = max_lower(self.h_lo, self.h_lo_inc, other.h_lo, other.h_lo_inc);
        let (h_hi, h_hi_inc) = min_upper(self.h_hi, self.h_hi_inc, other.h_hi, other.h_hi_inc);
        let (wh_diff_lo, wh_diff_lo_inc) = max_lower(
            self.wh_diff_lo,
            self.wh_diff_lo_inc,
            other.wh_diff_lo,
            other.wh_diff_lo_inc,
        );
        let (wh_diff_hi, wh_diff_hi_inc) = min_upper(
            self.wh_diff_hi,
            self.wh_diff_hi_inc,
            other.wh_diff_hi,
            other.wh_diff_hi_inc,
        );
        let region = Self {
            w_lo,
            w_lo_inc,
            w_hi,
            w_hi_inc,
            h_lo,
            h_lo_inc,
            h_hi,
            h_hi_inc,
            wh_diff_lo,
            wh_diff_lo_inc,
            wh_diff_hi,
            wh_diff_hi_inc,
            is_print,
        };
        if region.is_empty() {
            None
        } else {
            Some(region)
        }
    }

    /// Tests whether a concrete runtime `(w, h, is_print)` falls in this region.
    pub fn contains(&self, w: f64, h: f64, is_print: bool) -> bool {
        if let Some(p) = self.is_print {
            if p != is_print {
                return false;
            }
        }
        if !in_interval(w, self.w_lo, self.w_lo_inc, self.w_hi, self.w_hi_inc) {
            return false;
        }
        if !in_interval(h, self.h_lo, self.h_lo_inc, self.h_hi, self.h_hi_inc) {
            return false;
        }
        in_interval(
            w - h,
            self.wh_diff_lo,
            self.wh_diff_lo_inc,
            self.wh_diff_hi,
            self.wh_diff_hi_inc,
        )
    }

    /// Complement of a single convex region (union of negated atomic half-spaces).
    pub fn complement(&self) -> Vec<Self> {
        let mut out = Vec::new();
        if self.w_lo > 0.0 || !self.w_lo_inc {
            let mut r = Self::unbounded();
            r.w_hi = self.w_lo;
            r.w_hi_inc = !self.w_lo_inc;
            if !r.is_empty() {
                out.push(r);
            }
        }
        if self.w_hi.is_finite() {
            let mut r = Self::unbounded();
            r.w_lo = self.w_hi;
            r.w_lo_inc = !self.w_hi_inc;
            if !r.is_empty() {
                out.push(r);
            }
        }
        if self.h_lo > 0.0 || !self.h_lo_inc {
            let mut r = Self::unbounded();
            r.h_hi = self.h_lo;
            r.h_hi_inc = !self.h_lo_inc;
            if !r.is_empty() {
                out.push(r);
            }
        }
        if self.h_hi.is_finite() {
            let mut r = Self::unbounded();
            r.h_lo = self.h_hi;
            r.h_lo_inc = !self.h_hi_inc;
            if !r.is_empty() {
                out.push(r);
            }
        }
        if self.wh_diff_lo.is_finite() {
            let mut r = Self::unbounded();
            r.wh_diff_hi = self.wh_diff_lo;
            r.wh_diff_hi_inc = !self.wh_diff_lo_inc;
            if !r.is_empty() {
                out.push(r);
            }
        }
        if self.wh_diff_hi.is_finite() {
            let mut r = Self::unbounded();
            r.wh_diff_lo = self.wh_diff_hi;
            r.wh_diff_lo_inc = !self.wh_diff_hi_inc;
            if !r.is_empty() {
                out.push(r);
            }
        }
        if let Some(p) = self.is_print {
            let mut r = Self::unbounded();
            r.is_print = Some(!p);
            out.push(r);
        }
        out
    }

    /// Quantized hash key for memoizing projected viewport constraints inside `check_and_schedule_scc`.
    pub fn canonical_bits(&self) -> ViewportRegionKey {
        ViewportRegionKey {
            w_lo: self.w_lo.to_bits(),
            w_lo_inc: self.w_lo_inc,
            w_hi: self.w_hi.to_bits(),
            w_hi_inc: self.w_hi_inc,
            h_lo: self.h_lo.to_bits(),
            h_lo_inc: self.h_lo_inc,
            h_hi: self.h_hi.to_bits(),
            h_hi_inc: self.h_hi_inc,
            wh_diff_lo: self.wh_diff_lo.to_bits(),
            wh_diff_lo_inc: self.wh_diff_lo_inc,
            wh_diff_hi: self.wh_diff_hi.to_bits(),
            wh_diff_hi_inc: self.wh_diff_hi_inc,
            is_print: self.is_print,
        }
    }
}

/// Canonical, hashable, totally ordered key for a `ViewportRegion`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ViewportRegionKey {
    pub w_lo: u64,
    pub w_lo_inc: bool,
    pub w_hi: u64,
    pub w_hi_inc: bool,
    pub h_lo: u64,
    pub h_lo_inc: bool,
    pub h_hi: u64,
    pub h_hi_inc: bool,
    pub wh_diff_lo: u64,
    pub wh_diff_lo_inc: bool,
    pub wh_diff_hi: u64,
    pub wh_diff_hi_inc: bool,
    pub is_print: Option<bool>,
}

fn interval_empty(lo: f64, lo_inc: bool, hi: f64, hi_inc: bool) -> bool {
    if lo > hi + EPS {
        return true;
    }
    if (lo - hi).abs() <= EPS && !(lo_inc && hi_inc) {
        return true;
    }
    false
}

fn in_interval(val: f64, lo: f64, lo_inc: bool, hi: f64, hi_inc: bool) -> bool {
    let lo_ok = if lo_inc { val >= lo - EPS } else { val > lo + EPS };
    let hi_ok = if hi_inc { val <= hi + EPS } else { val < hi - EPS };
    lo_ok && hi_ok
}

fn max_lower(a: f64, a_inc: bool, b: f64, b_inc: bool) -> (f64, bool) {
    if a > b + EPS {
        (a, a_inc)
    } else if b > a + EPS {
        (b, b_inc)
    } else {
        (a.max(b), a_inc && b_inc)
    }
}

fn min_upper(a: f64, a_inc: bool, b: f64, b_inc: bool) -> (f64, bool) {
    if a < b - EPS {
        (a, a_inc)
    } else if b < a - EPS {
        (b, b_inc)
    } else {
        (a.min(b), a_inc && b_inc)
    }
}

/// Finite union of convex `ViewportRegion`s.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ViewportDomain {
    pub regions: Vec<ViewportRegion>,
}

impl ViewportDomain {
    pub fn empty() -> Self {
        Self {
            regions: Vec::new(),
        }
    }

    pub fn full(min_w: f64, min_h: f64) -> Self {
        Self {
            regions: vec![ViewportRegion::full(min_w, min_h)],
        }
    }

    pub fn single(r: ViewportRegion) -> Self {
        if r.is_empty() {
            Self::empty()
        } else {
            Self { regions: vec![r] }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    pub fn union(&self, other: &Self) -> Self {
        let mut regions = self.regions.clone();
        for r in &other.regions {
            if !r.is_empty() && !regions.contains(r) {
                regions.push(r.clone());
            }
        }
        Self { regions }
    }

    pub fn intersect(&self, other: &Self) -> Self {
        let mut regions = Vec::new();
        for a in &self.regions {
            for b in &other.regions {
                if let Some(inter) = a.intersect(b) {
                    if !regions.contains(&inter) {
                        regions.push(inter);
                    }
                }
            }
        }
        Self { regions }
    }

    pub fn complement(&self) -> Self {
        let mut acc = Self::single(ViewportRegion::unbounded());
        for r in &self.regions {
            let comp_r = Self {
                regions: r.complement(),
            };
            acc = acc.intersect(&comp_r);
            if acc.is_empty() {
                break;
            }
        }
        acc
    }

    pub fn difference(&self, other: &Self) -> Self {
        if other.is_empty() {
            return self.clone();
        }
        self.intersect(&other.complement())
    }

    /// Returns `true` if `self` is a subset of `other` (i.e. `self \ other == empty`).
    pub fn is_subset_of(&self, other: &Self) -> bool {
        self.difference(other).is_empty()
    }

    pub fn contains(&self, w: f64, h: f64, is_print: bool) -> bool {
        self.regions.iter().any(|r| r.contains(w, h, is_print))
    }

    /// Bounding width interval `[min_w, max_w]` across all regions (used by `verify.rs`).
    pub fn width_bounds(&self) -> Option<(f64, bool, f64, bool)> {
        let first = self.regions.first()?;
        let mut lo = first.w_lo;
        let mut lo_inc = first.w_lo_inc;
        let mut hi = first.w_hi;
        let mut hi_inc = first.w_hi_inc;
        for r in &self.regions[1..] {
            if r.w_lo < lo - EPS {
                lo = r.w_lo;
                lo_inc = r.w_lo_inc;
            } else if (r.w_lo - lo).abs() <= EPS {
                lo_inc = lo_inc || r.w_lo_inc;
            }
            if r.w_hi > hi + EPS {
                hi = r.w_hi;
                hi_inc = r.w_hi_inc;
            } else if (r.w_hi - hi).abs() <= EPS {
                hi_inc = hi_inc || r.w_hi_inc;
            }
        }
        Some((lo, lo_inc, hi, hi_inc))
    }

    /// Bounding height interval `[min_h, max_h]` across all regions (used by `verify.rs`).
    pub fn height_bounds(&self) -> Option<(f64, bool, f64, bool)> {
        let first = self.regions.first()?;
        let mut lo = first.h_lo;
        let mut lo_inc = first.h_lo_inc;
        let mut hi = first.h_hi;
        let mut hi_inc = first.h_hi_inc;
        for r in &self.regions[1..] {
            if r.h_lo < lo - EPS {
                lo = r.h_lo;
                lo_inc = r.h_lo_inc;
            } else if (r.h_lo - lo).abs() <= EPS {
                lo_inc = lo_inc || r.h_lo_inc;
            }
            if r.h_hi > hi + EPS {
                hi = r.h_hi;
                hi_inc = r.h_hi_inc;
            } else if (r.h_hi - hi).abs() <= EPS {
                hi_inc = hi_inc || r.h_hi_inc;
            }
        }
        Some((lo, lo_inc, hi, hi_inc))
    }

    pub fn canonical_bits(&self) -> Vec<ViewportRegionKey> {
        let mut bits: Vec<_> = self.regions.iter().map(|r| r.canonical_bits()).collect();
        bits.sort();
        bits
    }
}

impl fmt::Display for ViewportDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.regions.is_empty() {
            return write!(f, "∅");
        }
        for (i, r) in self.regions.iter().enumerate() {
            if i > 0 {
                write!(f, " ∪ ")?;
            }
            let w_l = if r.w_lo_inc { "[" } else { "(" };
            let w_r = if r.w_hi_inc { "]" } else { ")" };
            let w_hi = if r.w_hi.is_infinite() {
                "∞".to_string()
            } else {
                format!("{}px", r.w_hi)
            };
            write!(f, "w ∈ {}{}px, {}{}", w_l, r.w_lo, w_hi, w_r)?;
            if r.h_lo > 0.0 || r.h_hi.is_finite() {
                let h_l = if r.h_lo_inc { "[" } else { "(" };
                let h_r = if r.h_hi_inc { "]" } else { ")" };
                let h_hi = if r.h_hi.is_infinite() {
                    "∞".to_string()
                } else {
                    format!("{}px", r.h_hi)
                };
                write!(f, ", h ∈ {}{}px, {}{}", h_l, r.h_lo, h_hi, h_r)?;
            }
            if let Some(p) = r.is_print {
                write!(f, ", is_print = {p}")?;
            }
        }
        Ok(())
    }
}

/// Extracts a `ViewportDomain` from a statically analyzable boolean guard expression over
/// `window.width`, `window.height`, and `window.is_print`.
/// Returns `None` if the expression references non-viewport variables or non-analyzable operations.
pub fn extract_viewport_domain_from_guard(expr: &Expr, default_dpi: f64) -> Option<ViewportDomain> {
    match expr {
        Expr::Paren(inner, _) => extract_viewport_domain_from_guard(inner, default_dpi),
        Expr::Literal(Literal::Bool(true, _)) => Some(ViewportDomain::single(ViewportRegion::unbounded())),
        Expr::Literal(Literal::Bool(false, _)) => Some(ViewportDomain::empty()),
        Expr::MemberAccess(m) => {
            if is_window_member(m, "is_print") {
                let mut r = ViewportRegion::unbounded();
                r.is_print = Some(true);
                Some(ViewportDomain::single(r))
            } else {
                None
            }
        }
        Expr::Unary(u) if u.op == UnaryOp::Not => {
            let inner = extract_viewport_domain_from_guard(&u.operand, default_dpi)?;
            Some(inner.complement())
        }
        Expr::Binary(b) => match b.op {
            BinaryOp::And => {
                let l = extract_viewport_domain_from_guard(&b.left, default_dpi)?;
                let r = extract_viewport_domain_from_guard(&b.right, default_dpi)?;
                Some(l.intersect(&r))
            }
            BinaryOp::Or => {
                let l = extract_viewport_domain_from_guard(&b.left, default_dpi)?;
                let r = extract_viewport_domain_from_guard(&b.right, default_dpi)?;
                Some(l.union(&r))
            }
            BinaryOp::Eq | BinaryOp::Ne => {
                // `window.is_print == true/false` or `window.width == 600px`
                if let (Some(is_p), Some(bv)) = (is_window_is_print(&b.left), const_bool(&b.right))
                {
                    let _ = is_p;
                    let target = if b.op == BinaryOp::Eq { bv } else { !bv };
                    let mut r = ViewportRegion::unbounded();
                    r.is_print = Some(target);
                    return Some(ViewportDomain::single(r));
                }
                if let (Some(bv), Some(is_p)) = (const_bool(&b.left), is_window_is_print(&b.right))
                {
                    let _ = is_p;
                    let target = if b.op == BinaryOp::Eq { bv } else { !bv };
                    let mut r = ViewportRegion::unbounded();
                    r.is_print = Some(target);
                    return Some(ViewportDomain::single(r));
                }
                extract_numeric_comparison(&b.left, b.op, &b.right, default_dpi)
            }
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                extract_numeric_comparison(&b.left, b.op, &b.right, default_dpi)
            }
            _ => None,
        },
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
enum WindowAxis {
    Width,
    Height,
}

fn is_window_member(m: &crate::ast::MemberAccessExpr, port: &str) -> bool {
    if m.member.as_str() != port {
        return false;
    }
    matches!(
        m.target.as_ref(),
        Expr::Ident(id) if id.node_id() == Some(NodeId::WINDOW) || id.as_str() == "window"
    )
}

fn is_window_is_print(expr: &Expr) -> Option<()> {
    match expr {
        Expr::Paren(inner, _) => is_window_is_print(inner),
        Expr::MemberAccess(m) if is_window_member(m, "is_print") => Some(()),
        _ => None,
    }
}

fn window_axis(expr: &Expr) -> Option<WindowAxis> {
    match expr {
        Expr::Paren(inner, _) => window_axis(inner),
        Expr::MemberAccess(m) if is_window_member(m, "width") => Some(WindowAxis::Width),
        Expr::MemberAccess(m) if is_window_member(m, "height") => Some(WindowAxis::Height),
        _ => None,
    }
}

fn const_bool(expr: &Expr) -> Option<bool> {
    match expr {
        Expr::Paren(inner, _) => const_bool(inner),
        Expr::Literal(Literal::Bool(b, _)) => Some(*b),
        _ => None,
    }
}

pub fn eval_const_distance_px(expr: &Expr, default_dpi: f64) -> Option<f64> {
    match expr {
        Expr::Paren(inner, _) => eval_const_distance_px(inner, default_dpi),
        Expr::Literal(Literal::Distance(v, u, _)) => {
            if let Some(pts) = u.points_per_unit() {
                Some(*v * pts * (default_dpi / 72.0))
            } else if *u == DistanceUnit::Px {
                Some(*v)
            } else {
                None
            }
        }
        Expr::Literal(Literal::Integer(0, _)) => Some(0.0),
        Expr::Unary(u) if u.op == UnaryOp::Neg => {
            eval_const_distance_px(&u.operand, default_dpi).map(|v| -v)
        }
        Expr::Binary(b) => match b.op {
            BinaryOp::Add => Some(
                eval_const_distance_px(&b.left, default_dpi)?
                    + eval_const_distance_px(&b.right, default_dpi)?,
            ),
            BinaryOp::Sub => Some(
                eval_const_distance_px(&b.left, default_dpi)?
                    - eval_const_distance_px(&b.right, default_dpi)?,
            ),
            _ => None,
        },
        _ => None,
    }
}

fn flip_cmp(op: BinaryOp) -> BinaryOp {
    match op {
        BinaryOp::Lt => BinaryOp::Gt,
        BinaryOp::Le => BinaryOp::Ge,
        BinaryOp::Gt => BinaryOp::Lt,
        BinaryOp::Ge => BinaryOp::Le,
        other => other,
    }
}

fn extract_numeric_comparison(
    left: &Expr,
    op: BinaryOp,
    right: &Expr,
    default_dpi: f64,
) -> Option<ViewportDomain> {
    // Axis vs Constant
    if let (Some(axis), Some(val)) = (window_axis(left), eval_const_distance_px(right, default_dpi))
    {
        return Some(axis_cmp_domain(axis, op, val));
    }
    if let (Some(val), Some(axis)) = (eval_const_distance_px(left, default_dpi), window_axis(right))
    {
        return Some(axis_cmp_domain(axis, flip_cmp(op), val));
    }
    // Width vs Height (orientation)
    if let (Some(a1), Some(a2)) = (window_axis(left), window_axis(right)) {
        let effective_op = match (a1, a2) {
            (WindowAxis::Width, WindowAxis::Height) => op,
            (WindowAxis::Height, WindowAxis::Width) => flip_cmp(op),
            _ => {
                // w op w or h op h
                let always = matches!(op, BinaryOp::Eq | BinaryOp::Le | BinaryOp::Ge);
                return Some(if always {
                    ViewportDomain::single(ViewportRegion::unbounded())
                } else {
                    ViewportDomain::empty()
                });
            }
        };
        return Some(orientation_cmp_domain(effective_op));
    }
    None
}

fn axis_cmp_domain(axis: WindowAxis, op: BinaryOp, val: f64) -> ViewportDomain {
    if op == BinaryOp::Ne {
        return axis_cmp_domain(axis, BinaryOp::Lt, val)
            .union(&axis_cmp_domain(axis, BinaryOp::Gt, val));
    }
    let mut r = ViewportRegion::unbounded();
    match (axis, op) {
        (WindowAxis::Width, BinaryOp::Lt) => {
            r.w_hi = val;
            r.w_hi_inc = false;
        }
        (WindowAxis::Width, BinaryOp::Le) => {
            r.w_hi = val;
            r.w_hi_inc = true;
        }
        (WindowAxis::Width, BinaryOp::Gt) => {
            r.w_lo = val;
            r.w_lo_inc = false;
        }
        (WindowAxis::Width, BinaryOp::Ge) => {
            r.w_lo = val;
            r.w_lo_inc = true;
        }
        (WindowAxis::Width, BinaryOp::Eq) => {
            r.w_lo = val;
            r.w_lo_inc = true;
            r.w_hi = val;
            r.w_hi_inc = true;
        }
        (WindowAxis::Height, BinaryOp::Lt) => {
            r.h_hi = val;
            r.h_hi_inc = false;
        }
        (WindowAxis::Height, BinaryOp::Le) => {
            r.h_hi = val;
            r.h_hi_inc = true;
        }
        (WindowAxis::Height, BinaryOp::Gt) => {
            r.h_lo = val;
            r.h_lo_inc = false;
        }
        (WindowAxis::Height, BinaryOp::Ge) => {
            r.h_lo = val;
            r.h_lo_inc = true;
        }
        (WindowAxis::Height, BinaryOp::Eq) => {
            r.h_lo = val;
            r.h_lo_inc = true;
            r.h_hi = val;
            r.h_hi_inc = true;
        }
        _ => {}
    }
    ViewportDomain::single(r)
}

fn orientation_cmp_domain(op: BinaryOp) -> ViewportDomain {
    if op == BinaryOp::Ne {
        return orientation_cmp_domain(BinaryOp::Lt).union(&orientation_cmp_domain(BinaryOp::Gt));
    }
    let mut r = ViewportRegion::unbounded();
    match op {
        BinaryOp::Lt => {
            r.wh_diff_hi = 0.0;
            r.wh_diff_hi_inc = false;
        }
        BinaryOp::Le => {
            r.wh_diff_hi = 0.0;
            r.wh_diff_hi_inc = true;
        }
        BinaryOp::Gt => {
            r.wh_diff_lo = 0.0;
            r.wh_diff_lo_inc = false;
        }
        BinaryOp::Ge => {
            r.wh_diff_lo = 0.0;
            r.wh_diff_lo_inc = true;
        }
        BinaryOp::Eq => {
            r.wh_diff_lo = 0.0;
            r.wh_diff_lo_inc = true;
            r.wh_diff_hi = 0.0;
            r.wh_diff_hi_inc = true;
        }
        _ => {}
    }
    ViewportDomain::single(r)
}

/// Extracts per-variant viewport domains from a defining expression (e.g. a lowered `match { ... }`
/// ternary chain assigning `Enum.Variant` or `Boolean` literals based on viewport guards).
pub fn extract_variant_viewport_domains(
    expr: &Expr,
    base_domain: &ViewportDomain,
    default_dpi: f64,
) -> Option<Vec<(DiscreteVal, ViewportDomain)>> {
    let mut map: Vec<(DiscreteVal, ViewportDomain)> = Vec::new();
    collect_variant_domains_rec(expr, base_domain, default_dpi, &mut map)?;
    Some(map)
}

fn add_variant_domain(
    out: &mut Vec<(DiscreteVal, ViewportDomain)>,
    val: DiscreteVal,
    dom: ViewportDomain,
) {
    if dom.is_empty() {
        return;
    }
    if let Some((_, existing)) = out.iter_mut().find(|(v, _)| *v == val) {
        *existing = existing.union(&dom);
    } else {
        out.push((val, dom));
    }
}

fn collect_variant_domains_rec(
    expr: &Expr,
    active: &ViewportDomain,
    default_dpi: f64,
    out: &mut Vec<(DiscreteVal, ViewportDomain)>,
) -> Option<()> {
    if active.is_empty() {
        return Some(());
    }
    match expr {
        Expr::Paren(inner, _) => collect_variant_domains_rec(inner, active, default_dpi, out),
        Expr::Literal(Literal::Bool(b, _)) => {
            add_variant_domain(out, DiscreteVal::Bool(*b), active.clone());
            Some(())
        }
        Expr::Literal(Literal::Enum(en, var, _)) => {
            add_variant_domain(out, DiscreteVal::Enum(en.clone(), var.clone()), active.clone());
            Some(())
        }
        Expr::Ternary(t) => {
            let cond_dom = extract_viewport_domain_from_guard(&t.condition, default_dpi)?;
            let then_dom = active.intersect(&cond_dom);
            let else_dom = active.difference(&cond_dom);
            collect_variant_domains_rec(&t.then_expr, &then_dom, default_dpi, out)?;
            collect_variant_domains_rec(&t.else_expr, &else_dom, default_dpi, out)?;
            Some(())
        }
        _ => None,
    }
}

/// Metadata for a single reachable arm of a structural `\match` site.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchArmMeta {
    pub arm_id: MatchArmId,
    /// Discrete scrutinee values matched by this arm (if discrete scrutinee).
    pub matched_values: Vec<DiscreteVal>,
    /// Exact effective viewport/print domain of this arm (if viewport/print-derived).
    pub viewport_domain: Option<ViewportDomain>,
    /// Whether this arm was authored with `_`.
    pub is_wildcard: bool,
    /// GuardId for `(enclosing_guard ∧ (site, arm_id))`.
    pub guard_id: GuardId,
    pub span: Span,
}

/// Metadata for a structural `\match` decision site in the expanded document & variable graph.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchSiteMeta {
    pub id: MatchSiteId,
    /// Synthetic slot node owning `__active_arm` (and slot proxy ports).
    pub slot_node: NodeId,
    /// Enclosing guard under which this match site itself is active.
    pub parent_guard: GuardId,
    /// Canonical decision variable controlling this match site.
    pub scrutinee_key: ScrutineeKey,
    /// Finite discrete domain of `scrutinee_key` (when `StateVar` or `MatchSite`).
    pub finite_domain: Vec<DiscreteVal>,
    /// Reachable arms metadata.
    pub arms: Vec<MatchArmMeta>,
    pub span: Span,
}

/// Identifier of an SCC schedule node inside `FactoredSchedule::scc_regions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SccRegionId(pub u32);

/// One step in a factored topological schedule.
#[derive(Debug, Clone, PartialEq)]
pub enum ScheduleStep {
    /// A single variable outside every non-trivial SCC.
    Single(VarIndex),
    /// A non-trivial SCC (or shared sub-SCC) whose internal order depends on local scrutinees.
    SccRegion(SccRegionId),
}

/// Branch selector inside `SccRegionSchedule::Branch`.
#[derive(Debug, Clone, PartialEq)]
pub enum BranchArmKey {
    Discrete(DiscreteVal),
    Viewport(ViewportDomain),
    SiteArm(MatchSiteId, MatchArmId),
}

/// Recursive, memoized schedule DAG mirroring `check_and_schedule_scc`.
#[derive(Debug, Clone, PartialEq)]
pub enum SccRegionSchedule {
    /// Filtered subgraph is acyclic and executes in a single static topological order.
    Leaf(Vec<VarIndex>),
    /// Decision node selecting the matching branch of `scrutinee` at runtime.
    Branch {
        scrutinee: ScrutineeKey,
        scrutinee_var: Option<VarIndex>,
        arms: Vec<(BranchArmKey, Vec<ScheduleStep>)>,
    },
}

/// Condensation-DAG factored topological schedule for a document with structural `\match`es.
#[derive(Debug, Clone, PartialEq)]
pub struct FactoredSchedule {
    pub steps: Vec<ScheduleStep>,
    pub scc_regions: Vec<SccRegionSchedule>,
}
