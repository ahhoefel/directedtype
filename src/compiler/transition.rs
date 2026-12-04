//! Declarative `\Transition` physics, curve easing, Oklab color interpolation, and runtime state.

use crate::compiler::error::CompileError;
use crate::compiler::graph::VarId;
use crate::compiler::value::Value;
use crate::span::Span;
use std::collections::{HashMap, HashSet};

/// Unique runtime identity for a `\Transition` expression site inside a specific DAG variable.
pub type TransitionKey = (VarId, Span);

/// Interruption policy for curve-based `\Transition(target, duration, easing, interrupt)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterruptMode {
    /// Scales the new leg's duration proportionally to the fraction of remaining distance
    /// relative to the interrupted leg's full span (clamped to `[0, 1]`).
    Proportional,
    /// Always animates over the full configured `duration` from the current value to the new target.
    Fixed,
}

impl InterruptMode {
    pub fn from_variant(variant: &str) -> Option<Self> {
        match variant {
            "Proportional" => Some(Self::Proportional),
            "Fixed" => Some(Self::Fixed),
            _ => None,
        }
    }
}

/// Evaluates a standard CSS cubic-bezier easing curve `cubic-bezier(x1, y1, x2, y2)` at `t ∈ [0, 1]`.
///
/// Solves `B_x(u) = t` via Newton-Raphson with bisection fallback, then returns `B_y(u)`.
pub fn eval_cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64, t: f64) -> f64 {
    if !t.is_finite() || t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let x1 = x1.clamp(0.0, 1.0);
    let x2 = x2.clamp(0.0, 1.0);
    if (x1 - y1).abs() < 1e-9 && (x2 - y2).abs() < 1e-9 {
        return t;
    }

    // B(u) = ((a*u + b)*u + c)*u
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;

    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;

    let sample_x = |u: f64| ((ax * u + bx) * u + cx) * u;
    let sample_dx = |u: f64| (3.0 * ax * u + 2.0 * bx) * u + cx;
    let sample_y = |u: f64| ((ay * u + by) * u + cy) * u;

    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut u = t;

    for _ in 0..8 {
        let x = sample_x(u) - t;
        if x.abs() < 1e-7 {
            return sample_y(u);
        }
        if x > 0.0 {
            hi = u;
        } else {
            lo = u;
        }
        let dx = sample_dx(u);
        if dx.abs() > 1e-6 {
            let next = u - x / dx;
            if next > lo && next < hi {
                u = next;
                continue;
            }
        }
        u = 0.5 * (lo + hi);
    }

    // Bisection refinement if needed
    for _ in 0..12 {
        let x = sample_x(u) - t;
        if x.abs() < 1e-7 {
            break;
        }
        if x > 0.0 {
            hi = u;
        } else {
            lo = u;
        }
        u = 0.5 * (lo + hi);
    }

    sample_y(u)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionKind {
    Distance,
    Float,
    Color,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransitionVec {
    pub kind: TransitionKind,
    pub c: [f64; 4],
}

impl TransitionVec {
    pub fn from_value(val: &Value) -> Option<Self> {
        match val {
            Value::Distance(d) => Some(Self {
                kind: TransitionKind::Distance,
                c: [*d, 0.0, 0.0, 0.0],
            }),
            Value::Float(f) => Some(Self {
                kind: TransitionKind::Float,
                c: [*f, 0.0, 0.0, 0.0],
            }),
            Value::Integer(i) => Some(Self {
                kind: TransitionKind::Float,
                c: [*i as f64, 0.0, 0.0, 0.0],
            }),
            Value::Color(hex) => {
                let oklab = parse_hex_to_oklab(hex)?;
                Some(Self {
                    kind: TransitionKind::Color,
                    c: oklab,
                })
            }
            _ => None,
        }
    }

    pub fn to_value(&self) -> Value {
        match self.kind {
            TransitionKind::Distance => Value::Distance(self.c[0]),
            TransitionKind::Float => Value::Float(self.c[0]),
            TransitionKind::Color => Value::Color(oklab_to_hex(self.c)),
        }
    }

    fn dims(&self) -> usize {
        match self.kind {
            TransitionKind::Distance | TransitionKind::Float => 1,
            TransitionKind::Color => 4,
        }
    }

    fn dist(&self, other: &Self) -> f64 {
        let mut sum = 0.0;
        for i in 0..self.dims() {
            let d = self.c[i] - other.c[i];
            sum += d * d;
        }
        sum.sqrt()
    }

    fn approx_eq(&self, other: &Self) -> bool {
        if self.kind != other.kind {
            return false;
        }
        let eps = match self.kind {
            TransitionKind::Distance => 1e-4,
            TransitionKind::Float | TransitionKind::Color => 1e-6,
        };
        for i in 0..self.dims() {
            if (self.c[i] - other.c[i]).abs() > eps {
                return false;
            }
        }
        true
    }

    fn lerp(&self, other: &Self, p: f64) -> Self {
        let mut out = [0.0; 4];
        for i in 0..self.dims() {
            out[i] = self.c[i] + (other.c[i] - self.c[i]) * p;
        }
        Self {
            kind: self.kind,
            c: out,
        }
    }

    fn settle_thresholds(&self) -> (f64, f64) {
        match self.kind {
            TransitionKind::Distance => (0.05, 0.5),
            TransitionKind::Float | TransitionKind::Color => (1e-4, 1e-3),
        }
    }
}

#[derive(Debug, Clone)]
pub enum TransitionModeState {
    Curve {
        from: TransitionVec,
        elapsed_us: i64,
        duration_us: i64,
    },
    Spring {
        velocity: [f64; 4],
    },
}

#[derive(Debug, Clone)]
pub struct TransitionState {
    pub current: TransitionVec,
    pub target: TransitionVec,
    pub active: bool,
    pub mode: TransitionModeState,
}

impl TransitionState {
    fn resting_curve(target: TransitionVec) -> Self {
        Self {
            current: target,
            target,
            active: false,
            mode: TransitionModeState::Curve {
                from: target,
                elapsed_us: 0,
                duration_us: 0,
            },
        }
    }

    fn resting_spring(target: TransitionVec) -> Self {
        Self {
            current: target,
            target,
            active: false,
            mode: TransitionModeState::Spring { velocity: [0.0; 4] },
        }
    }
}

/// Exact analytical step of a 1D damped harmonic oscillator toward `0` over `dt_s` seconds.
///
/// Returns `(next_displacement, next_velocity)`.
fn step_spring_1d(y0: f64, v0: f64, dt_s: f64, duration_s: f64, bounce: f64) -> (f64, f64) {
    if dt_s <= 0.0 || duration_s <= 0.0 {
        return (y0, v0);
    }
    let bounce = bounce.clamp(-0.95, 0.95);
    let omega0 = std::f64::consts::TAU / duration_s;
    let zeta = if bounce >= 0.0 {
        1.0 - bounce
    } else {
        1.0 / (1.0 + bounce)
    };

    if (zeta - 1.0).abs() < 1e-5 {
        // Critically damped
        let decay = (-omega0 * dt_s).exp();
        let b = v0 + omega0 * y0;
        let y = decay * (y0 + b * dt_s);
        let v = decay * (v0 - omega0 * b * dt_s);
        (y, v)
    } else if zeta < 1.0 {
        // Underdamped (bouncy)
        let omega_d = omega0 * (1.0 - zeta * zeta).sqrt();
        let decay = (-zeta * omega0 * dt_s).exp();
        let a = y0;
        let b = (v0 + zeta * omega0 * y0) / omega_d;
        let cos_t = (omega_d * dt_s).cos();
        let sin_t = (omega_d * dt_s).sin();
        let y = decay * (a * cos_t + b * sin_t);
        let v = decay
            * ((b * omega_d - a * zeta * omega0) * cos_t
                - (a * omega_d + b * zeta * omega0) * sin_t);
        (y, v)
    } else {
        // Overdamped
        let gamma = omega0 * (zeta * zeta - 1.0).sqrt();
        let r1 = -zeta * omega0 + gamma;
        let r2 = -zeta * omega0 - gamma;
        let c1 = (v0 - r2 * y0) / (r1 - r2);
        let c2 = y0 - c1;
        let e1 = (r1 * dt_s).exp();
        let e2 = (r2 * dt_s).exp();
        let y = c1 * e1 + c2 * e2;
        let v = c1 * r1 * e1 + c2 * r2 * e2;
        (y, v)
    }
}

/// Persistent per-document store of `\Transition` runtime states.
#[derive(Debug, Clone, Default)]
pub struct TransitionStore {
    states: HashMap<TransitionKey, TransitionState>,
}

impl TransitionStore {
    pub fn new() -> Self {
        Self {
            states: HashMap::new(),
        }
    }

    pub fn has_active(&self) -> bool {
        self.states.values().any(|s| s.active)
    }

    pub fn active_var_ids(&self) -> HashSet<VarId> {
        self.states
            .iter()
            .filter_map(|((var_id, _), s)| if s.active { Some(*var_id) } else { None })
            .collect()
    }

    pub fn evaluate_curve<F>(
        &mut self,
        key: TransitionKey,
        is_initial: bool,
        dt_us: i64,
        target: TransitionVec,
        duration_us: i64,
        interrupt: InterruptMode,
        eval_easing: F,
    ) -> Result<Value, CompileError>
    where
        F: FnOnce(f64) -> Result<f64, CompileError>,
    {
        if is_initial || duration_us <= 0 {
            let state = TransitionState::resting_curve(target);
            self.states.insert(key, state);
            return Ok(target.to_value());
        }

        let state = self
            .states
            .entry(key)
            .or_insert_with(|| TransitionState::resting_curve(target));

        // If type changed or switched from Spring to Curve, reset cleanly
        if state.current.kind != target.kind
            || !matches!(state.mode, TransitionModeState::Curve { .. })
        {
            *state = TransitionState::resting_curve(target);
            return Ok(target.to_value());
        }

        // Detect target change -> start or retarget transition seamlessly from `state.current`
        if !state.target.approx_eq(&target) {
            let (prev_from, was_active) = match state.mode {
                TransitionModeState::Curve { from, .. } => (from, state.active),
                _ => (state.current, false),
            };
            let eff_duration_us = if was_active && interrupt == InterruptMode::Proportional {
                let prev_span = prev_from.dist(&state.target);
                let new_span = state.current.dist(&target);
                if prev_span > 1e-9 {
                    let ratio = (new_span / prev_span).clamp(0.0, 1.0);
                    ((duration_us as f64) * ratio).round() as i64
                } else {
                    duration_us
                }
            } else {
                duration_us
            };

            if eff_duration_us <= 0 {
                state.current = target;
                state.target = target;
                state.active = false;
                state.mode = TransitionModeState::Curve {
                    from: target,
                    elapsed_us: 0,
                    duration_us: 0,
                };
            } else {
                state.mode = TransitionModeState::Curve {
                    from: state.current,
                    elapsed_us: 0,
                    duration_us: eff_duration_us,
                };
                state.target = target;
                state.active = true;
            }
        }

        // Advance active transition if dt_us > 0
        if state.active && dt_us > 0 {
            if let TransitionModeState::Curve {
                from,
                ref mut elapsed_us,
                duration_us: leg_dur,
            } = state.mode
            {
                *elapsed_us = elapsed_us.saturating_add(dt_us);
                if *elapsed_us >= leg_dur {
                    state.current = state.target;
                    state.active = false;
                } else {
                    let t = (*elapsed_us as f64) / (leg_dur as f64);
                    let p = eval_easing(t)?;
                    state.current = from.lerp(&state.target, p);
                }
            }
        }

        Ok(state.current.to_value())
    }

    pub fn evaluate_spring(
        &mut self,
        key: TransitionKey,
        is_initial: bool,
        dt_us: i64,
        target: TransitionVec,
        duration_us: i64,
        bounce: f64,
    ) -> Value {
        if is_initial || duration_us <= 0 {
            let state = TransitionState::resting_spring(target);
            self.states.insert(key, state);
            return target.to_value();
        }

        let state = self
            .states
            .entry(key)
            .or_insert_with(|| TransitionState::resting_spring(target));

        if state.current.kind != target.kind
            || !matches!(state.mode, TransitionModeState::Spring { .. })
        {
            *state = TransitionState::resting_spring(target);
            return target.to_value();
        }

        // Target change: preserve both `state.current` AND `velocity` seamlessly!
        if !state.target.approx_eq(&target) {
            state.target = target;
            state.active = true;
        }

        if state.active && dt_us > 0 {
            if let TransitionModeState::Spring { ref mut velocity } = state.mode {
                let dt_s = (dt_us as f64) / 1_000_000.0;
                let duration_s = (duration_us as f64) / 1_000_000.0;
                let (eps_x, eps_v) = state.current.settle_thresholds();
                let mut settled = true;
                for i in 0..state.current.dims() {
                    let y0 = state.current.c[i] - state.target.c[i];
                    let v0 = velocity[i];
                    let (y1, v1) = step_spring_1d(y0, v0, dt_s, duration_s, bounce);
                    state.current.c[i] = state.target.c[i] + y1;
                    velocity[i] = v1;
                    if y1.abs() > eps_x || v1.abs() > eps_v {
                        settled = false;
                    }
                }
                if settled {
                    state.current = state.target;
                    *velocity = [0.0; 4];
                    state.active = false;
                }
            }
        }

        state.current.to_value()
    }
}

// ============================================================================
// Perceptual Oklab <-> Hex sRGB Color Conversion
// ============================================================================

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn parse_hex_to_oklab(hex: &str) -> Option<[f64; 4]> {
    let s = hex.strip_prefix('#').unwrap_or(hex);
    let (r, g, b, a) = match s.len() {
        3 => {
            let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
            (r, g, b, 255)
        }
        4 => {
            let r = u8::from_str_radix(&s[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&s[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&s[2..3], 16).ok()? * 17;
            let a = u8::from_str_radix(&s[3..4], 16).ok()? * 17;
            (r, g, b, a)
        }
        6 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            (r, g, b, 255)
        }
        8 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            let a = u8::from_str_radix(&s[6..8], 16).ok()?;
            (r, g, b, a)
        }
        _ => return None,
    };

    let rl = srgb_to_linear(r as f64 / 255.0);
    let gl = srgb_to_linear(g as f64 / 255.0);
    let bl = srgb_to_linear(b as f64 / 255.0);

    let l = (0.4122214708 * rl + 0.5363325363 * gl + 0.0514459929 * bl).cbrt();
    let m = (0.2119034982 * rl + 0.6806995451 * gl + 0.1073969566 * bl).cbrt();
    let s_lms = (0.0883024619 * rl + 0.2817188376 * gl + 0.6299787005 * bl).cbrt();

    let big_l = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s_lms;
    let lab_a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s_lms;
    let lab_b = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s_lms;

    Some([big_l, lab_a, lab_b, a as f64 / 255.0])
}

fn oklab_to_hex(oklab: [f64; 4]) -> String {
    let [big_l, lab_a, lab_b, alpha] = oklab;
    let l = (big_l + 0.3963377774 * lab_a + 0.2158037573 * lab_b).powi(3);
    let m = (big_l - 0.1055613458 * lab_a - 0.0638541728 * lab_b).powi(3);
    let s = (big_l - 0.0894841775 * lab_a - 1.2914855480 * lab_b).powi(3);

    let rl = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
    let gl = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
    let bl = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;

    let r = (linear_to_srgb(rl) * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = (linear_to_srgb(gl) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = (linear_to_srgb(bl) * 255.0).round().clamp(0.0, 255.0) as u8;
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round().clamp(0.0, 255.0) as u8;

    if a == 255 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }
}
