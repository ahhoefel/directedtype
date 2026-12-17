# Expressions as Properties (`\Expr`)

- [Zero-Parameter & Parameterized \Expr](#zero-parameter--parameterized-expr)
- [Passing & Exporting Expressions](#passing--exporting-expressions)
- [Dual-Scope Capture (outer. vs. Evaluation Site)](#dual-scope-capture-outer-vs-evaluation-site)
- [Combining \Expr with match](#combining-expr-with-match)

As layouts grow, you often find yourself repeating the same formula across components—a sibling flow rule like `prev ? prev.bottom + gap : top`, a severity-to-color lookup, a responsive width curve, or an animation easing curve. Because DirectedType builds a static single-pass DAG, you want to factor those formulas out without giving up compile-time type checking or cycle verification.

DirectedType solves this with **`\Expr`**—a first-class reusable expression value (of type `Expr`) that can be stored in `\let`, passed as a component parameter, exposed through `\alias`, and evaluated in the caller's DAG.

## Zero-Parameter & Parameterized `\Expr`

An `\Expr` definition has two forms:

```dt
// 1. Zero-parameter \Expr: no parameter list before `{ ... }`
\let vertical_flow_y: Expr = \Expr { prev ? prev.bottom + gap : top };

// 2. Parameterized \Expr: typed parameters with optional `= default` values
\let clamped_ratio: Expr = \Expr(ratio: Float, min_w: Distance = 60px) {
    max(parent.width * ratio, min_w)
};
```

Evaluate an `\Expr` by calling it like a function—`vertical_flow_y()`, `clamped_ratio(0.5)`, or `clamped_ratio(0.5, 100px)`. At expansion time, DirectedType inlines the `\Expr` body directly into the evaluation site's DAG, so type checking, dimensional analysis, and cycle detection apply seamlessly to every call.

Notice how `\Expr` also powers DirectedType's standard easing library (`std:Easing`):

```dt
\use { linear, ease_out, smoothstep } from std:Easing

// Each curve is an `\Expr(t: Float)` returning a `Float` in 0.0..1.0
\let midpoint: Float = smoothstep(0.5);
```

## Passing & Exporting Expressions

Because `Expr` is an ordinary static type, components can accept `Expr` parameters (with optional `\Expr(...)` defaults) to customize sizing, positioning, or timing curves, and can export `Expr` helpers via `\alias`.

Below, `\MetricBar` accepts a `size_fn: Expr` parameter (defaulting to a simple linear formula) and calls `size_fn(step)` inside its own layout to compute each bar's width:

```dt
\use std:layout/VStackStretch

\env font = \Font(family: "Arial", size: 9.5pt, color: #e2e8f0);

\let linear_curve: Expr = \Expr(s: Float) {
    parent.width * 0.18 * s
};

\let quadratic_curve: Expr = \Expr(s: Float) {
    parent.width * 0.05 * s * s
};

\Component MetricBar(
    x: Distance,
    y: Distance,
    width: Distance,
    label: String,
    step: Float,
    color: Color = #38bdf8,
    size_fn: Expr = \Expr(s: Float) { parent.width * 0.15 * s },
    env font: Font
) {
    \alias height = 44px;
    \let bar_w: Distance = clamp(size_fn(step), 32px, width - 20px);

    \Rect(x, y, width, height, color: #0f172a, radius: 6px)
    \Text(x: x + 10px, y: y + 7px) { \(label) }
    \Rect(x: x + 10px, y: y + 24px, width: bar_w, height: 12px, color: color, radius: 4px)
}

\VStackStretch(x: 0, y: 0, width: 320px, gap: 8px) {
    \MetricBar(label: "Step 1 — default (15% * s)",      step: 1, color: #38bdf8)
    \MetricBar(label: "Step 2 — linear_curve (18% * s)", step: 2, color: #818cf8, size_fn: linear_curve)
    \MetricBar(label: "Step 3 — quadratic (5% * s^2)",   step: 3, color: #c084fc, size_fn: quadratic_curve)
    \MetricBar(label: "Step 4 — quadratic (5% * s^2)",   step: 4, color: #f472b6, size_fn: quadratic_curve)
}
```

<img src="images/expressions_as_properties/example_1.png" alt="Example 1" width="356" height="236">

## Dual-Scope Capture (`outer.` vs. Evaluation Site)

An `\Expr` can reference variables from **two distinct scopes** at the same time:

| Reference Form | Resolved Where? | Typical Use |
| :--- | :--- | :--- |
| Unqualified names (`parent.width`, `prev`, `gap`, `top`) | **Evaluation site** (where `expr(...)` is called) | Formulas that adapt to whichever container or sibling calls them (such as `prev ? prev.bottom + gap : top` or `parent.width * ratio`). |
| **`outer.<prop>`** | **Creation site** (where `\Expr { ... }` was defined) | Capturing a component's own parameters or `\let` bindings when exporting an `\Expr` through `\alias` or passing it to a child. |

This dual-scope rule lets a container export a helper `\Expr` that freezes its own configuration via `outer.` while still measuring the caller's `parent.width` dynamically:

```dt
\use std:layout/VStackStretch
\use std:layout/ZStack
\use std:layout/Pad

\env font = \Font(family: "Arial", size: 9pt, color: #0f172a);

\Component ScaleSystem(x: Distance, y: Distance, width: Distance, base_pad: Distance = 24px) {
    // Captures `outer.base_pad` from ScaleSystem (24px),
    // while `parent.width` resolves at whichever box calls `span(...)`.
    \alias span: Expr = \Expr(fraction: Float = 0.5) {
        outer.base_pad + parent.width * fraction
    };

    \alias height = root.height;
    \let root = \ZStack(x, y, width) {
        \Rect(height: parent.height, color: #f8fafc, border_color: #cbd5e1, border_width: 1px, radius: 8px)
        \Pad(padding: 12px) {
            \VStackStretch(gap: 8px) { \Children }
        }
    }
}

\let sys = \ScaleSystem(x: 0, y: 0, width: 300px, base_pad: 24px) {
    \Text(font: \Font(weight: 700, color: #475569)) {
        outer.base_pad (24px) + parent.width * fraction
    }
    \Rect(width: sys.span(0.25), height: 20px, radius: 4px, color: #38bdf8)
    \Rect(width: sys.span(0.50), height: 20px, radius: 4px, color: #2563eb)
    \Rect(width: sys.span(0.75), height: 20px, radius: 4px, color: #1d4ed8)
};
```

<img src="images/expressions_as_properties/example_2.png" alt="Example 2" width="336" height="153">

Because `outer.base_pad` binds to `ScaleSystem`'s `base_pad` and `parent.width` binds to the inner padded `VStackStretch`'s width (`276px`), every bar automatically tracks both values reactively in the DAG.

## Combining `\Expr` with `match`

`\Expr` pairs naturally with value `match` expressions—both enum `match` (with bare variant names and `|` OR-patterns) and guard-style boolean `match { ... }`—to build reusable design-system lookup tables and conditional helpers. One `\Expr` can also call another `\Expr`:

```dt
\use std:layout/HStack
\use std:layout/ZStack
\use std:layout/Center

\env font = \Font(family: "Arial", size: 9.5pt, weight: 700, color: #ffffff);

\Enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

// Enum match inside \Expr
\let severity_color: Expr = \Expr(level: Severity) {
    match level {
        Low => #0284c7,
        Medium => #d97706,
        High | Critical => #dc2626,
    }
};

// Boolean guard match inside \Expr, calling `severity_color`
\let score_color: Expr = \Expr(score: Float) {
    match {
        score < 40.0 => severity_color(Severity.Low),
        score < 75.0 => severity_color(Severity.Medium),
        _ => severity_color(Severity.Critical),
    }
};

\Component ScorePill(x: Distance, y: Distance, label: String, score: Float, env font: Font) {
    \alias width = 76px;
    \alias height = 28px;
    \ZStack(x, y, width, height) {
        \Rect(color: score_color(score), radius: 14px)
        \Center { \Text { \(label) } }
    }
}

\HStack(x: 0, y: 0, gap: 10px) {
    \ScorePill(label: "22%", score: 22.0)
    \ScorePill(label: "58%", score: 58.0)
    \ScorePill(label: "91%", score: 91.0)
}
```

<img src="images/expressions_as_properties/example_3.png" alt="Example 3" width="284" height="64">

---

While `\Expr` and value `match` compute *values* dynamically inside a fixed DOM tree, sometimes you want to swap entire *DOM subtrees* based on viewport size, print mode, or reactive state. That is the job of structural `\match`, which we explore next.
