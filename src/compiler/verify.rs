use crate::ast::{BinaryOp, Expr, Literal, Symbol, UnaryOp};
use crate::compiler::error::CompileError;
use crate::compiler::eval::{eval_expr_with_env, EvalEnv};
use crate::compiler::expanded::{ExpandedDocument, LayoutAssert, NodeId};
use crate::compiler::graph::{
    extract_var_dependencies_for_node, unmangle_component_name, VarId, VarIndex, VariableGraph,
};
use crate::compiler::topo::TopologicalSchedule;
use crate::compiler::value::Value;
use crate::span::Span;
use std::collections::{HashMap, HashSet, VecDeque};
use std::str::FromStr;

const EPS: f64 = 1e-9;
const MAX_PIECEWISE_SEGMENTS: usize = 64;

/// Verification tier controlling how layout `\assert`s are checked during compilation or live DOM commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AssertLevel {
    /// Expansion-time structural asserts only (`children.len == 1`). Zero DAG layout verification overhead.
    Off,
    /// Level 1 (Default): Fast algebraic cone-scoped proofs for geometric assertions; zero extra text shaping.
    #[default]
    Geometric,
    /// Level 2: Level 1 plus concrete DAG evaluation (with text shaping) at extracted domain critical points.
    Critical,
    /// Level 3: Level 2 plus extra sampled viewports (`sample_count` & `extra_viewports`).
    Sample,
}

impl FromStr for AssertLevel {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "off" | "0" => Ok(AssertLevel::Off),
            "geometric" | "geom" | "1" => Ok(AssertLevel::Geometric),
            "critical" | "2" => Ok(AssertLevel::Critical),
            "sample" | "3" => Ok(AssertLevel::Sample),
            _ => Err(format!(
                "Invalid assert level '{}': expected off, geometric, critical, or sample",
                s
            )),
        }
    }
}

/// Parses `--assert-viewports` values formatted as comma-separated `WxH` pairs (e.g. `320x480,1440x900`).
pub fn parse_viewports_flag(spec: &str) -> Result<Vec<(f64, f64)>, String> {
    let mut out = Vec::new();
    for entry in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((w_str, h_str)) = entry.split_once('x').or_else(|| entry.split_once('X')) else {
            return Err(format!(
                "Invalid viewport '{}' (expected WxH, e.g. 320x480)",
                entry
            ));
        };
        let w: f64 = w_str
            .trim()
            .parse()
            .map_err(|_| format!("Invalid viewport width '{}' in '{}'", w_str, entry))?;
        let h: f64 = h_str
            .trim()
            .parse()
            .map_err(|_| format!("Invalid viewport height '{}' in '{}'", h_str, entry))?;
        if !w.is_finite() || !h.is_finite() || w < 0.0 || h < 0.0 {
            return Err(format!(
                "Viewport dimensions must be non-negative finite numbers in '{}'",
                entry
            ));
        }
        out.push((w, h));
    }
    Ok(out)
}

/// Parses shared CLI flags for layout assertion verification (`--assert-level`, `--strict-asserts`,
/// `--assert-samples`, `--assert-viewports`). Returns `Ok(true)` if `flag` was consumed.
pub fn apply_verify_cli_flag(
    flag: &str,
    args: &[String],
    idx: &mut usize,
    opts: &mut VerifyOptions,
) -> Result<bool, String> {
    match flag {
        "--assert-level" => {
            *idx += 1;
            let Some(val) = args.get(*idx) else {
                return Err("Missing value after --assert-level (expected off, geometric, critical, or sample)".to_string());
            };
            opts.level = AssertLevel::from_str(val)?;
            Ok(true)
        }
        "--strict-asserts" => {
            opts.strict_asserts = true;
            Ok(true)
        }
        "--assert-samples" => {
            *idx += 1;
            let Some(val) = args.get(*idx) else {
                return Err("Missing integer count after --assert-samples".to_string());
            };
            opts.sample_count = val
                .parse()
                .map_err(|_| format!("Invalid --assert-samples '{}': expected integer", val))?;
            Ok(true)
        }
        "--assert-viewports" => {
            *idx += 1;
            let Some(val) = args.get(*idx) else {
                return Err("Missing WxH list after --assert-viewports".to_string());
            };
            opts.extra_viewports = parse_viewports_flag(val)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Options governing compile-time and runtime DOM layout assertion verification.
#[derive(Debug, Clone, PartialEq)]
pub struct VerifyOptions {
    pub level: AssertLevel,
    pub strict_asserts: bool,
    pub sample_count: usize,
    pub extra_viewports: Vec<(f64, f64)>,
    pub max_state_combinations: usize,
    pub non_fatal: bool,
}

impl Default for VerifyOptions {
    fn default() -> Self {
        Self {
            level: AssertLevel::Geometric,
            strict_asserts: false,
            sample_count: 5,
            extra_viewports: Vec::new(),
            max_state_combinations: 256,
            non_fatal: false,
        }
    }
}

/// Classification of a non-fatal verification warning surfaced to CLI stderr, DOM, or Inspector Console.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyWarningKind {
    LayoutAssertionViolated,
    UnverifiableNonGeometricAssert,
    UnverifiableStateBound,
    UnreachableStructuralMatchArm,
}

/// A non-fatal warning produced during layout assertion verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyWarning {
    pub kind: VerifyWarningKind,
    pub message: String,
    pub span: Span,
}

impl std::fmt::Display for VerifyWarning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.message, self.span.format_location_suffix())
    }
}

/// Piecewise-affine numeric expression over viewport `(W, H)`:
/// `a_w * W + a_h * H + c + [r_lo, r_hi]`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Affine {
    a_w: f64,
    a_h: f64,
    c: f64,
    r_lo: f64,
    r_hi: f64,
}

impl Affine {
    #[inline]
    fn constant(c: f64) -> Self {
        Self {
            a_w: 0.0,
            a_h: 0.0,
            c,
            r_lo: 0.0,
            r_hi: 0.0,
        }
    }

    #[inline]
    fn win_w() -> Self {
        Self {
            a_w: 1.0,
            a_h: 0.0,
            c: 0.0,
            r_lo: 0.0,
            r_hi: 0.0,
        }
    }

    #[inline]
    fn win_h() -> Self {
        Self {
            a_w: 0.0,
            a_h: 1.0,
            c: 0.0,
            r_lo: 0.0,
            r_hi: 0.0,
        }
    }

    #[inline]
    fn has_remainder(&self) -> bool {
        (self.r_hi - self.r_lo).abs() > EPS
    }

    #[inline]
    fn is_exact_const(&self) -> bool {
        self.a_w.abs() <= EPS && self.a_h.abs() <= EPS && !self.has_remainder()
    }

    #[inline]
    fn add(self, other: Self) -> Self {
        Self {
            a_w: self.a_w + other.a_w,
            a_h: self.a_h + other.a_h,
            c: self.c + other.c,
            r_lo: self.r_lo + other.r_lo,
            r_hi: self.r_hi + other.r_hi,
        }
    }

    #[inline]
    fn sub(self, other: Self) -> Self {
        Self {
            a_w: self.a_w - other.a_w,
            a_h: self.a_h - other.a_h,
            c: self.c - other.c,
            r_lo: self.r_lo - other.r_hi,
            r_hi: self.r_hi - other.r_lo,
        }
    }

    #[inline]
    fn neg(self) -> Self {
        Self {
            a_w: -self.a_w,
            a_h: -self.a_h,
            c: -self.c,
            r_lo: -self.r_hi,
            r_hi: -self.r_lo,
        }
    }

    #[inline]
    fn scale(self, s: f64) -> Self {
        let (r_lo, r_hi) = if s >= 0.0 {
            (self.r_lo * s, self.r_hi * s)
        } else {
            (self.r_hi * s, self.r_lo * s)
        };
        Self {
            a_w: self.a_w * s,
            a_h: self.a_h * s,
            c: self.c * s,
            r_lo,
            r_hi,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum SymVal {
    Numeric(Affine),
    Bool(bool),
    Enum(String, String),
    ConstOther(Value),
    UnboundedState(VarId),
    NonGeometric(String),
}

impl SymVal {
    fn from_const_value(val: &Value) -> Self {
        match val {
            Value::Integer(i) => SymVal::Numeric(Affine::constant(*i as f64)),
            Value::Float(f) => SymVal::Numeric(Affine::constant(*f)),
            Value::Distance(d) | Value::Area(d) => SymVal::Numeric(Affine::constant(*d)),
            Value::Bool(b) => SymVal::Bool(*b),
            Value::Enum { enum_name, variant } => {
                SymVal::Enum(enum_name.clone(), variant.clone())
            }
            other => SymVal::ConstOther(other.clone()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis1D {
    None,
    Width,
    Height,
}

/// 1D interval `(lo, lo_open, hi, hi_open)` along the active axis (`Width` or `Height`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Seg1D {
    lo: f64,
    lo_open: bool,
    hi: f64,
    hi_open: bool,
    w_fix: f64,
    h_fix: f64,
    axis: Axis1D,
}

impl Seg1D {
    fn sample_point(&self) -> (f64, f64) {
        let t = match self.axis {
            Axis1D::None => 0.0,
            Axis1D::Width | Axis1D::Height => {
                if self.hi.is_finite() {
                    0.5 * (self.lo + self.hi)
                } else {
                    self.lo + 100.0
                }
            }
        };
        self.point_at(t)
    }

    fn point_at(&self, t: f64) -> (f64, f64) {
        match self.axis {
            Axis1D::None => (self.w_fix, self.h_fix),
            Axis1D::Width => (t, self.h_fix),
            Axis1D::Height => (self.w_fix, t),
        }
    }

    fn min_max(&self, aff: &Affine) -> (f64, f64, (f64, f64), (f64, f64)) {
        match self.axis {
            Axis1D::None => {
                let v = aff.a_w * self.w_fix + aff.a_h * self.h_fix + aff.c;
                (
                    v + aff.r_lo,
                    v + aff.r_hi,
                    (self.w_fix, self.h_fix),
                    (self.w_fix, self.h_fix),
                )
            }
            Axis1D::Width => {
                self.min_max_1d(aff.a_w, aff.a_h * self.h_fix + aff.c, aff.r_lo, aff.r_hi)
            }
            Axis1D::Height => {
                self.min_max_1d(aff.a_h, aff.a_w * self.w_fix + aff.c, aff.r_lo, aff.r_hi)
            }
        }
    }

    fn min_max_1d(
        &self,
        slope: f64,
        intercept: f64,
        r_lo: f64,
        r_hi: f64,
    ) -> (f64, f64, (f64, f64), (f64, f64)) {
        let (min_lin, t_min) = if slope > EPS {
            (slope * self.lo + intercept, self.lo)
        } else if slope < -EPS {
            if self.hi.is_finite() {
                (slope * self.hi + intercept, self.hi)
            } else {
                (f64::NEG_INFINITY, self.lo.max(1000.0) + 1000.0)
            }
        } else {
            (intercept, self.lo)
        };

        let (max_lin, t_max) = if slope > EPS {
            if self.hi.is_finite() {
                (slope * self.hi + intercept, self.hi)
            } else {
                (f64::INFINITY, self.lo.max(1000.0) + 1000.0)
            }
        } else if slope < -EPS {
            (slope * self.lo + intercept, self.lo)
        } else {
            (intercept, self.lo)
        };

        let min_val = if min_lin.is_finite() {
            min_lin + r_lo
        } else {
            min_lin
        };
        let max_val = if max_lin.is_finite() {
            max_lin + r_hi
        } else {
            max_lin
        };
        (min_val, max_val, self.point_at(t_min), self.point_at(t_max))
    }

    fn linear_1d(&self, aff: &Affine) -> (f64, f64) {
        match self.axis {
            Axis1D::None => (0.0, aff.a_w * self.w_fix + aff.a_h * self.h_fix + aff.c),
            Axis1D::Width => (aff.a_w, aff.a_h * self.h_fix + aff.c),
            Axis1D::Height => (aff.a_h, aff.a_w * self.w_fix + aff.c),
        }
    }

    fn interior_nudged_witness(&self, raw_pt: (f64, f64)) -> Vec<(f64, f64)> {
        let mut pts = vec![raw_pt];
        if self.axis == Axis1D::None {
            return pts;
        }
        let raw_t = if self.axis == Axis1D::Width {
            raw_pt.0
        } else {
            raw_pt.1
        };
        let eps: f64 = 1e-4;
        if (raw_t - self.lo).abs() <= 1e-7 {
            let max_step = if self.hi.is_finite() {
                0.5 * (self.hi - self.lo)
            } else {
                1.0
            };
            let t_in = (self.lo + eps.min(max_step)).min(self.hi);
            pts.push(self.point_at(t_in));
        } else if self.hi.is_finite() && (raw_t - self.hi).abs() <= 1e-7 {
            let max_step = 0.5 * (self.hi - self.lo);
            let t_in = (self.hi - eps.min(max_step)).max(self.lo);
            pts.push(self.point_at(t_in));
        }
        pts.push(self.sample_point());
        pts
    }
}

/// 2D convex polygon over `(W, H)` bounded above by large finite sentinels when an axis is unbounded.
#[derive(Debug, Clone, PartialEq)]
struct Poly2D {
    verts: Vec<(f64, f64)>,
    w_lo: f64,
    w_unbounded: bool,
    w_bound: f64,
    h_lo: f64,
    h_unbounded: bool,
    h_bound: f64,
}

impl Poly2D {
    fn from_bounds(w_lo: f64, w_hi: f64, h_lo: f64, h_hi: f64) -> Self {
        let w_unbounded = w_hi.is_infinite();
        let h_unbounded = h_hi.is_infinite();
        let w_bound = if w_unbounded {
            1.0e6_f64.max(w_lo * 10.0 + 10000.0)
        } else {
            w_hi
        };
        let h_bound = if h_unbounded {
            1.0e6_f64.max(h_lo * 10.0 + 10000.0)
        } else {
            h_hi
        };
        Self {
            verts: vec![
                (w_lo, h_lo),
                (w_bound, h_lo),
                (w_bound, h_bound),
                (w_lo, h_bound),
            ],
            w_lo,
            w_unbounded,
            w_bound,
            h_lo,
            h_unbounded,
            h_bound,
        }
    }

    fn centroid(&self) -> (f64, f64) {
        if self.verts.is_empty() {
            return (self.w_lo, self.h_lo);
        }
        let n = self.verts.len() as f64;
        let (sx, sy) = self
            .verts
            .iter()
            .fold((0.0, 0.0), |acc, &(x, y)| (acc.0 + x, acc.1 + y));
        (sx / n, sy / n)
    }

    fn sample_point(&self) -> (f64, f64) {
        let (cx, cy) = self.centroid();
        (
            if self.w_unbounded {
                cx.min(self.w_lo.max(800.0) + 200.0)
            } else {
                cx
            },
            if self.h_unbounded {
                cy.min(self.h_lo.max(600.0) + 200.0)
            } else {
                cy
            },
        )
    }

    fn area(&self) -> f64 {
        if self.verts.len() < 3 {
            return 0.0;
        }
        let mut s = 0.0;
        for i in 0..self.verts.len() {
            let (x0, y0) = self.verts[i];
            let (x1, y1) = self.verts[(i + 1) % self.verts.len()];
            s += x0 * y1 - x1 * y0;
        }
        0.5 * s.abs()
    }

    fn min_max(&self, aff: &Affine) -> (f64, f64, (f64, f64), (f64, f64)) {
        if self.verts.is_empty() {
            return (0.0, 0.0, (self.w_lo, self.h_lo), (self.w_lo, self.h_lo));
        }
        let mut min_lin = f64::INFINITY;
        let mut max_lin = f64::NEG_INFINITY;
        let mut pt_min = self.verts[0];
        let mut pt_max = self.verts[0];

        for &(x, y) in &self.verts {
            let v = aff.a_w * x + aff.a_h * y + aff.c;
            if v < min_lin {
                min_lin = v;
                pt_min = (x, y);
            }
            if v > max_lin {
                max_lin = v;
                pt_max = (x, y);
            }
            if self.w_unbounded && x >= self.w_bound - 1.0 {
                if aff.a_w < -EPS {
                    min_lin = f64::NEG_INFINITY;
                    pt_min = (x, y);
                } else if aff.a_w > EPS {
                    max_lin = f64::INFINITY;
                    pt_max = (x, y);
                }
            }
            if self.h_unbounded && y >= self.h_bound - 1.0 {
                if aff.a_h < -EPS {
                    min_lin = f64::NEG_INFINITY;
                    pt_min = (x, y);
                } else if aff.a_h > EPS {
                    max_lin = f64::INFINITY;
                    pt_max = (x, y);
                }
            }
        }

        let min_val = if min_lin.is_finite() {
            min_lin + aff.r_lo
        } else {
            min_lin
        };
        let max_val = if max_lin.is_finite() {
            max_lin + aff.r_hi
        } else {
            max_lin
        };
        (min_val, max_val, pt_min, pt_max)
    }

    /// Sutherland–Hodgman half-plane clip keeping `{ (x, y) : sign * (aw*x + ah*y + c) >= 0 }`.
    fn clip_halfspace(&self, aw: f64, ah: f64, c: f64, keep_ge: bool) -> Option<Self> {
        let s = if keep_ge { 1.0 } else { -1.0 };
        let scale = aw.hypot(ah).max(1.0);
        let tol = EPS * scale;

        if aw.abs() <= EPS && ah.abs() <= EPS {
            return if s * c >= -EPS {
                Some(self.clone())
            } else {
                None
            };
        }

        let eval = |p: (f64, f64)| s * (aw * p.0 + ah * p.1 + c);
        let mut clipped: Vec<(f64, f64)> = Vec::with_capacity(self.verts.len() + 2);
        let n = self.verts.len();
        if n < 3 {
            return None;
        }
        for i in 0..n {
            let p = self.verts[i];
            let q = self.verts[(i + 1) % n];
            let dp = eval(p);
            let dq = eval(q);
            let in_p = dp >= -tol;
            let in_q = dq >= -tol;
            if in_p {
                clipped.push(p);
            }
            if in_p != in_q {
                let denom = dp - dq;
                if denom.abs() > 1e-18 {
                    let t = (dp / denom).clamp(0.0, 1.0);
                    clipped.push((p.0 + t * (q.0 - p.0), p.1 + t * (q.1 - p.1)));
                }
            }
        }

        // Deduplicate near-identical consecutive vertices
        let mut dedup: Vec<(f64, f64)> = Vec::with_capacity(clipped.len());
        for pt in clipped {
            if let Some(prev) = dedup.last() {
                if (pt.0 - prev.0).abs() <= 1e-8 && (pt.1 - prev.1).abs() <= 1e-8 {
                    continue;
                }
            }
            dedup.push(pt);
        }
        if dedup.len() >= 2 {
            let first = dedup[0];
            let last = *dedup.last().unwrap();
            if (first.0 - last.0).abs() <= 1e-8 && (first.1 - last.1).abs() <= 1e-8 {
                dedup.pop();
            }
        }
        if dedup.len() < 3 {
            return None;
        }
        let poly = Poly2D {
            verts: dedup,
            ..*self
        };
        if poly.area() < 1e-6 {
            None
        } else {
            Some(poly)
        }
    }

    fn interior_nudged_witness(&self, raw_pt: (f64, f64)) -> Vec<(f64, f64)> {
        let clamped_raw = (
            if self.w_unbounded && raw_pt.0 >= self.w_bound - 1.0 {
                self.w_lo.max(2000.0)
            } else {
                raw_pt.0.max(self.w_lo)
            },
            if self.h_unbounded && raw_pt.1 >= self.h_bound - 1.0 {
                self.h_lo.max(2000.0)
            } else {
                raw_pt.1.max(self.h_lo)
            },
        );
        let cen = self.sample_point();
        vec![
            clamped_raw,
            (
                clamped_raw.0 + 1e-3 * (cen.0 - clamped_raw.0),
                clamped_raw.1 + 1e-3 * (cen.1 - clamped_raw.1),
            ),
            (
                clamped_raw.0 + 1e-2 * (cen.0 - clamped_raw.0),
                clamped_raw.1 + 1e-2 * (cen.1 - clamped_raw.1),
            ),
            cen,
        ]
    }
}

fn intersect_poly2d(a: &Poly2D, b: &Poly2D) -> Option<Poly2D> {
    if a == b {
        return Some(a.clone());
    }
    let mut curr = a.clone();
    let n = b.verts.len();
    for i in 0..n {
        let p = b.verts[i];
        let q = b.verts[(i + 1) % n];
        let aw = -(q.1 - p.1);
        let ah = q.0 - p.0;
        let c = -(aw * p.0 + ah * p.1);
        curr = curr.clip_halfspace(aw, ah, c, true)?;
    }
    Some(curr)
}

#[derive(Debug, Clone, PartialEq)]
enum DomainRegion {
    Seg(Seg1D),
    Poly(Poly2D),
}

impl DomainRegion {
    fn min_max(&self, aff: &Affine) -> (f64, f64, (f64, f64), (f64, f64)) {
        match self {
            DomainRegion::Seg(s) => s.min_max(aff),
            DomainRegion::Poly(p) => p.min_max(aff),
        }
    }

    fn witness_candidates(&self) -> Vec<(f64, f64)> {
        match self {
            DomainRegion::Seg(s) => vec![
                s.point_at(s.lo),
                if s.hi.is_finite() {
                    s.point_at(s.hi)
                } else {
                    s.point_at(s.lo.max(1000.0) + 1000.0)
                },
                s.sample_point(),
            ],
            DomainRegion::Poly(p) => {
                let mut out = p.verts.clone();
                out.push(p.sample_point());
                out
            }
        }
    }

    fn interior_nudged_witness(&self, raw_pt: (f64, f64)) -> Vec<(f64, f64)> {
        match self {
            DomainRegion::Seg(s) => s.interior_nudged_witness(raw_pt),
            DomainRegion::Poly(p) => p.interior_nudged_witness(raw_pt),
        }
    }
}

#[derive(Debug, Clone)]
struct Piece {
    region: DomainRegion,
    val: SymVal,
}

#[derive(Debug, Clone)]
enum ConeRootKind {
    StaticConst,
    ViewportW,
    ViewportH,
    FiniteState(Vec<Value>),
    UnboundedState,
    VaryingDerived,
}

#[derive(Debug, Clone, Copy)]
struct ViewportRange {
    w_lo: f64,
    w_hi: f64,
    h_lo: f64,
    h_hi: f64,
}

impl ViewportRange {
    fn w_varies(&self) -> bool {
        (self.w_hi - self.w_lo).abs() > EPS
    }

    fn h_varies(&self) -> bool {
        (self.h_hi - self.h_lo).abs() > EPS
    }
}

/// Overlay `EvalEnv` that re-evaluates only `cone` nodes with overridden viewport / state values,
/// falling back to `initial_values` for everything outside the cone.
struct ConeEvalEnv<'a> {
    graph: &'a VariableGraph,
    initial_values: &'a HashMap<VarId, Value>,
    cone_map: &'a HashMap<VarIndex, usize>,
    cone_slots: &'a [Option<Value>],
    self_node: NodeId,
}

impl<'a> EvalEnv for ConeEvalEnv<'a> {
    #[inline]
    fn get_var_sym(&self, node: NodeId, port: Symbol) -> Option<&Value> {
        let resolved_node = if node.is_template_self() {
            self.self_node
        } else {
            node
        };
        if let Some(var_idx) = self.graph.lookup_var_index_sym(resolved_node, port) {
            if let Some(&slot_pos) = self.cone_map.get(&var_idx) {
                if let Some(val) = self.cone_slots.get(slot_pos).and_then(|o| o.as_ref()) {
                    return Some(val);
                }
            }
        }
        self.initial_values
            .get(&VarId::from_symbol(resolved_node, port))
    }

    #[inline]
    fn image_assets(&self) -> Option<&crate::compiler::image::ImageAssetStore> {
        Some(&self.graph.image_assets)
    }

    #[inline]
    fn active_match_arm(&self, site: u32) -> Option<u16> {
        let slot_node = self.graph.match_sites.get(site as usize)?.slot_node;
        self.get_var(slot_node, "__active_arm")
            .and_then(|v| v.as_i64())
            .map(|i| i.max(0) as u16)
    }
}

fn format_value_brief(val: &Value) -> String {
    match val {
        Value::Distance(d) => {
            if (*d - d.round()).abs() < 1e-4 {
                format!("{}px", d.round() as i64)
            } else {
                format!("{d:.2}px")
            }
        }
        Value::Area(a) => format!("{a:.2}px^2"),
        Value::Float(f) => format!("{f:.3}"),
        Value::Integer(i) => format!("{i}"),
        Value::Bool(b) => format!("{b}"),
        Value::String(s) => format!("{s:?}"),
        Value::Enum { enum_name, variant } => format!("{enum_name}.{variant}"),
        other => format!("{other}"),
    }
}

fn format_node_label(expanded: &ExpandedDocument, graph: &VariableGraph, nid: NodeId) -> String {
    if nid.is_window() {
        return "window".to_string();
    }
    if nid.is_page() {
        return "page".to_string();
    }
    if let Some(node) = expanded.get_node(nid) {
        let base = unmangle_component_name(&node.name);
        if let Some(ref vn) = node.var_name {
            return format!("{vn} ({base})");
        }
        return format!("{base}#{}", nid.0);
    }
    if let Some(info) = graph.node_info.get(&nid) {
        return format!("{}#{}", info.name, nid.0);
    }
    nid.canonical_str().to_string()
}

fn compute_upstream_cone(
    la: &LayoutAssert,
    graph: &VariableGraph,
    topo_pos: &[u32],
) -> Vec<VarIndex> {
    let direct_deps = extract_var_dependencies_for_node(&la.condition, la.owner);
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();

    for dep in direct_deps {
        if let Some(idx) = graph.lookup_var_index_sym(dep.node, dep.port) {
            if visited.insert(idx) {
                queue.push_back(idx);
            }
        }
    }

    while let Some(curr) = queue.pop_front() {
        for &up in &graph.upstream_idx[curr.0 as usize] {
            if visited.insert(up) {
                queue.push_back(up);
            }
        }
    }

    let mut cone: Vec<VarIndex> = visited.into_iter().collect();
    cone.sort_unstable_by_key(|idx| topo_pos[idx.0 as usize]);
    cone
}

fn determine_viewport_range(
    expanded: &ExpandedDocument,
    initial_values: &HashMap<VarId, Value>,
    compile_w: f64,
    compile_h: f64,
    is_implicit: bool,
) -> ViewportRange {
    let has_min_w = expanded.window_ports.contains_key("min_width");
    let has_min_h = expanded.window_ports.contains_key("min_height");
    let is_paged = !expanded.page_ports.is_empty() && !has_min_w && !has_min_h;

    let min_w = initial_values
        .get(&VarId::new(NodeId::WINDOW, "min_width"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .max(0.0);
    let min_h = initial_values
        .get(&VarId::new(NodeId::WINDOW, "min_height"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .max(0.0);

    if is_implicit {
        let (w_lo, w_hi) = if has_min_w {
            (min_w, f64::INFINITY)
        } else {
            (compile_w.max(min_w), compile_w.max(min_w))
        };
        let (h_lo, h_hi) = if has_min_h {
            (min_h, f64::INFINITY)
        } else {
            (compile_h.max(min_h), compile_h.max(min_h))
        };
        ViewportRange {
            w_lo,
            w_hi,
            h_lo,
            h_hi,
        }
    } else if is_paged {
        ViewportRange {
            w_lo: compile_w,
            w_hi: compile_w,
            h_lo: compile_h,
            h_hi: compile_h,
        }
    } else {
        ViewportRange {
            w_lo: min_w,
            w_hi: f64::INFINITY,
            h_lo: min_h,
            h_hi: f64::INFINITY,
        }
    }
}

fn state_domain_for_var(
    var_id: VarId,
    expanded: &ExpandedDocument,
    initial_values: &HashMap<VarId, Value>,
) -> Option<ConeRootKind> {
    let is_state = if var_id.node.is_window() {
        expanded
            .window_state_vars
            .get(var_id.port.as_str())
            .map(|opt| opt.as_deref())
    } else {
        expanded
            .get_node(var_id.node)
            .and_then(|n| n.state_vars.get(var_id.port.as_str()).map(|o| o.as_deref()))
    };

    let declared_opt = is_state?;
    let inferred_from_val;
    let ty_name: &str = match declared_opt {
        Some(t) => t,
        None => {
            inferred_from_val = match initial_values.get(&var_id) {
                Some(Value::Bool(_)) => Some("Boolean".to_string()),
                Some(Value::Enum { enum_name, .. }) => Some(enum_name.clone()),
                _ => {
                    if var_id.node.is_window() {
                        expanded
                            .window_port_types
                            .get(var_id.port.as_str())
                            .cloned()
                    } else {
                        expanded
                            .get_node(var_id.node)
                            .and_then(|n| n.port_types.get(var_id.port.as_str()).cloned())
                    }
                }
            };
            inferred_from_val.as_deref().unwrap_or("")
        }
    };

    if ty_name == "Boolean" {
        return Some(ConeRootKind::FiniteState(vec![
            Value::Bool(false),
            Value::Bool(true),
        ]));
    }
    if let Some(enum_def) = expanded.enums.get(ty_name) {
        if !enum_def.variants.is_empty() {
            let vals = enum_def
                .variants
                .iter()
                .map(|v| Value::Enum {
                    enum_name: ty_name.to_string(),
                    variant: v.as_str().to_string(),
                })
                .collect();
            return Some(ConeRootKind::FiniteState(vals));
        }
    }
    Some(ConeRootKind::UnboundedState)
}

fn classify_cone_nodes(
    cone: &[VarIndex],
    cone_pos: &HashMap<VarIndex, usize>,
    vp: ViewportRange,
    expanded: &ExpandedDocument,
    graph: &VariableGraph,
    initial_values: &HashMap<VarId, Value>,
) -> (
    Vec<ConeRootKind>,
    bool,
    bool,
    Vec<(VarIndex, Vec<Value>)>,
    Vec<VarId>,
) {
    let mut kinds = vec![ConeRootKind::StaticConst; cone.len()];
    let mut uses_w = false;
    let mut uses_h = false;
    let mut finite_states: Vec<(VarIndex, Vec<Value>)> = Vec::new();
    let mut unbounded_states: Vec<VarId> = Vec::new();

    for (pos, &var_idx) in cone.iter().enumerate() {
        let var_id = graph.var_nodes[var_idx.0 as usize].id;
        if var_id.node.is_window() && matches!(var_id.port.as_str(), "width" | "right") {
            if vp.w_varies() {
                kinds[pos] = ConeRootKind::ViewportW;
                uses_w = true;
            } else {
                kinds[pos] = ConeRootKind::StaticConst;
            }
            continue;
        }
        if var_id.node.is_window() && matches!(var_id.port.as_str(), "height" | "bottom") {
            if vp.h_varies() {
                kinds[pos] = ConeRootKind::ViewportH;
                uses_h = true;
            } else {
                kinds[pos] = ConeRootKind::StaticConst;
            }
            continue;
        }
        if var_id.node.is_window() && matches!(var_id.port.as_str(), "scroll_x" | "scroll_y") {
            unbounded_states.push(var_id);
            kinds[pos] = ConeRootKind::UnboundedState;
            continue;
        }

        if let Some(state_kind) = state_domain_for_var(var_id, expanded, initial_values) {
            match &state_kind {
                ConeRootKind::FiniteState(vals) => {
                    finite_states.push((var_idx, vals.clone()));
                }
                ConeRootKind::UnboundedState => {
                    unbounded_states.push(var_id);
                }
                _ => {}
            }
            kinds[pos] = state_kind;
            continue;
        }

        let any_upstream_varies = graph.upstream_idx[var_idx.0 as usize]
            .iter()
            .any(|up_idx| {
                cone_pos
                    .get(up_idx)
                    .is_some_and(|&up_pos| !matches!(kinds[up_pos], ConeRootKind::StaticConst))
            });
        if any_upstream_varies {
            kinds[pos] = ConeRootKind::VaryingDerived;
        }
    }

    (kinds, uses_w, uses_h, finite_states, unbounded_states)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_cone_concrete(
    la: &LayoutAssert,
    cone: &[VarIndex],
    cone_pos: &HashMap<VarIndex, usize>,
    vp_pt: (f64, f64),
    vp_range: ViewportRange,
    state_assignment: &[(VarId, Value)],
    graph: &VariableGraph,
    initial_values: &HashMap<VarId, Value>,
) -> Result<(bool, Vec<Option<Value>>), CompileError> {
    let mut slots: Vec<Option<Value>> = vec![None; cone.len()];
    let mut state_map: HashMap<VarId, &Value> = HashMap::with_capacity(state_assignment.len());
    for (vid, val) in state_assignment {
        state_map.insert(*vid, val);
    }

    for (pos, &var_idx) in cone.iter().enumerate() {
        let vnode = &graph.var_nodes[var_idx.0 as usize];
        let vid = vnode.id;
        if vid.node.is_window() && matches!(vid.port.as_str(), "width" | "right") {
            slots[pos] = Some(Value::Distance(vp_pt.0.max(vp_range.w_lo)));
            continue;
        }
        if vid.node.is_window() && matches!(vid.port.as_str(), "height" | "bottom") {
            slots[pos] = Some(Value::Distance(vp_pt.1.max(vp_range.h_lo)));
            continue;
        }
        if let Some(&override_val) = state_map.get(&vid) {
            slots[pos] = Some(override_val.clone());
            continue;
        }
        let val = eval_expr_with_env(
            &vnode.equation,
            &ConeEvalEnv {
                graph,
                initial_values,
                cone_map: cone_pos,
                cone_slots: &slots,
                self_node: vid.node,
            },
        )?;
        slots[pos] = Some(val);
    }

    let cond_val = eval_expr_with_env(
        &la.condition,
        &ConeEvalEnv {
            graph,
            initial_values,
            cone_map: cone_pos,
            cone_slots: &slots,
            self_node: la.owner,
        },
    )?;

    match cond_val.as_truthy() {
        Some(b) => Ok((b, slots)),
        None => Err(CompileError::TypeMismatch {
            expected: "Boolean".to_string(),
            actual: cond_val.type_name().to_string(),
            span: la.condition.span(),
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn format_violation_details(
    expanded: &ExpandedDocument,
    graph: &VariableGraph,
    cone: &[VarIndex],
    vp_pt: (f64, f64),
    vp_range: ViewportRange,
    uses_w: bool,
    uses_h: bool,
    state_assignment: &[(VarId, Value)],
    slots: &[Option<Value>],
    initial_values: &HashMap<VarId, Value>,
) -> String {
    let mut out = String::new();
    out.push_str("\n  = counterexample:");
    if uses_w || !uses_h {
        out.push_str(&format!("\n      window.width  = {:.1}px", vp_pt.0));
        if vp_range.w_lo > 0.0 && (vp_pt.0 - vp_range.w_lo).abs() < 1e-3 {
            out.push_str("  (at \\Window min_width floor)");
        }
    }
    if uses_h {
        out.push_str(&format!("\n      window.height = {:.1}px", vp_pt.1));
        if vp_range.h_lo > 0.0 && (vp_pt.1 - vp_range.h_lo).abs() < 1e-3 {
            out.push_str("  (at \\Window min_height floor)");
        }
    }
    for (vid, val) in state_assignment {
        let label = format_node_label(expanded, graph, vid.node);
        out.push_str(&format!(
            "\n      {}.{} = {}",
            label,
            vid.port,
            format_value_brief(val)
        ));
    }

    let mut trace_lines = Vec::new();
    for (pos, &var_idx) in cone.iter().enumerate() {
        let vid = graph.var_nodes[var_idx.0 as usize].id;
        if vid.node.is_window() {
            continue;
        }
        if matches!(
            vid.port.as_str(),
            "left" | "top" | "right" | "bottom" | "x" | "y"
        ) && !expanded
            .get_node(vid.node)
            .is_some_and(|n| n.authored_ports.contains_key(vid.port.as_str()))
        {
            continue;
        }
        let val_opt = slots[pos].as_ref().or_else(|| initial_values.get(&vid));
        if let Some(val) = val_opt {
            let label = format_node_label(expanded, graph, vid.node);
            trace_lines.push(format!(
                "      {}.{} = {}",
                label,
                vid.port,
                format_value_brief(val)
            ));
        }
    }
    if !trace_lines.is_empty() {
        let len = trace_lines.len();
        let start = len.saturating_sub(8);
        out.push_str("\n  = trace at counterexample:");
        for line in &trace_lines[start..] {
            out.push('\n');
            out.push_str(line);
        }
    }
    out
}

fn split_1d_comparison(seg: Seg1D, diff: Affine, op: BinaryOp) -> Vec<Piece> {
    if diff.has_remainder() {
        let (min_d, max_d, _, _) = seg.min_max(&diff);
        let definitively = match op {
            BinaryOp::Ge => {
                if min_d >= -EPS {
                    Some(true)
                } else if max_d < -EPS {
                    Some(false)
                } else {
                    None
                }
            }
            BinaryOp::Gt => {
                if min_d > EPS {
                    Some(true)
                } else if max_d <= EPS {
                    Some(false)
                } else {
                    None
                }
            }
            BinaryOp::Le => {
                if max_d <= EPS {
                    Some(true)
                } else if min_d > EPS {
                    Some(false)
                } else {
                    None
                }
            }
            BinaryOp::Lt => {
                if max_d < -EPS {
                    Some(true)
                } else if min_d >= -EPS {
                    Some(false)
                } else {
                    None
                }
            }
            BinaryOp::Eq => {
                if min_d > EPS || max_d < -EPS {
                    Some(false)
                } else {
                    None
                }
            }
            BinaryOp::Ne => {
                if min_d > EPS || max_d < -EPS {
                    Some(true)
                } else {
                    None
                }
            }
            _ => None,
        };
        return match definitively {
            Some(b) => vec![Piece {
                region: DomainRegion::Seg(seg),
                val: SymVal::Bool(b),
            }],
            None => vec![Piece {
                region: DomainRegion::Seg(seg),
                val: SymVal::NonGeometric(
                    "comparison depends on bounded numeric state range".to_string(),
                ),
            }],
        };
    }

    let (slope, intercept) = seg.linear_1d(&diff);
    if slope.abs() <= EPS || seg.axis == Axis1D::None || (seg.lo - seg.hi).abs() <= EPS {
        let val_at = if slope.abs() <= EPS {
            intercept
        } else {
            slope * seg.lo + intercept
        };
        let res = match op {
            BinaryOp::Ge => val_at >= -EPS,
            BinaryOp::Gt => val_at > EPS,
            BinaryOp::Le => val_at <= EPS,
            BinaryOp::Lt => val_at < -EPS,
            BinaryOp::Eq => val_at.abs() <= EPS,
            BinaryOp::Ne => val_at.abs() > EPS,
            _ => unreachable!(),
        };
        return vec![Piece {
            region: DomainRegion::Seg(seg),
            val: SymVal::Bool(res),
        }];
    }

    let cross = -intercept / slope;
    if cross <= seg.lo + EPS || cross >= seg.hi - EPS {
        let t_sample = if seg.hi.is_finite() {
            0.5 * (seg.lo + seg.hi)
        } else {
            seg.lo + 1.0
        };
        let val_s = slope * t_sample + intercept;
        let res = match op {
            BinaryOp::Ge | BinaryOp::Gt => val_s > 0.0,
            BinaryOp::Le | BinaryOp::Lt => val_s < 0.0,
            BinaryOp::Eq => false,
            BinaryOp::Ne => true,
            _ => unreachable!(),
        };
        if matches!(op, BinaryOp::Eq | BinaryOp::Ne)
            && ((cross - seg.lo).abs() <= EPS && !seg.lo_open)
        {
            let res_pt = matches!(op, BinaryOp::Eq);
            return vec![
                Piece {
                    region: DomainRegion::Seg(Seg1D {
                        lo: seg.lo,
                        lo_open: false,
                        hi: seg.lo,
                        hi_open: false,
                        ..seg
                    }),
                    val: SymVal::Bool(res_pt),
                },
                Piece {
                    region: DomainRegion::Seg(Seg1D {
                        lo_open: true,
                        ..seg
                    }),
                    val: SymVal::Bool(!res_pt),
                },
            ];
        }
        return vec![Piece {
            region: DomainRegion::Seg(seg),
            val: SymVal::Bool(res),
        }];
    }

    let left_pos = slope < 0.0;
    match op {
        BinaryOp::Gt | BinaryOp::Ge => {
            let open_on_true = matches!(op, BinaryOp::Gt);
            let s1 = Seg1D {
                lo: seg.lo,
                lo_open: seg.lo_open,
                hi: cross,
                hi_open: if left_pos { open_on_true } else { !open_on_true },
                ..seg
            };
            let s2 = Seg1D {
                lo: cross,
                lo_open: if left_pos { !open_on_true } else { open_on_true },
                hi: seg.hi,
                hi_open: seg.hi_open,
                ..seg
            };
            vec![
                Piece {
                    region: DomainRegion::Seg(s1),
                    val: SymVal::Bool(left_pos),
                },
                Piece {
                    region: DomainRegion::Seg(s2),
                    val: SymVal::Bool(!left_pos),
                },
            ]
        }
        BinaryOp::Lt | BinaryOp::Le => {
            let open_on_true = matches!(op, BinaryOp::Lt);
            let left_lt = !left_pos;
            let s1 = Seg1D {
                lo: seg.lo,
                lo_open: seg.lo_open,
                hi: cross,
                hi_open: if left_lt { open_on_true } else { !open_on_true },
                ..seg
            };
            let s2 = Seg1D {
                lo: cross,
                lo_open: if left_lt { !open_on_true } else { open_on_true },
                hi: seg.hi,
                hi_open: seg.hi_open,
                ..seg
            };
            vec![
                Piece {
                    region: DomainRegion::Seg(s1),
                    val: SymVal::Bool(left_lt),
                },
                Piece {
                    region: DomainRegion::Seg(s2),
                    val: SymVal::Bool(!left_lt),
                },
            ]
        }
        BinaryOp::Eq | BinaryOp::Ne => {
            let eq_on_pt = matches!(op, BinaryOp::Eq);
            vec![
                Piece {
                    region: DomainRegion::Seg(Seg1D {
                        lo: seg.lo,
                        lo_open: seg.lo_open,
                        hi: cross,
                        hi_open: true,
                        ..seg
                    }),
                    val: SymVal::Bool(!eq_on_pt),
                },
                Piece {
                    region: DomainRegion::Seg(Seg1D {
                        lo: cross,
                        lo_open: false,
                        hi: cross,
                        hi_open: false,
                        ..seg
                    }),
                    val: SymVal::Bool(eq_on_pt),
                },
                Piece {
                    region: DomainRegion::Seg(Seg1D {
                        lo: cross,
                        lo_open: true,
                        hi: seg.hi,
                        hi_open: seg.hi_open,
                        ..seg
                    }),
                    val: SymVal::Bool(!eq_on_pt),
                },
            ]
        }
        _ => unreachable!(),
    }
}

fn split_2d_comparison(poly: &Poly2D, diff: Affine, op: BinaryOp) -> Vec<Piece> {
    let (min_d, max_d, _, _) = poly.min_max(&diff);

    if diff.has_remainder() {
        let definitively = match op {
            BinaryOp::Ge => {
                if min_d >= -EPS {
                    Some(true)
                } else if max_d < -EPS {
                    Some(false)
                } else {
                    None
                }
            }
            BinaryOp::Gt => {
                if min_d > EPS {
                    Some(true)
                } else if max_d <= EPS {
                    Some(false)
                } else {
                    None
                }
            }
            BinaryOp::Le => {
                if max_d <= EPS {
                    Some(true)
                } else if min_d > EPS {
                    Some(false)
                } else {
                    None
                }
            }
            BinaryOp::Lt => {
                if max_d < -EPS {
                    Some(true)
                } else if min_d >= -EPS {
                    Some(false)
                } else {
                    None
                }
            }
            BinaryOp::Eq => {
                if min_d > EPS || max_d < -EPS {
                    Some(false)
                } else {
                    None
                }
            }
            BinaryOp::Ne => {
                if min_d > EPS || max_d < -EPS {
                    Some(true)
                } else {
                    None
                }
            }
            _ => None,
        };
        return match definitively {
            Some(b) => vec![Piece {
                region: DomainRegion::Poly(poly.clone()),
                val: SymVal::Bool(b),
            }],
            None => vec![Piece {
                region: DomainRegion::Poly(poly.clone()),
                val: SymVal::NonGeometric(
                    "comparison depends on bounded numeric state range".to_string(),
                ),
            }],
        };
    }

    if diff.a_w.abs() <= EPS && diff.a_h.abs() <= EPS {
        let res = match op {
            BinaryOp::Ge => diff.c >= -EPS,
            BinaryOp::Gt => diff.c > EPS,
            BinaryOp::Le => diff.c <= EPS,
            BinaryOp::Lt => diff.c < -EPS,
            BinaryOp::Eq => diff.c.abs() <= EPS,
            BinaryOp::Ne => diff.c.abs() > EPS,
            _ => unreachable!(),
        };
        return vec![Piece {
            region: DomainRegion::Poly(poly.clone()),
            val: SymVal::Bool(res),
        }];
    }

    if matches!(op, BinaryOp::Eq | BinaryOp::Ne) {
        // Non-constant linear relation `diff == 0` holds at most along a 1D line and fails on the 2D interior.
        let val = matches!(op, BinaryOp::Ne);
        return vec![Piece {
            region: DomainRegion::Poly(poly.clone()),
            val: SymVal::Bool(val),
        }];
    }

    let (want_ge, ge_val) = match op {
        BinaryOp::Ge | BinaryOp::Gt => (true, true),
        BinaryOp::Le | BinaryOp::Lt => (false, true),
        _ => unreachable!(),
    };

    if want_ge && min_d >= -EPS {
        return vec![Piece {
            region: DomainRegion::Poly(poly.clone()),
            val: SymVal::Bool(ge_val),
        }];
    }
    if want_ge && max_d < -EPS {
        return vec![Piece {
            region: DomainRegion::Poly(poly.clone()),
            val: SymVal::Bool(!ge_val),
        }];
    }
    if !want_ge && max_d <= EPS {
        return vec![Piece {
            region: DomainRegion::Poly(poly.clone()),
            val: SymVal::Bool(ge_val),
        }];
    }
    if !want_ge && min_d > EPS {
        return vec![Piece {
            region: DomainRegion::Poly(poly.clone()),
            val: SymVal::Bool(!ge_val),
        }];
    }

    let mut out = Vec::with_capacity(2);
    if let Some(p_true) = poly.clip_halfspace(diff.a_w, diff.a_h, diff.c, want_ge) {
        out.push(Piece {
            region: DomainRegion::Poly(p_true),
            val: SymVal::Bool(ge_val),
        });
    }
    if let Some(p_false) = poly.clip_halfspace(diff.a_w, diff.a_h, diff.c, !want_ge) {
        out.push(Piece {
            region: DomainRegion::Poly(p_false),
            val: SymVal::Bool(!ge_val),
        });
    }
    out
}

fn split_region_comparison(region: &DomainRegion, diff: Affine, op: BinaryOp) -> Vec<Piece> {
    match region {
        DomainRegion::Seg(s) => split_1d_comparison(*s, diff, op),
        DomainRegion::Poly(p) => split_2d_comparison(p, diff, op),
    }
}

fn intersect_seg1d(a: &Seg1D, b: &Seg1D) -> Option<Seg1D> {
    let (lo, lo_open) = if a.lo > b.lo + EPS {
        (a.lo, a.lo_open)
    } else if b.lo > a.lo + EPS {
        (b.lo, b.lo_open)
    } else {
        (a.lo, a.lo_open || b.lo_open)
    };
    let (hi, hi_open) = if a.hi < b.hi - EPS {
        (a.hi, a.hi_open)
    } else if b.hi < a.hi - EPS {
        (b.hi, b.hi_open)
    } else {
        (a.hi, a.hi_open || b.hi_open)
    };
    if lo > hi + EPS {
        return None;
    }
    if (lo - hi).abs() <= EPS && (lo_open || hi_open) {
        return None;
    }
    Some(Seg1D {
        lo,
        lo_open,
        hi,
        hi_open,
        w_fix: a.w_fix,
        h_fix: a.h_fix,
        axis: a.axis,
    })
}

fn intersect_regions(a: &DomainRegion, b: &DomainRegion) -> Option<DomainRegion> {
    match (a, b) {
        (DomainRegion::Seg(sa), DomainRegion::Seg(sb)) => {
            intersect_seg1d(sa, sb).map(DomainRegion::Seg)
        }
        (DomainRegion::Poly(pa), DomainRegion::Poly(pb)) => {
            intersect_poly2d(pa, pb).map(DomainRegion::Poly)
        }
        _ => None,
    }
}

fn normalize_pieces(pieces: Vec<Piece>) -> Vec<Piece> {
    if pieces.len() > MAX_PIECEWISE_SEGMENTS {
        if let Some(first) = pieces.first() {
            let fallback_region = match (&first.region, &pieces.last().unwrap().region) {
                (DomainRegion::Seg(s0), DomainRegion::Seg(s1)) => DomainRegion::Seg(Seg1D {
                    lo: s0.lo,
                    lo_open: s0.lo_open,
                    hi: s1.hi,
                    hi_open: s1.hi_open,
                    w_fix: s0.w_fix,
                    h_fix: s0.h_fix,
                    axis: s0.axis,
                }),
                (DomainRegion::Poly(p), _) => DomainRegion::Poly(Poly2D::from_bounds(
                    p.w_lo,
                    if p.w_unbounded {
                        f64::INFINITY
                    } else {
                        p.w_bound
                    },
                    p.h_lo,
                    if p.h_unbounded {
                        f64::INFINITY
                    } else {
                        p.h_bound
                    },
                )),
                (r, _) => r.clone(),
            };
            return vec![Piece {
                region: fallback_region,
                val: SymVal::NonGeometric(
                    "expression exceeds piecewise branch limit".to_string(),
                ),
            }];
        }
    }
    let mut out: Vec<Piece> = Vec::with_capacity(pieces.len());
    for p in pieces {
        if let Some(prev) = out.last_mut() {
            if prev.val == p.val {
                if let (DomainRegion::Seg(sa), DomainRegion::Seg(sb)) = (&mut prev.region, &p.region)
                {
                    if (sa.hi - sb.lo).abs() <= EPS && sa.hi_open != sb.lo_open {
                        sa.hi = sb.hi;
                        sa.hi_open = sb.hi_open;
                        continue;
                    }
                }
            }
        }
        out.push(p);
    }
    out
}

fn combine_pieces<F>(lhs: &[Piece], rhs: &[Piece], mut f: F) -> Vec<Piece>
where
    F: FnMut(DomainRegion, &SymVal, &SymVal) -> Vec<Piece>,
{
    let mut out = Vec::with_capacity(lhs.len().max(rhs.len()));
    for l in lhs {
        for r in rhs {
            if let Some(reg) = intersect_regions(&l.region, &r.region) {
                out.extend(f(reg, &l.val, &r.val));
                if out.len() > MAX_PIECEWISE_SEGMENTS {
                    return normalize_pieces(out);
                }
            }
        }
    }
    normalize_pieces(out)
}

fn map_pieces<F>(src: &[Piece], mut f: F) -> Vec<Piece>
where
    F: FnMut(DomainRegion, &SymVal) -> Vec<Piece>,
{
    let mut out = Vec::with_capacity(src.len());
    for p in src {
        out.extend(f(p.region.clone(), &p.val));
    }
    normalize_pieces(out)
}

fn apply_min_max(region: DomainRegion, a: Affine, b: Affine, is_min: bool) -> Vec<Piece> {
    let diff = a.sub(b);
    if diff.has_remainder() {
        let (min_d, max_d, _, _) = region.min_max(&diff);
        if min_d >= -EPS {
            return vec![Piece {
                region,
                val: SymVal::Numeric(if is_min { b } else { a }),
            }];
        }
        if max_d <= EPS {
            return vec![Piece {
                region,
                val: SymVal::Numeric(if is_min { a } else { b }),
            }];
        }
        if (a.a_w - b.a_w).abs() <= EPS && (a.a_h - b.a_h).abs() <= EPS {
            let c_a_lo = a.c + a.r_lo;
            let c_a_hi = a.c + a.r_hi;
            let c_b_lo = b.c + b.r_lo;
            let c_b_hi = b.c + b.r_hi;
            let (r_lo, r_hi) = if is_min {
                (c_a_lo.min(c_b_lo), c_a_hi.min(c_b_hi))
            } else {
                (c_a_lo.max(c_b_lo), c_a_hi.max(c_b_hi))
            };
            return vec![Piece {
                region,
                val: SymVal::Numeric(Affine {
                    a_w: a.a_w,
                    a_h: a.a_h,
                    c: 0.0,
                    r_lo,
                    r_hi,
                }),
            }];
        }
        return vec![Piece {
            region,
            val: SymVal::NonGeometric("min/max over overlapping interval remainders".to_string()),
        }];
    }

    let cmp_pieces = split_region_comparison(&region, diff, BinaryOp::Ge);
    cmp_pieces
        .into_iter()
        .map(|p| {
            let a_ge_b = matches!(p.val, SymVal::Bool(true));
            let picked = match (is_min, a_ge_b) {
                (true, true) | (false, false) => b,
                (true, false) | (false, true) => a,
            };
            Piece {
                region: p.region,
                val: SymVal::Numeric(picked),
            }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn eval_sym_on_domain(
    expr: &Expr,
    self_node: NodeId,
    domain: &[Piece],
    cone_pos: &HashMap<VarIndex, usize>,
    sym_slots: &[Vec<Piece>],
    graph: &VariableGraph,
    dpi: f64,
    initial_values: &HashMap<VarId, Value>,
) -> Vec<Piece> {
    if domain.is_empty() {
        return Vec::new();
    }
    let with_val = |val: SymVal| -> Vec<Piece> {
        domain
            .iter()
            .map(|d| Piece {
                region: d.region.clone(),
                val: val.clone(),
            })
            .collect()
    };

    match expr {
        Expr::Literal(lit) => match lit {
            Literal::Integer(i, _) => with_val(SymVal::Numeric(Affine::constant(*i as f64))),
            Literal::Float(f, _) => with_val(SymVal::Numeric(Affine::constant(*f))),
            Literal::Distance(d, unit, _) => {
                if let Some(pts_per_unit) = unit.points_per_unit() {
                    with_val(SymVal::Numeric(Affine::constant(
                        *d * pts_per_unit * (dpi / 72.0),
                    )))
                } else if *unit == crate::ast::DistanceUnit::Px {
                    with_val(SymVal::Numeric(Affine::constant(*d)))
                } else {
                    with_val(SymVal::NonGeometric("unresolved font em unit".to_string()))
                }
            }
            Literal::Area(a, unit, _) => {
                if let Some(pts_per_unit) = unit.points_per_unit() {
                    let factor = (dpi / 72.0) * pts_per_unit;
                    with_val(SymVal::Numeric(Affine::constant(*a * factor * factor)))
                } else if *unit == crate::ast::DistanceUnit::Px {
                    with_val(SymVal::Numeric(Affine::constant(*a)))
                } else {
                    with_val(SymVal::NonGeometric("unresolved font em unit".to_string()))
                }
            }
            Literal::Bool(b, _) => with_val(SymVal::Bool(*b)),
            Literal::Enum(e, v, _) => with_val(SymVal::Enum(e.clone(), v.clone())),
            Literal::Duration(d, _, _) => with_val(SymVal::ConstOther(Value::Duration(*d))),
            Literal::String(s, _) => with_val(SymVal::ConstOther(Value::String(s.clone()))),
            Literal::Path(p, _) => with_val(SymVal::ConstOther(Value::Path(p.clone()))),
            Literal::Color(c, _) => with_val(SymVal::ConstOther(Value::Color(c.clone()))),
        },
        Expr::Ident(id) => match id.name {
            Symbol::TRUE => with_val(SymVal::Bool(true)),
            Symbol::FALSE => with_val(SymVal::Bool(false)),
            Symbol::UNSET | Symbol::NONE => with_val(SymVal::ConstOther(Value::Unset)),
            sym => {
                if let Some(raw_nid) = sym.node_id() {
                    let nid = if raw_nid.is_template_self() {
                        self_node
                    } else {
                        raw_nid
                    };
                    with_val(SymVal::ConstOther(Value::Node(nid)))
                } else {
                    with_val(SymVal::NonGeometric(format!(
                        "unresolved identifier {}",
                        sym
                    )))
                }
            }
        },
        Expr::Paren(inner, _) => eval_sym_on_domain(
            inner,
            self_node,
            domain,
            cone_pos,
            sym_slots,
            graph,
            dpi,
            initial_values,
        ),
        Expr::MemberAccess(m) => {
            if let Expr::Ident(target_id) = m.target.as_ref() {
                if let Some(raw_nid) = target_id.node_id() {
                    let nid = if raw_nid.is_template_self() {
                        self_node
                    } else {
                        raw_nid
                    };
                    if let Some(idx) = graph.lookup_var_index_sym(nid, m.member.name) {
                        if let Some(&slot_pos) = cone_pos.get(&idx) {
                            let slot_pieces = &sym_slots[slot_pos];
                            return combine_pieces(domain, slot_pieces, |region, _, sv| {
                                vec![Piece {
                                    region,
                                    val: sv.clone(),
                                }]
                            });
                        }
                    }
                    if let Some(val) = initial_values.get(&VarId::from_symbol(nid, m.member.name))
                    {
                        return with_val(SymVal::from_const_value(val));
                    }
                }
            }
            with_val(SymVal::NonGeometric(format!(
                "unsupported member access {}",
                m.member
            )))
        }
        Expr::Unary(u) => {
            let sub = eval_sym_on_domain(
                &u.operand,
                self_node,
                domain,
                cone_pos,
                sym_slots,
                graph,
                dpi,
                initial_values,
            );
            map_pieces(&sub, |region, v| match (u.op, v) {
                (UnaryOp::Neg, SymVal::Numeric(a)) => vec![Piece {
                    region,
                    val: SymVal::Numeric(a.neg()),
                }],
                (UnaryOp::Not, SymVal::Bool(b)) => vec![Piece {
                    region,
                    val: SymVal::Bool(!*b),
                }],
                (_, SymVal::UnboundedState(vid)) => vec![Piece {
                    region,
                    val: SymVal::UnboundedState(*vid),
                }],
                (_, SymVal::NonGeometric(r)) => vec![Piece {
                    region,
                    val: SymVal::NonGeometric(r.clone()),
                }],
                _ => vec![Piece {
                    region,
                    val: SymVal::NonGeometric("unsupported unary operation".to_string()),
                }],
            })
        }
        Expr::Binary(b) => match b.op {
            BinaryOp::And => {
                let left = eval_sym_on_domain(
                    &b.left,
                    self_node,
                    domain,
                    cone_pos,
                    sym_slots,
                    graph,
                    dpi,
                    initial_values,
                );
                let mut out = Vec::with_capacity(left.len());
                for lp in left {
                    match lp.val {
                        SymVal::Bool(false) => out.push(Piece {
                            region: lp.region,
                            val: SymVal::Bool(false),
                        }),
                        SymVal::Bool(true) => {
                            let sub_dom = vec![Piece {
                                region: lp.region,
                                val: SymVal::Bool(true),
                            }];
                            out.extend(eval_sym_on_domain(
                                &b.right,
                                self_node,
                                &sub_dom,
                                cone_pos,
                                sym_slots,
                                graph,
                                dpi,
                                initial_values,
                            ));
                        }
                        SymVal::NonGeometric(reason) => {
                            let sub_dom = vec![Piece {
                                region: lp.region,
                                val: SymVal::Bool(true),
                            }];
                            let right = eval_sym_on_domain(
                                &b.right,
                                self_node,
                                &sub_dom,
                                cone_pos,
                                sym_slots,
                                graph,
                                dpi,
                                initial_values,
                            );
                            for rp in right {
                                let merged = match rp.val {
                                    SymVal::Bool(false) => SymVal::Bool(false),
                                    SymVal::NonGeometric(r2) => SymVal::NonGeometric(r2),
                                    _ => SymVal::NonGeometric(reason.clone()),
                                };
                                out.push(Piece {
                                    region: rp.region,
                                    val: merged,
                                });
                            }
                        }
                        other => out.push(Piece {
                            region: lp.region,
                            val: other,
                        }),
                    }
                }
                normalize_pieces(out)
            }
            BinaryOp::Or => {
                let left = eval_sym_on_domain(
                    &b.left,
                    self_node,
                    domain,
                    cone_pos,
                    sym_slots,
                    graph,
                    dpi,
                    initial_values,
                );
                let mut out = Vec::with_capacity(left.len());
                for lp in left {
                    match lp.val {
                        SymVal::Bool(true) => out.push(Piece {
                            region: lp.region,
                            val: SymVal::Bool(true),
                        }),
                        SymVal::Bool(false) => {
                            let sub_dom = vec![Piece {
                                region: lp.region,
                                val: SymVal::Bool(true),
                            }];
                            out.extend(eval_sym_on_domain(
                                &b.right,
                                self_node,
                                &sub_dom,
                                cone_pos,
                                sym_slots,
                                graph,
                                dpi,
                                initial_values,
                            ));
                        }
                        SymVal::NonGeometric(reason) => {
                            let sub_dom = vec![Piece {
                                region: lp.region,
                                val: SymVal::Bool(true),
                            }];
                            let right = eval_sym_on_domain(
                                &b.right,
                                self_node,
                                &sub_dom,
                                cone_pos,
                                sym_slots,
                                graph,
                                dpi,
                                initial_values,
                            );
                            for rp in right {
                                let merged = match rp.val {
                                    SymVal::Bool(true) => SymVal::Bool(true),
                                    SymVal::NonGeometric(r2) => SymVal::NonGeometric(r2),
                                    _ => SymVal::NonGeometric(reason.clone()),
                                };
                                out.push(Piece {
                                    region: rp.region,
                                    val: merged,
                                });
                            }
                        }
                        other => out.push(Piece {
                            region: lp.region,
                            val: other,
                        }),
                    }
                }
                normalize_pieces(out)
            }
            op => {
                let left = eval_sym_on_domain(
                    &b.left,
                    self_node,
                    domain,
                    cone_pos,
                    sym_slots,
                    graph,
                    dpi,
                    initial_values,
                );
                let right = eval_sym_on_domain(
                    &b.right,
                    self_node,
                    domain,
                    cone_pos,
                    sym_slots,
                    graph,
                    dpi,
                    initial_values,
                );
                combine_pieces(&left, &right, |region, lv, rv| match (op, lv, rv) {
                    (_, SymVal::NonGeometric(r), _) | (_, _, SymVal::NonGeometric(r)) => {
                        vec![Piece {
                            region,
                            val: SymVal::NonGeometric(r.clone()),
                        }]
                    }
                    (
                        BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div,
                        SymVal::UnboundedState(vid),
                        _,
                    )
                    | (
                        BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div,
                        _,
                        SymVal::UnboundedState(vid),
                    ) => vec![Piece {
                        region,
                        val: SymVal::UnboundedState(*vid),
                    }],
                    (BinaryOp::Add, SymVal::Numeric(a), SymVal::Numeric(c)) => vec![Piece {
                        region,
                        val: SymVal::Numeric(a.add(*c)),
                    }],
                    (BinaryOp::Sub, SymVal::Numeric(a), SymVal::Numeric(c)) => vec![Piece {
                        region,
                        val: SymVal::Numeric(a.sub(*c)),
                    }],
                    (BinaryOp::Mul, SymVal::Numeric(a), SymVal::Numeric(c)) => {
                        if c.is_exact_const() {
                            vec![Piece {
                                region,
                                val: SymVal::Numeric(a.scale(c.c)),
                            }]
                        } else if a.is_exact_const() {
                            vec![Piece {
                                region,
                                val: SymVal::Numeric(c.scale(a.c)),
                            }]
                        } else {
                            vec![Piece {
                                region,
                                val: SymVal::NonGeometric("nonlinear multiplication".to_string()),
                            }]
                        }
                    }
                    (BinaryOp::Div, SymVal::Numeric(a), SymVal::Numeric(c)) => {
                        if c.is_exact_const() {
                            let scaled = if c.c.abs() <= EPS {
                                Affine::constant(0.0)
                            } else {
                                a.scale(1.0 / c.c)
                            };
                            vec![Piece {
                                region,
                                val: SymVal::Numeric(scaled),
                            }]
                        } else {
                            vec![Piece {
                                region,
                                val: SymVal::NonGeometric("nonlinear division".to_string()),
                            }]
                        }
                    }
                    (
                        BinaryOp::Lt
                        | BinaryOp::Le
                        | BinaryOp::Gt
                        | BinaryOp::Ge
                        | BinaryOp::Eq
                        | BinaryOp::Ne,
                        SymVal::Numeric(a),
                        SymVal::Numeric(c),
                    ) => split_region_comparison(&region, a.sub(*c), op),
                    (BinaryOp::Eq, SymVal::Enum(e1, v1), SymVal::Enum(e2, v2)) => vec![Piece {
                        region,
                        val: SymVal::Bool(e1 == e2 && v1 == v2),
                    }],
                    (BinaryOp::Ne, SymVal::Enum(e1, v1), SymVal::Enum(e2, v2)) => vec![Piece {
                        region,
                        val: SymVal::Bool(e1 != e2 || v1 != v2),
                    }],
                    (BinaryOp::Eq, SymVal::Bool(a), SymVal::Bool(c)) => vec![Piece {
                        region,
                        val: SymVal::Bool(a == c),
                    }],
                    (BinaryOp::Ne, SymVal::Bool(a), SymVal::Bool(c)) => vec![Piece {
                        region,
                        val: SymVal::Bool(a != c),
                    }],
                    (BinaryOp::Eq, SymVal::ConstOther(a), SymVal::ConstOther(c)) => vec![Piece {
                        region,
                        val: SymVal::Bool(a == c),
                    }],
                    (BinaryOp::Ne, SymVal::ConstOther(a), SymVal::ConstOther(c)) => vec![Piece {
                        region,
                        val: SymVal::Bool(a != c),
                    }],
                    (_, SymVal::UnboundedState(vid), _)
                    | (_, _, SymVal::UnboundedState(vid)) => vec![Piece {
                        region,
                        val: SymVal::UnboundedState(*vid),
                    }],
                    _ => vec![Piece {
                        region,
                        val: SymVal::NonGeometric(format!("unsupported binary op {:?}", op)),
                    }],
                })
            }
        },
        Expr::SlotMux(mux) => {
            let active_pieces = graph
                .slot_active_arm_vars
                .get(mux.match_site as usize)
                .and_then(|v_idx| cone_pos.get(v_idx).copied())
                .and_then(|pos| sym_slots.get(pos))
                .cloned();
            let Some(arm_pieces) = active_pieces else {
                return with_val(SymVal::NonGeometric(
                    "structural \\match selector outside cone".to_string(),
                ));
            };
            let mut out = Vec::with_capacity(arm_pieces.len());
            for ap in arm_pieces {
                let Some(reg) = domain
                    .iter()
                    .find_map(|dp| intersect_regions(&dp.region, &ap.region))
                else {
                    continue;
                };
                match ap.val {
                    SymVal::Numeric(aff)
                        if aff.a_w == 0.0
                            && aff.a_h == 0.0
                            && (aff.r_hi - aff.r_lo).abs() <= 1e-9 =>
                    {
                        let arm_id = (aff.c + aff.r_lo).round() as i64;
                        let sub_dom = vec![Piece {
                            region: reg,
                            val: SymVal::Bool(true),
                        }];
                        if let Some((_, arm_expr)) =
                            mux.arms.iter().find(|(id, _)| *id as i64 == arm_id)
                        {
                            out.extend(eval_sym_on_domain(
                                arm_expr,
                                self_node,
                                &sub_dom,
                                cone_pos,
                                sym_slots,
                                graph,
                                dpi,
                                initial_values,
                            ));
                        }
                    }
                    SymVal::UnboundedState(vid) => {
                        out.push(Piece {
                            region: reg,
                            val: SymVal::UnboundedState(vid),
                        });
                    }
                    SymVal::NonGeometric(r) => {
                        out.push(Piece {
                            region: reg,
                            val: SymVal::NonGeometric(r),
                        });
                    }
                    _ => {
                        out.push(Piece {
                            region: reg,
                            val: SymVal::NonGeometric(
                                "non-integer structural \\match selector".to_string(),
                            ),
                        });
                    }
                }
            }
            normalize_pieces(out)
        }
        Expr::Ternary(t) => {
            let conds = eval_sym_on_domain(
                &t.condition,
                self_node,
                domain,
                cone_pos,
                sym_slots,
                graph,
                dpi,
                initial_values,
            );
            let mut out = Vec::with_capacity(conds.len());
            for cp in conds {
                match cp.val {
                    SymVal::Bool(true) => {
                        let sub_dom = vec![Piece {
                            region: cp.region,
                            val: SymVal::Bool(true),
                        }];
                        out.extend(eval_sym_on_domain(
                            &t.then_expr,
                            self_node,
                            &sub_dom,
                            cone_pos,
                            sym_slots,
                            graph,
                            dpi,
                            initial_values,
                        ));
                    }
                    SymVal::Bool(false) => {
                        let sub_dom = vec![Piece {
                            region: cp.region,
                            val: SymVal::Bool(true),
                        }];
                        out.extend(eval_sym_on_domain(
                            &t.else_expr,
                            self_node,
                            &sub_dom,
                            cone_pos,
                            sym_slots,
                            graph,
                            dpi,
                            initial_values,
                        ));
                    }
                    SymVal::UnboundedState(vid) => {
                        out.push(Piece {
                            region: cp.region,
                            val: SymVal::UnboundedState(vid),
                        });
                    }
                    SymVal::NonGeometric(r) => {
                        out.push(Piece {
                            region: cp.region,
                            val: SymVal::NonGeometric(r),
                        });
                    }
                    _ => {
                        out.push(Piece {
                            region: cp.region,
                            val: SymVal::NonGeometric(
                                "non-boolean ternary condition".to_string(),
                            ),
                        });
                    }
                }
            }
            normalize_pieces(out)
        }
        Expr::Call(c) => {
            let callee = c.callee.as_str();
            if callee == "text_height" {
                return with_val(SymVal::NonGeometric(
                    "Text.height depends on text shaping".to_string(),
                ));
            }
            if callee == "text_width" {
                return with_val(SymVal::NonGeometric(
                    "Text.width depends on text shaping".to_string(),
                ));
            }
            if matches!(callee, "image_width" | "image_height") {
                return with_val(SymVal::NonGeometric(
                    "intrinsic image dimension".to_string(),
                ));
            }

            let eval_arg = |arg: &Expr| {
                eval_sym_on_domain(
                    arg,
                    self_node,
                    domain,
                    cone_pos,
                    sym_slots,
                    graph,
                    dpi,
                    initial_values,
                )
            };

            match callee {
                "only" if c.args.len() == 1 => eval_arg(&c.args[0]),
                "abs" if c.args.len() == 1 => {
                    let v = eval_arg(&c.args[0]);
                    map_pieces(&v, |region, val| match val {
                        SymVal::Numeric(a) => apply_min_max(region, *a, a.neg(), false),
                        SymVal::UnboundedState(vid) => vec![Piece {
                            region,
                            val: SymVal::UnboundedState(*vid),
                        }],
                        SymVal::NonGeometric(r) => vec![Piece {
                            region,
                            val: SymVal::NonGeometric(r.clone()),
                        }],
                        _ => vec![Piece {
                            region,
                            val: SymVal::NonGeometric("unsupported abs argument".to_string()),
                        }],
                    })
                }
                "min" | "max" if !c.args.is_empty() => {
                    let is_min = callee == "min";
                    let mut acc = eval_arg(&c.args[0]);
                    for arg in &c.args[1..] {
                        let rhs = eval_arg(arg);
                        acc = combine_pieces(&acc, &rhs, |region, lv, rv| match (lv, rv) {
                            (SymVal::Numeric(a), SymVal::Numeric(b)) => {
                                apply_min_max(region, *a, *b, is_min)
                            }
                            (SymVal::NonGeometric(r), _) | (_, SymVal::NonGeometric(r)) => {
                                vec![Piece {
                                    region,
                                    val: SymVal::NonGeometric(r.clone()),
                                }]
                            }
                            (SymVal::UnboundedState(vid), _)
                            | (_, SymVal::UnboundedState(vid)) => vec![Piece {
                                region,
                                val: SymVal::UnboundedState(*vid),
                            }],
                            _ => vec![Piece {
                                region,
                                val: SymVal::NonGeometric(format!(
                                    "unsupported {callee} argument"
                                )),
                            }],
                        });
                    }
                    acc
                }
                "sum" => {
                    let mut acc = with_val(SymVal::Numeric(Affine::constant(0.0)));
                    for arg in &c.args {
                        let rhs = eval_arg(arg);
                        acc = combine_pieces(&acc, &rhs, |region, lv, rv| match (lv, rv) {
                            (SymVal::Numeric(a), SymVal::Numeric(b)) => vec![Piece {
                                region,
                                val: SymVal::Numeric(a.add(*b)),
                            }],
                            (SymVal::NonGeometric(r), _) | (_, SymVal::NonGeometric(r)) => {
                                vec![Piece {
                                    region,
                                    val: SymVal::NonGeometric(r.clone()),
                                }]
                            }
                            (SymVal::UnboundedState(vid), _)
                            | (_, SymVal::UnboundedState(vid)) => vec![Piece {
                                region,
                                val: SymVal::UnboundedState(*vid),
                            }],
                            _ => vec![Piece {
                                region,
                                val: SymVal::NonGeometric("unsupported sum argument".to_string()),
                            }],
                        });
                    }
                    acc
                }
                "clamp" if c.args.len() >= 3 => {
                    let val_p = eval_arg(&c.args[0]);
                    let lo_p = eval_arg(&c.args[1]);
                    let hi_p = eval_arg(&c.args[2]);
                    let val_lo = combine_pieces(&val_p, &lo_p, |region, v, lo| match (v, lo) {
                        (SymVal::UnboundedState(_), SymVal::Numeric(lo_a))
                            if lo_a.is_exact_const() =>
                        {
                            vec![Piece {
                                region,
                                val: SymVal::ConstOther(Value::Float(lo_a.c)),
                            }]
                        }
                        (SymVal::UnboundedState(vid), _) => vec![Piece {
                            region,
                            val: SymVal::UnboundedState(*vid),
                        }],
                        (SymVal::Numeric(a), SymVal::Numeric(lo_a)) => {
                            apply_min_max(region, *a, *lo_a, false)
                        }
                        (SymVal::NonGeometric(r), _) | (_, SymVal::NonGeometric(r)) => {
                            vec![Piece {
                                region,
                                val: SymVal::NonGeometric(r.clone()),
                            }]
                        }
                        _ => vec![Piece {
                            region,
                            val: SymVal::NonGeometric("unsupported clamp argument".to_string()),
                        }],
                    });
                    combine_pieces(&val_lo, &hi_p, |region, vl, hi| match (vl, hi) {
                        (SymVal::ConstOther(Value::Float(lo_c)), SymVal::Numeric(hi_a))
                            if hi_a.is_exact_const() =>
                        {
                            let lo = lo_c.min(hi_a.c);
                            let hi = hi_a.c.max(*lo_c);
                            vec![Piece {
                                region,
                                val: SymVal::Numeric(Affine {
                                    a_w: 0.0,
                                    a_h: 0.0,
                                    c: 0.0,
                                    r_lo: lo,
                                    r_hi: hi,
                                }),
                            }]
                        }
                        (SymVal::Numeric(a), SymVal::Numeric(hi_a)) => {
                            apply_min_max(region, *a, *hi_a, true)
                        }
                        (SymVal::NonGeometric(r), _) | (_, SymVal::NonGeometric(r)) => {
                            vec![Piece {
                                region,
                                val: SymVal::NonGeometric(r.clone()),
                            }]
                        }
                        (SymVal::UnboundedState(vid), _)
                        | (_, SymVal::UnboundedState(vid)) => vec![Piece {
                            region,
                            val: SymVal::UnboundedState(*vid),
                        }],
                        _ => vec![Piece {
                            region,
                            val: SymVal::NonGeometric("unsupported clamp bound".to_string()),
                        }],
                    })
                }
                "round" | "floor" | "ceil" if !c.args.is_empty() => {
                    let arg = eval_arg(&c.args[0]);
                    map_pieces(&arg, |region, val| match val {
                        SymVal::Numeric(a) if a.is_exact_const() => {
                            let res = match callee {
                                "round" => a.c.round(),
                                "floor" => a.c.floor(),
                                _ => a.c.ceil(),
                            };
                            vec![Piece {
                                region,
                                val: SymVal::Numeric(Affine::constant(res)),
                            }]
                        }
                        SymVal::Numeric(a) => {
                            let (d_lo, d_hi) = match callee {
                                "round" => (-0.5, 0.5),
                                "floor" => (-1.0, 0.0),
                                _ => (0.0, 1.0),
                            };
                            vec![Piece {
                                region,
                                val: SymVal::Numeric(Affine {
                                    a_w: a.a_w,
                                    a_h: a.a_h,
                                    c: a.c,
                                    r_lo: a.r_lo + d_lo,
                                    r_hi: a.r_hi + d_hi,
                                }),
                            }]
                        }
                        SymVal::UnboundedState(vid) => vec![Piece {
                            region,
                            val: SymVal::UnboundedState(*vid),
                        }],
                        SymVal::NonGeometric(r) => vec![Piece {
                            region,
                            val: SymVal::NonGeometric(r.clone()),
                        }],
                        _ => vec![Piece {
                            region,
                            val: SymVal::NonGeometric(format!("unsupported {callee} argument")),
                        }],
                    })
                }
                _ => with_val(SymVal::NonGeometric(format!("call to {}()", callee))),
            }
        }
        Expr::Node(n) if n.name.as_str() == "Transition" => {
            if let Some(target_port) = n.ports.iter().find(|p| p.name.as_str() == "target") {
                eval_sym_on_domain(
                    &target_port.expr,
                    self_node,
                    domain,
                    cone_pos,
                    sym_slots,
                    graph,
                    dpi,
                    initial_values,
                )
            } else {
                with_val(SymVal::NonGeometric("Transition missing target".to_string()))
            }
        }
        _ => with_val(SymVal::NonGeometric(
            "non-algebraic layout expression".to_string(),
        )),
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_sym_cone_under_state(
    la: &LayoutAssert,
    cone: &[VarIndex],
    cone_pos: &HashMap<VarIndex, usize>,
    kinds: &[ConeRootKind],
    base_region: &DomainRegion,
    state_assignment: &[(VarId, Value)],
    graph: &VariableGraph,
    dpi: f64,
    initial_values: &HashMap<VarId, Value>,
) -> (Vec<Piece>, Vec<Vec<Piece>>) {
    let base_domain = vec![Piece {
        region: base_region.clone(),
        val: SymVal::Bool(true),
    }];
    let mut state_map: HashMap<VarId, &Value> = HashMap::with_capacity(state_assignment.len());
    for (vid, val) in state_assignment {
        state_map.insert(*vid, val);
    }

    let mut sym_slots: Vec<Vec<Piece>> = vec![Vec::new(); cone.len()];

    for (pos, &var_idx) in cone.iter().enumerate() {
        let vnode = &graph.var_nodes[var_idx.0 as usize];
        let vid = vnode.id;

        sym_slots[pos] = match &kinds[pos] {
            ConeRootKind::StaticConst => {
                if let Some(val) = initial_values.get(&vid) {
                    vec![Piece {
                        region: base_region.clone(),
                        val: SymVal::from_const_value(val),
                    }]
                } else {
                    eval_sym_on_domain(
                        &vnode.equation,
                        vid.node,
                        &base_domain,
                        cone_pos,
                        &sym_slots,
                        graph,
                        dpi,
                        initial_values,
                    )
                }
            }
            ConeRootKind::ViewportW => vec![Piece {
                region: base_region.clone(),
                val: SymVal::Numeric(Affine::win_w()),
            }],
            ConeRootKind::ViewportH => vec![Piece {
                region: base_region.clone(),
                val: SymVal::Numeric(Affine::win_h()),
            }],
            ConeRootKind::FiniteState(_) => {
                let val = state_map
                    .get(&vid)
                    .copied()
                    .or_else(|| initial_values.get(&vid));
                match val {
                    Some(v) => vec![Piece {
                        region: base_region.clone(),
                        val: SymVal::from_const_value(v),
                    }],
                    None => vec![Piece {
                        region: base_region.clone(),
                        val: SymVal::UnboundedState(vid),
                    }],
                }
            }
            ConeRootKind::UnboundedState => vec![Piece {
                region: base_region.clone(),
                val: SymVal::UnboundedState(vid),
            }],
            ConeRootKind::VaryingDerived => eval_sym_on_domain(
                &vnode.equation,
                vid.node,
                &base_domain,
                cone_pos,
                &sym_slots,
                graph,
                dpi,
                initial_values,
            ),
        };
    }

    let out = eval_sym_on_domain(
        &la.condition,
        la.owner,
        &base_domain,
        cone_pos,
        &sym_slots,
        graph,
        dpi,
        initial_values,
    );
    (out, sym_slots)
}

fn build_finite_state_assignments(
    finite_states: &[(VarIndex, Vec<Value>)],
    graph: &VariableGraph,
    max_combinations: usize,
) -> Result<Vec<Vec<(VarId, Value)>>, usize> {
    let mut product: usize = 1;
    for (_, domain) in finite_states {
        product = product.saturating_mul(domain.len());
        if product > max_combinations {
            return Err(product);
        }
    }

    let mut assignments: Vec<Vec<(VarId, Value)>> = vec![Vec::with_capacity(finite_states.len())];
    for (var_idx, domain) in finite_states {
        let vid = graph.var_nodes[var_idx.0 as usize].id;
        let mut next = Vec::with_capacity(assignments.len() * domain.len());
        for existing in &assignments {
            for val in domain {
                let mut cloned = existing.clone();
                cloned.push((vid, val.clone()));
                next.push(cloned);
            }
        }
        assignments = next;
    }
    Ok(assignments)
}

#[allow(clippy::too_many_arguments)]
fn check_concrete_witness(
    la: &LayoutAssert,
    cone: &[VarIndex],
    cone_pos: &HashMap<VarIndex, usize>,
    region: &DomainRegion,
    raw_pt: (f64, f64),
    vp_range: ViewportRange,
    uses_w: bool,
    uses_h: bool,
    state_assignment: &[(VarId, Value)],
    expanded: &ExpandedDocument,
    graph: &VariableGraph,
    initial_values: &HashMap<VarId, Value>,
) -> Result<Option<(String, String)>, CompileError> {
    for pt in region.interior_nudged_witness(raw_pt) {
        let (ok, slots) = evaluate_cone_concrete(
            la,
            cone,
            cone_pos,
            pt,
            vp_range,
            state_assignment,
            graph,
            initial_values,
        )?;
        if !ok {
            let msg = la
                .message
                .clone()
                .unwrap_or_else(|| format!("Assertion failed: {}", la.condition));
            let details = format_violation_details(
                expanded,
                graph,
                cone,
                pt,
                vp_range,
                uses_w,
                uses_h,
                state_assignment,
                &slots,
                initial_values,
            );
            return Ok(Some((msg, details)));
        }
    }
    Ok(None)
}

fn collect_critical_viewports(
    sym_slots: &[Vec<Piece>],
    out_pieces: &[Piece],
    vp_range: ViewportRange,
    default_pt: (f64, f64),
    uses_w: bool,
    uses_h: bool,
    options: &VerifyOptions,
) -> Vec<(f64, f64)> {
    let mut w_coords = vec![default_pt.0, vp_range.w_lo];
    if vp_range.w_hi.is_finite() {
        w_coords.push(vp_range.w_hi);
        if vp_range.w_hi > vp_range.w_lo + 1.0 {
            w_coords.push(vp_range.w_hi - 1e-3);
        }
    } else if uses_w {
        w_coords.push(vp_range.w_lo.max(1920.0));
    }

    let mut h_coords = vec![default_pt.1, vp_range.h_lo];
    if vp_range.h_hi.is_finite() {
        h_coords.push(vp_range.h_hi);
        if vp_range.h_hi > vp_range.h_lo + 1.0 {
            h_coords.push(vp_range.h_hi - 1e-3);
        }
    } else if uses_h {
        h_coords.push(vp_range.h_lo.max(1080.0));
    }

    let mut poly_pts: Vec<(f64, f64)> = Vec::new();
    for p in out_pieces.iter().chain(sym_slots.iter().flatten()) {
        match &p.region {
            DomainRegion::Seg(s) => match s.axis {
                Axis1D::Width => {
                    w_coords.push(s.lo);
                    if s.lo_open && s.lo + 1e-3 < s.hi {
                        w_coords.push(s.lo + 1e-3);
                    }
                    if s.hi.is_finite() {
                        w_coords.push(s.hi);
                        if s.hi_open && s.hi - 1e-3 > s.lo {
                            w_coords.push(s.hi - 1e-3);
                        }
                    }
                }
                Axis1D::Height => {
                    h_coords.push(s.lo);
                    if s.lo_open && s.lo + 1e-3 < s.hi {
                        h_coords.push(s.lo + 1e-3);
                    }
                    if s.hi.is_finite() {
                        h_coords.push(s.hi);
                        if s.hi_open && s.hi - 1e-3 > s.lo {
                            h_coords.push(s.hi - 1e-3);
                        }
                    }
                }
                Axis1D::None => {}
            },
            DomainRegion::Poly(poly) => {
                for &(vx, vy) in &poly.verts {
                    let cx = if poly.w_unbounded && vx >= poly.w_bound - 1.0 {
                        vp_range.w_lo.max(1920.0)
                    } else {
                        vx.max(vp_range.w_lo)
                    };
                    let cy = if poly.h_unbounded && vy >= poly.h_bound - 1.0 {
                        vp_range.h_lo.max(1080.0)
                    } else {
                        vy.max(vp_range.h_lo)
                    };
                    poly_pts.push((cx, cy));
                    w_coords.push(cx);
                    h_coords.push(cy);
                }
                poly_pts.push(poly.sample_point());
            }
        }
    }

    let dedup_sorted = |coords: &mut Vec<f64>| {
        coords.sort_by(|a, b| a.total_cmp(b));
        coords.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    };
    dedup_sorted(&mut w_coords);
    dedup_sorted(&mut h_coords);

    if options.level == AssertLevel::Sample && options.sample_count > 0 {
        let add_interior_samples = |coords: &mut Vec<f64>| {
            let orig = coords.clone();
            for win in orig.windows(2) {
                let (a, b) = (win[0], win[1]);
                if b - a > 1.0 {
                    for k in 1..=options.sample_count {
                        let frac = k as f64 / (options.sample_count + 1) as f64;
                        coords.push(a + frac * (b - a));
                    }
                }
            }
            dedup_sorted(coords);
        };
        if uses_w {
            add_interior_samples(&mut w_coords);
        }
        if uses_h {
            add_interior_samples(&mut h_coords);
        }
    }

    let mut pts = Vec::new();
    if uses_w && uses_h {
        pts.extend(poly_pts);
        for &w in &w_coords {
            for &h in &h_coords {
                pts.push((w, h));
            }
        }
    } else if uses_w {
        for &w in &w_coords {
            pts.push((w, default_pt.1));
        }
    } else if uses_h {
        for &h in &h_coords {
            pts.push((default_pt.0, h));
        }
    } else {
        pts.push(default_pt);
    }

    if options.level == AssertLevel::Sample {
        for &(ew, eh) in &options.extra_viewports {
            let valid_w = ew >= vp_range.w_lo - EPS
                && (vp_range.w_hi.is_infinite() || ew <= vp_range.w_hi + EPS);
            let valid_h = eh >= vp_range.h_lo - EPS
                && (vp_range.h_hi.is_infinite() || eh <= vp_range.h_hi + EPS);
            if valid_w && valid_h {
                pts.push((ew, eh));
            }
        }
    }

    pts.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    pts.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3);
    pts
}

fn emit_violation(
    message: String,
    details: String,
    span: Span,
    non_fatal: bool,
    warnings: &mut Vec<VerifyWarning>,
) -> Result<(), CompileError> {
    if non_fatal {
        warnings.push(VerifyWarning {
            kind: VerifyWarningKind::LayoutAssertionViolated,
            message: format!("{message}{details}"),
            span,
        });
        Ok(())
    } else {
        Err(CompileError::LayoutAssertionViolated {
            message,
            details,
            span,
        })
    }
}

/// Verifies all deferred `expanded.layout_asserts` according to `options`.
#[allow(clippy::too_many_arguments)]
pub fn verify_layout_assertions(
    expanded: &ExpandedDocument,
    graph: &VariableGraph,
    schedule: &TopologicalSchedule,
    initial_values: &HashMap<VarId, Value>,
    compile_w: f64,
    compile_h: f64,
    options: &VerifyOptions,
) -> Result<Vec<VerifyWarning>, CompileError> {
    if options.level == AssertLevel::Off || expanded.layout_asserts.is_empty() {
        return Ok(Vec::new());
    }

    let dpi = initial_values
        .get(&VarId::new(NodeId::WINDOW, "dpi"))
        .and_then(|v| v.as_f64())
        .unwrap_or(expanded.default_dpi);

    let mut topo_pos = vec![0u32; graph.var_nodes.len()];
    for (pos, &idx) in schedule.order_indices.iter().enumerate() {
        topo_pos[idx.0 as usize] = pos as u32;
    }

    let active_guards = crate::compiler::eval::compute_active_guards(graph, initial_values);
    let cur_is_print = initial_values
        .get(&VarId::new(NodeId::WINDOW, "is_print"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut warnings = Vec::new();

    for la in &expanded.layout_asserts {
        let cone = compute_upstream_cone(la, graph, &topo_pos);
        let mut cone_pos = HashMap::with_capacity(cone.len());
        for (i, &idx) in cone.iter().enumerate() {
            cone_pos.insert(idx, i);
        }

        let mut vp_range = determine_viewport_range(
            expanded,
            initial_values,
            compile_w,
            compile_h,
            la.is_implicit,
        );
        // Restrict `vp_range` to the viewport domain of this assertion's enclosing `\match` guard.
        if !la.guard.is_unconditional() {
            let guard_vp =
                crate::compiler::expand::structural_match::active_viewport_domain(expanded, la.guard);
            if guard_vp.is_empty() {
                continue;
            }
            // If all regions in `guard_vp` require a different `is_print` medium, skip on this build.
            if !guard_vp
                .regions
                .iter()
                .any(|r| r.is_print.is_none_or(|p| p == cur_is_print))
            {
                continue;
            }
            if let Some((gw_lo, _, gw_hi, _)) = guard_vp.width_bounds() {
                vp_range.w_lo = vp_range.w_lo.max(gw_lo);
                vp_range.w_hi = vp_range.w_hi.min(gw_hi);
            }
            if let Some((gh_lo, _, gh_hi, _)) = guard_vp.height_bounds() {
                vp_range.h_lo = vp_range.h_lo.max(gh_lo);
                vp_range.h_hi = vp_range.h_hi.min(gh_hi);
            }
            if vp_range.w_lo > vp_range.w_hi + EPS || vp_range.h_lo > vp_range.h_hi + EPS {
                continue;
            }
        }
        let (kinds, uses_w, uses_h, finite_states, unbounded_states) =
            classify_cone_nodes(&cone, &cone_pos, vp_range, expanded, graph, initial_values);

        let default_pt = (
            compile_w.clamp(vp_range.w_lo, vp_range.w_hi),
            compile_h.clamp(vp_range.h_lo, vp_range.h_hi),
        );
        let default_region = DomainRegion::Seg(Seg1D {
            lo: default_pt.0,
            lo_open: false,
            hi: default_pt.0,
            hi_open: false,
            w_fix: default_pt.0,
            h_fix: default_pt.1,
            axis: Axis1D::None,
        });
        let guard_active_at_default = active_guards
            .get(la.guard.0 as usize)
            .copied()
            .unwrap_or(true);
        if guard_active_at_default {
            if let Some((msg, details)) = check_concrete_witness(
                la,
                &cone,
                &cone_pos,
                &default_region,
                default_pt,
                vp_range,
                uses_w,
                uses_h,
                &[],
                expanded,
                graph,
                initial_values,
            )? {
                emit_violation(msg, details, la.span, options.non_fatal, &mut warnings)?;
                continue;
            }
        }

        let mut state_assignments = match build_finite_state_assignments(
            &finite_states,
            graph,
            options.max_state_combinations,
        ) {
            Ok(list) => list,
            Err(prod) => {
                if !la.is_implicit {
                    let msg = la
                        .message
                        .clone()
                        .unwrap_or_else(|| format!("{}", la.condition));
                    let reason = format!(
                        "cone finite state product ({prod}) exceeds cap ({})",
                        options.max_state_combinations
                    );
                    if options.strict_asserts && !options.non_fatal {
                        return Err(CompileError::UnverifiableStateBound {
                            message: msg,
                            reason,
                            span: la.span,
                        });
                    }
                    warnings.push(VerifyWarning {
                        kind: VerifyWarningKind::UnverifiableStateBound,
                        message: format!(
                            "Cannot universally verify assertion '{msg}': {reason}"
                        ),
                        span: la.span,
                    });
                }
                continue;
            }
        };
        // Filter discrete state assignments to those consistent with `la.guard`.
        if !la.guard.is_unconditional() {
            state_assignments.retain(|assignment| {
                assignment_compatible_with_guard(assignment, la.guard, expanded)
            });
            if state_assignments.is_empty() {
                continue;
            }
        }

        let base_region = if uses_w && uses_h {
            DomainRegion::Poly(Poly2D::from_bounds(
                vp_range.w_lo,
                vp_range.w_hi,
                vp_range.h_lo,
                vp_range.h_hi,
            ))
        } else if uses_w {
            DomainRegion::Seg(Seg1D {
                lo: vp_range.w_lo,
                lo_open: false,
                hi: vp_range.w_hi,
                hi_open: false,
                w_fix: default_pt.0,
                h_fix: vp_range.h_lo.max(compile_h),
                axis: Axis1D::Width,
            })
        } else if uses_h {
            DomainRegion::Seg(Seg1D {
                lo: vp_range.h_lo,
                lo_open: false,
                hi: vp_range.h_hi,
                hi_open: false,
                w_fix: vp_range.w_lo.max(compile_w),
                h_fix: default_pt.1,
                axis: Axis1D::Height,
            })
        } else {
            default_region.clone()
        };

        let mut non_geom_reason: Option<String> = None;
        let mut unbounded_vid: Option<VarId> = None;
        let mut failed_this_assert = false;
        let mut last_slots: Vec<Vec<Piece>> = Vec::new();
        let mut last_out_pieces: Vec<Piece> = Vec::new();

        for assignment in &state_assignments {
            let (pieces, sym_slots) = evaluate_sym_cone_under_state(
                la,
                &cone,
                &cone_pos,
                &kinds,
                &base_region,
                assignment,
                graph,
                dpi,
                initial_values,
            );
            if last_slots.is_empty() {
                last_slots = sym_slots;
                last_out_pieces = pieces.clone();
            }

            for piece in pieces {
                match piece.val {
                    SymVal::Bool(true) => {}
                    SymVal::Bool(false) => {
                        for cand in piece.region.witness_candidates() {
                            if let Some((msg, details)) = check_concrete_witness(
                                la,
                                &cone,
                                &cone_pos,
                                &piece.region,
                                cand,
                                vp_range,
                                uses_w,
                                uses_h,
                                assignment,
                                expanded,
                                graph,
                                initial_values,
                            )? {
                                emit_violation(
                                    msg,
                                    details,
                                    la.span,
                                    options.non_fatal,
                                    &mut warnings,
                                )?;
                                failed_this_assert = true;
                                break;
                            }
                        }
                        if failed_this_assert {
                            break;
                        }
                    }
                    SymVal::UnboundedState(vid) => {
                        unbounded_vid.get_or_insert(vid);
                    }
                    SymVal::NonGeometric(reason) => {
                        non_geom_reason.get_or_insert(reason);
                    }
                    _ => {
                        non_geom_reason
                            .get_or_insert_with(|| "non-boolean assertion result".to_string());
                    }
                }
            }
            if failed_this_assert {
                break;
            }
        }

        if failed_this_assert {
            continue;
        }

        let has_unbounded = unbounded_vid.is_some() || !unbounded_states.is_empty();

        // Opt-in Level 2 (`Critical`) / Level 3 (`Sample`) empirical evaluation for static non-geometric assertions.
        if let Some(ref reason) = non_geom_reason {
            if !has_unbounded && matches!(options.level, AssertLevel::Critical | AssertLevel::Sample)
            {
                let sample_pts = collect_critical_viewports(
                    &last_slots,
                    &last_out_pieces,
                    vp_range,
                    default_pt,
                    uses_w,
                    uses_h,
                    options,
                );
                let mut total_evals = 0usize;
                for assignment in &state_assignments {
                    for &pt in &sample_pts {
                        total_evals += 1;
                        let (ok, slots) = evaluate_cone_concrete(
                            la,
                            &cone,
                            &cone_pos,
                            pt,
                            vp_range,
                            assignment,
                            graph,
                            initial_values,
                        )?;
                        if !ok {
                            let msg = la
                                .message
                                .clone()
                                .unwrap_or_else(|| format!("Assertion failed: {}", la.condition));
                            let details = format_violation_details(
                                expanded,
                                graph,
                                &cone,
                                pt,
                                vp_range,
                                uses_w,
                                uses_h,
                                assignment,
                                &slots,
                                initial_values,
                            );
                            emit_violation(
                                msg,
                                details,
                                la.span,
                                options.non_fatal,
                                &mut warnings,
                            )?;
                            failed_this_assert = true;
                            break;
                        }
                    }
                    if failed_this_assert {
                        break;
                    }
                }
                if failed_this_assert {
                    continue;
                }
                if !la.is_implicit {
                    let msg = la
                        .message
                        .clone()
                        .unwrap_or_else(|| format!("{}", la.condition));
                    let emp_reason = format!(
                        "verified empirically at {total_evals} critical/sample point(s); not universally provable due to {reason}"
                    );
                    if options.strict_asserts && !options.non_fatal {
                        return Err(CompileError::UnverifiableNonGeometricAssert {
                            message: msg,
                            reason: emp_reason,
                            span: la.span,
                        });
                    }
                    warnings.push(VerifyWarning {
                        kind: VerifyWarningKind::UnverifiableNonGeometricAssert,
                        message: format!(
                            "Assertion '{msg}' {emp_reason}"
                        ),
                        span: la.span,
                    });
                }
                continue;
            }
        }

        if (non_geom_reason.is_some() || has_unbounded) && state_assignments.len() > 1 {
            for assignment in &state_assignments {
                if let Some((msg, details)) = check_concrete_witness(
                    la,
                    &cone,
                    &cone_pos,
                    &default_region,
                    default_pt,
                    vp_range,
                    uses_w,
                    uses_h,
                    assignment,
                    expanded,
                    graph,
                    initial_values,
                )? {
                    emit_violation(msg, details, la.span, options.non_fatal, &mut warnings)?;
                    failed_this_assert = true;
                    break;
                }
            }
            if failed_this_assert {
                continue;
            }
        }

        if !la.is_implicit {
            if let Some(vid) = unbounded_vid {
                let msg = la
                    .message
                    .clone()
                    .unwrap_or_else(|| format!("{}", la.condition));
                let reason = format!(
                    "depends on unbounded numeric/opaque \\state '{}'",
                    vid.port
                );
                if options.strict_asserts && !options.non_fatal {
                    return Err(CompileError::UnverifiableStateBound {
                        message: msg,
                        reason,
                        span: la.span,
                    });
                }
                warnings.push(VerifyWarning {
                    kind: VerifyWarningKind::UnverifiableStateBound,
                    message: format!("Cannot universally verify assertion '{msg}': {reason}"),
                    span: la.span,
                });
            } else if let Some(reason) = non_geom_reason {
                let msg = la
                    .message
                    .clone()
                    .unwrap_or_else(|| format!("{}", la.condition));
                if options.strict_asserts && !options.non_fatal {
                    return Err(CompileError::UnverifiableNonGeometricAssert {
                        message: msg,
                        reason,
                        span: la.span,
                    });
                }
                warnings.push(VerifyWarning {
                    kind: VerifyWarningKind::UnverifiableNonGeometricAssert,
                    message: format!("Cannot universally verify assertion '{msg}': {reason}"),
                    span: la.span,
                });
            }
        }
    }

    Ok(warnings)
}

/// Checks whether a discrete finite-state assignment is compatible with an assertion's enclosing
/// structural `\match` guard.
fn assignment_compatible_with_guard(
    assignment: &[(VarId, Value)],
    guard_id: crate::compiler::match_graph::GuardId,
    expanded: &ExpandedDocument,
) -> bool {
    if guard_id.is_unconditional() {
        return true;
    }
    let Some(guard) = expanded.guards.get(guard_id.0 as usize) else {
        return true;
    };
    for choice in &guard.choices {
        let Some(site) = expanded.match_sites.get(choice.site.0 as usize) else {
            continue;
        };
        let Some(arm) = site.arms.iter().find(|a| a.arm_id == choice.arm) else {
            return false;
        };
        if let crate::compiler::match_graph::ScrutineeKey::StateVar(state_vid) = &site.scrutinee_key
        {
            if let Some((_, val)) = assignment.iter().find(|(v, _)| v == state_vid) {
                let dval = match val {
                    Value::Bool(b) => Some(crate::compiler::match_graph::DiscreteVal::Bool(*b)),
                    Value::Enum { enum_name, variant } => {
                        Some(crate::compiler::match_graph::DiscreteVal::Enum(
                            enum_name.clone(),
                            variant.clone(),
                        ))
                    }
                    _ => None,
                };
                if let Some(dv) = dval {
                    if !arm.matched_values.is_empty() && !arm.matched_values.contains(&dv) {
                        return false;
                    }
                }
            }
        }
    }
    true
}
