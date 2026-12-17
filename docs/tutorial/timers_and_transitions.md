# Timers, Transitions & Animation

- [The Duration Type](#the-duration-type)
- [Declarative Transitions (\Transition)](#declarative-transitions-transition)
  - [Timing Curves (std:Easing & Custom \Expr)](#timing-curves-stdeasing--custom-expr)
  - [Mid-Flight Interruption (InterruptMode)](#mid-flight-interruption-interruptmode)
  - [Velocity-Preserving Springs (duration + bounce)](#velocity-preserving-springs-duration--bounce)
- [Explicit Timers (\Timer & \IndefiniteTimer)](#explicit-timers-timer--indefinitetimer)
  - [Fixed-Duration \Timer](#fixed-duration-timer)
  - [Continuous \IndefiniteTimer](#continuous-indefinitetimer)
  - [\let Timers vs. \state Timers](#let-timers-vs-state-timers)

Because every visual property in DirectedType is a reactive node in the layout DAG, animation doesn't require an imperative animation loop or manual tween bookkeeping. You declare how values move through time—either **declaratively** with `\Transition` whenever a target expression changes, or **explicitly** with frame-driven `\Timer` and `\IndefiniteTimer` clocks.

## The `Duration` Type

Time intervals have their own static type, **`Duration`**, stored at exact microsecond precision:

* **Units:** `s` (seconds, up to 6 fractional digits) and `ms` (milliseconds, up to 3 fractional digits). The literal `0` is polymorphic with `Duration`.
* **Dimensional arithmetic:** `Duration ± Duration -> Duration`, `Duration * Float` / `Duration / Float -> Duration`, and `Duration / Duration -> Float` (yielding a unitless progress ratio).
* **Conversions:** `.to_seconds()` and `.to_ms()` extract the numeric `Float` value for display or math functions.

```dt
\let fast: Duration = 180ms;
\let slow: Duration = 0.6s;
\let total: Duration = fast + slow;       // 780ms
\let ratio: Float = fast / slow;          // 0.3
\let label_ms: String = fast.to_ms().to_fixed(0) + "ms";
```

## Declarative Transitions (`\Transition`)

`\Transition` is a built-in value node that smoothly interpolates any reactive **`Distance`**, **`Float`**, or **`Color`** target expression whenever its value changes. On the initial frame, `\Transition` starts right at `target`; whenever a `\state` change, hover, or layout update moves `target` to a new value, `\Transition` animates from its current live value to the new target automatically.

`\Transition` has two families of overloads—**timing curves** and **velocity-preserving springs**:

### Timing Curves (`std:Easing` & Custom `\Expr`)

The curve overloads take `(target, duration, easing, interrupt)`:

| Port | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `target` | `Distance`, `Float`, or `Color` | *(required)* | Reactive destination expression to animate toward. |
| `duration` | `Duration` | *(required)* | Full duration of the transition. |
| `easing` | `Expr` | *(required)* | Timing function `\Expr(t: Float)` mapping normalized time `t` (`0.0..1.0`) to progress. |
| `interrupt` | `InterruptMode` | `InterruptMode.Proportional` | How mid-flight target changes compute the new transition duration. |

The standard library module **`std:Easing`** (`components/Easing.dt`) exports seven ready-made curves: `linear`, `ease`, `ease_in`, `ease_out`, `ease_in_out`, `smoothstep`, and `back_out`. You can also write your own custom `\Expr(t: Float)` using `cubic_bezier(x1, y1, x2, y2, t)` or any math expression:

```dt
\use { ease_out, back_out } from std:Easing

\Component AnimatedToggle(x: Distance = 0px, y: Distance = 0px) {
    \state active: Boolean = false;

    // Smoothly animate Distance and Color targets when `active` changes
    \let knob_x: Distance = \Transition(
        target: active ? x + 28px : x + 4px,
        duration: 240ms,
        easing: back_out
    );
    \let track_color: Color = \Transition(
        target: active ? #2563eb : #cbd5e1,
        duration: 200ms,
        easing: ease_out
    );

    \Rect(x, y, width: 52px, height: 28px, radius: 14px, color: track_color)
    \Rect(x: knob_x, y: y + 4px, width: 20px, height: 20px, radius: 10px, color: #ffffff)
}

\AnimatedToggle
```

Here is how three of `std:Easing`'s curves (`linear`, `ease_in_out`, and `back_out`, which overshoots past `1.0`) shape progress `f(t)` over normalized time `t`:

```dt
\use { linear, ease_in_out, back_out } from std:Easing
\use std:layout/HStack

\env font = \Font(family: "Arial", size: 8.5pt, weight: 600, color: #475569);

\Component CurvePlot(x: Distance, y: Distance, title: String, curve: Expr, accent: Color, env font: Font) {
    \alias width = 96px;
    \alias height = 94px;

    \let gx = x + 6px;
    \let gy = y + 18px;
    \let gw = 84px;
    \let gh = 56px;

    \Text(x: gx, y: y) { \(title) }
    \Rect(x: gx, y: gy, width: gw, height: gh, color: #f8fafc, border_color: #cbd5e1, border_width: 1px, radius: 4px)

    // Sample the easing curve across 8 segments
    \let y0 = gy + gh - curve(0.0)   * gh;
    \let y1 = gy + gh - curve(0.125) * gh;
    \let y2 = gy + gh - curve(0.25)  * gh;
    \let y3 = gy + gh - curve(0.375) * gh;
    \let y4 = gy + gh - curve(0.5)   * gh;
    \let y5 = gy + gh - curve(0.625) * gh;
    \let y6 = gy + gh - curve(0.75)  * gh;
    \let y7 = gy + gh - curve(0.875) * gh;
    \let y8 = gy + gh - curve(1.0)   * gh;

    \Line(x1: gx + gw * 0.0,   y1: y0, x2: gx + gw * 0.125, y2: y1, thickness: 2px, color: accent, cap: LineCap.Round)
    \Line(x1: gx + gw * 0.125, y1: y1, x2: gx + gw * 0.25,  y2: y2, thickness: 2px, color: accent, cap: LineCap.Round)
    \Line(x1: gx + gw * 0.25,  y1: y2, x2: gx + gw * 0.375, y2: y3, thickness: 2px, color: accent, cap: LineCap.Round)
    \Line(x1: gx + gw * 0.375, y1: y3, x2: gx + gw * 0.5,   y2: y4, thickness: 2px, color: accent, cap: LineCap.Round)
    \Line(x1: gx + gw * 0.5,   y1: y4, x2: gx + gw * 0.625, y2: y5, thickness: 2px, color: accent, cap: LineCap.Round)
    \Line(x1: gx + gw * 0.625, y1: y5, x2: gx + gw * 0.75,  y2: y6, thickness: 2px, color: accent, cap: LineCap.Round)
    \Line(x1: gx + gw * 0.75,  y1: y6, x2: gx + gw * 0.875, y2: y7, thickness: 2px, color: accent, cap: LineCap.Round)
    \Line(x1: gx + gw * 0.875, y1: y7, x2: gx + gw * 1.0,   y2: y8, thickness: 2px, color: accent, cap: LineCap.Round)
}

\HStack(x: 0, y: 0, gap: 14px) {
    \CurvePlot(title: "linear",      curve: linear,      accent: #64748b)
    \CurvePlot(title: "ease_in_out", curve: ease_in_out, accent: #2563eb)
    \CurvePlot(title: "back_out",    curve: back_out,    accent: #7c3aed)
}
```

<img src="images/timers_and_transitions/example_1.png" alt="Example 1" width="364" height="122">

### Mid-Flight Interruption (`InterruptMode`)

When a user hovers and quickly unhovers—or rapidly clicks a toggle—`target` changes before the active transition finishes:

* **`InterruptMode.Proportional`** *(default)* — scales the new duration proportionally to the distance already traveled. If a `400ms` animation reverses at 25% progress, the return trip takes `100ms` instead of feeling sluggish.
* **`InterruptMode.Fixed`** — always runs the new transition for the full declared `duration` from the current interrupted position.

### Velocity-Preserving Springs (`duration` + `bounce`)

For physical, gesture-like motion that preserves momentum when interrupted mid-flight, use the **spring overload** `\Transition(target, duration, bounce)`—modeled on a damped harmonic oscillator parameterized by perceptual `duration` and `bounce` in `(-1.0, 1.0)`:

* **`bounce: 0.0`** — critically damped (smooth settle with no overshoot).
* **`bounce > 0.0`** (e.g., `0.3`–`0.5`) — underdamped (lively springy overshoot).
* **`bounce < 0.0`** (e.g., `-0.3`) — overdamped (heavy, cushioned deceleration).

```dt
\Component SpringCard(x: Distance = 0px, y: Distance = 0px) {
    \state expanded: Boolean = false;

    \let card_h: Distance = \Transition(
        target: expanded ? 180px : 72px,
        duration: 420ms,
        bounce: 0.32
    );

    \Rect(x, y, width: 220px, height: card_h, radius: 10px, color: #0f172a)
}

\SpringCard
```

See `examples/transition_gallery.dt` for a live interactive gallery comparing all `std:Easing` curves, `InterruptMode` variants, and spring `bounce` values side by side.

## Explicit Timers (`\Timer` & `\IndefiniteTimer`)

When you need direct access to elapsed time, frame deltas, or continuous procedural motion (such as spinners, waveforms, or live FPS counters), use explicit timers:

### Fixed-Duration `\Timer`

`\Timer(duration: Duration, on_mount: Boolean = true)` runs from `0s` up to `duration` and **automatically unsets itself** once `time >= duration` (releasing the frame loop when finished).

| Port | Type | Description |
| :--- | :--- | :--- |
| `duration` | `Duration` *(input)* | Total duration of the timer. |
| `on_mount` | `Boolean` *(input, default `true`)* | Starts automatically on mount when `true`. |
| `time` | `Duration` *(output)* | Elapsed time since start (`0s..=duration`). |
| `elapsed` | `Float` *(output)* | Normalized progress (`0.0..=1.0`, equal to `time / duration`). |
| `dt` | `Duration` *(output)* | Duration of the most recent frame step. |
| `frames` | `Integer` *(output)* | Number of animation frames elapsed. |

Because a completed `\Timer` unsets itself, guard expressions that read from it with an existence check (`timer ? ... : ...`), just like `prev`:

```dt
\let intro = \Timer(duration: 2s);
\let bar_width: Distance = intro ? intro.elapsed * 300px : 300px;

\Rect(x: 0, y: 0, width: bar_width, height: 12px, radius: 6px, color: #2563eb)
```

### Continuous `\IndefiniteTimer`

`\IndefiniteTimer()` has no end duration and ticks continuously on every frame, exposing `time: Duration`, `dt: Duration`, and `frames: Integer`—ideal for continuous oscillators, loading indicators, or live framerate telemetry (see `examples/timer_fps.dt`):

```dt
\env font = \Font(family: "Arial", size: 11pt, color: #0f172a);

\let clock = \IndefiniteTimer();
\let fps = clock.dt > 0s ? 1s / clock.dt : 0.0;
\let wave_x = 20px + (sin(clock.time.to_seconds() * 3.14159) + 1.0) * 100px;

\Rect(x: wave_x, y: 20px, width: 24px, height: 24px, radius: 12px, color: #38bdf8)
\Text(x: 20px, y: 56px) { FPS: \(fps.to_fixed(1)) }
```

### `\let` Timers vs. `\state` Timers

* Declare a timer with **`\let`** when it should start declaratively on mount (or when a `\match` branch activates) and run automatically without imperative control.
* Declare a timer with **`\state`** (for example, `\state pulse: Timer = ...;`) when a Rust/WebAssembly companion needs to start, restart, or cancel a one-shot animation on demand in response to user events (such as a button ripple or toast dismissal).

---

Now that we've seen how `\Transition` and `\Timer` react to changing values, let's look at how interactive applications drive those changes through `\state`, pointer/keyboard events, and Rust/WebAssembly companions.
