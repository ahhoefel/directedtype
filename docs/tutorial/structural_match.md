# Structural Switches & Responsive Layouts (`\match`)

- [Structural \match vs. Value match](#structural-match-vs-value-match)
- [Responsive Breakpoints (std:Media)](#responsive-breakpoints-stdmedia)
- [How Cycle Analysis Works Across Branches](#how-cycle-analysis-works-across-branches)
- [Common Pitfalls](#common-pitfalls)
  - [1. Non-Exhaustive Arms](#1-non-exhaustive-arms)
  - [2. Mismatched Exported Ports Across Arms](#2-mismatched-exported-ports-across-arms)
  - [3. Hidden Cross-Branch Cycles](#3-hidden-cross-branch-cycles)

Value `match` expressions (introduced in [Values, Types, Expressions & Scoping](values_and_expressions.html)) choose between *values* inside a fixed DOM tree. Sometimes changing a number or color isn't enough: you want a narrow screen to stack cards vertically in a `\VStackStretch` while a wide screen arranges them side by side in an `\HStack`, or you want a notification badge or sidebar to disappear completely from the DOM when a condition is `false`.

That is the role of **structural `\match`**—a declarative DOM switch that swaps entire component subtrees while keeping DirectedType's static type checking and single-pass cycle guarantees intact.

## Structural `\match` vs. Value `match`

The leading backslash distinguishes the two forms:

| Feature | Value `match` | Structural `\match` |
| :--- | :--- | :--- |
| **Position** | Inside an expression (`\let c = match ...`) | Inside a document or component body (element position) |
| **Arm bodies** | Value expressions (`#2563eb`, `12px`, `width / 2`) | Elements (`\Banner`), element blocks (`{ ... }`), or empty (`{}`) |
| **Effect** | Computes a property value on an existing node | Activates one DOM subtree and deactivates all other arms |
| **Can be `\let`-bound?** | Yes (binds the computed value) | Yes (`\let panel = \match ...` binds a slot exposing shared ports) |

Like value `match`, structural `\match` supports matching an enum or boolean scrutinee (`\match expr { ... }`), `|` OR-patterns, `_` wildcards, and boolean-guard blocks (`\match { cond => ..., _ => ... }`). Use `{}` as an arm body to render nothing—ideal for optional banners, badges, and collapsible details:

```dt
\use std:layout/VStackStretch
\use std:layout/ZStack
\use std:layout/Pad

\env font = \Font(family: "Arial", size: 9.5pt, color: #1e293b);

\Component StatusCard(
    x: Distance,
    y: Distance,
    width: Distance,
    title: String,
    show_warning: Boolean,
    env font: Font
) {
    \alias height = root.height;
    \let root = \ZStack(x, y, width) {
        \Rect(height: parent.height, color: #ffffff, border_color: #cbd5e1, border_width: 1px, radius: 8px)
        \Pad(padding: 12px) {
            \VStackStretch(gap: 8px) {
                \Text(font: \Font(weight: 700, color: #0f172a)) { \(title) }

                // Optional warning strip: omitted completely when show_warning is false
                \match show_warning {
                    true => \ZStack {
                        \Rect(height: parent.height, color: #fef3c7, border_color: #f59e0b, border_width: 1px, radius: 6px)
                        \Pad(padding: 8px) {
                            \Text(font: \Font(size: 8.5pt, color: #92400e)) {
                                Warning: disk usage above 90%.
                            }
                        }
                    },
                    false => {},
                }

                \Text(font: \Font(size: 9pt, color: #475569)) { All services healthy. }
            }
        }
    }
}

\VStackStretch(x: 0, y: 0, width: 280px, gap: 10px) {
    \StatusCard(title: "Node A", show_warning: true)
    \StatusCard(title: "Node B", show_warning: false)
}
```

<img src="images/structural_match/example_1.png" alt="Example 1" width="316" height="178">

Notice that on Node B (`show_warning: false`), the empty arm `{}` contributes zero children to `VStackStretch`, so `"All services healthy."` sits right below `"Node B"` without leaving a double gap.

## Responsive Breakpoints (`std:Media`)

The standard library provides **`std:Media`** (`components/Media.dt`) with two standard viewport classification enums:

* **`WindowClass`** — `Compact`, `Medium`, `Expanded`
* **`Orientation`** — `Portrait`, `Landscape`

A clean responsive pattern is to derive an environmental `WindowClass` (or custom tier enum) once from `window.width`, then switch layouts anywhere in the tree with `\match`:

```dt
\use { WindowClass, Orientation } from std:Media

\env screen: WindowClass = match {
    window.width < 600px => WindowClass.Compact,
    window.width < 960px => WindowClass.Medium,
    _ => WindowClass.Expanded,
};

\env orientation: Orientation = window.width >= window.height
    ? Orientation.Landscape
    : Orientation.Portrait;
```

You can also switch on `window.is_print` (`\match window.is_print { true => ..., false => ... }`) to strip interactive chrome (navbars, search boxes, buttons) and substitute print-optimized headers when compiling to PDF.

Below, the same `\ResponsiveBoard` component switches between a stacked `VStackStretch` layout when `Compact` and a two-column `HSplit` layout when `Expanded`:

```dt
\use { WindowClass } from std:Media
\use std:layout/VStackStretch
\use std:layout/HSplit
\use std:layout/ZStack
\use std:layout/Pad

\env font = \Font(family: "Arial", size: 9pt, color: #1e293b);

\Component Tile(x: Distance, y: Distance, width: Distance, title: String, accent: Color, env font: Font) {
    \alias height = root.height;
    \let root = \ZStack(x, y, width) {
        \Rect(height: parent.height, color: #f8fafc, border_color: accent, border_width: 1.5px, radius: 6px)
        \Pad(padding: 8px) {
            \Text(font: \Font(weight: 700, color: accent)) { \(title) }
        }
    }
}

\Component ResponsiveBoard(
    x: Distance,
    y: Distance,
    width: Distance,
    cls: WindowClass = width < 240px ? WindowClass.Compact : WindowClass.Expanded,
    env font: Font
) {
    \alias height = body.height;

    \let body = \match cls {
        WindowClass.Compact => \VStackStretch(x, y, width, gap: 8px) {
            \Tile(title: "Primary Column", accent: #2563eb)
            \Tile(title: "Sidebar Panel",  accent: #0d9488)
        },
        WindowClass.Medium | WindowClass.Expanded => \HSplit(x, y, width, gap: 10px) {
            \Tile(title: "Primary Column", accent: #2563eb)
            \Tile(title: "Sidebar Panel",  accent: #0d9488)
        },
    };
}

\VStackStretch(x: 0, y: 0, width: 340px, gap: 14px) {
    \Text(font: \Font(weight: 700, color: #475569)) { Compact (180px) -> VStackStretch }
    \ResponsiveBoard(width: 180px)

    \Text(font: \Font(weight: 700, color: #475569)) { Expanded (340px) -> HSplit }
    \ResponsiveBoard(width: 340px)
}
```

<img src="images/structural_match/example_2.png" alt="Example 2" width="376" height="177">

## How Cycle Analysis Works Across Branches

If a document has 1 responsive breakpoint (`3` arms) and 20 interactive widgets toggling badges or icons (`2` arms each), there are $3 \times 2^{20} = 3{,}145{,}728$ reachable branch combinations. Naive compilers that expand and check every combination blow up immediately.

DirectedType avoids combinatorial explosion while remaining **100% sound** across all reachable branch combinations:

1. **Linear-Size Tagged Union Graph ($G_\cup$):** Every arm of every `\match` is expanded **once**, with each node and edge tagged by its conjunctive path guard.
   * Single-root and `\let`-bound matches wire through a single **Slot Proxy** node whose outbound ports multiplex (`mux`) over the arms.
   * Consecutive optional/variable-arity siblings (`true => \Banner, false => {}`) wire through **$O(N)$ Sibling Relay Chains** so `prev.*` and `children.*` aggregations stay strictly linear instead of multiplying across optional siblings.
2. **SCC Localization (Tarjan's Algorithm):** DirectedType runs Tarjan's Strongly Connected Components (SCC) algorithm on $G_\cup$ in linear time.
   * Any cycle in *any* reachable branch combination must stay inside a single non-trivial SCC.
   * Same-direction DOM swaps (such as toggling badges, icons, or warnings) create **zero** non-trivial SCCs and are proven cycle-free in linear time with zero combination enumeration.
   * Direction-flipping matches in independent regions (for example, swapping `\VStack` and `\HStack` in separate panels) land in separate SCCs and are verified independently—additive work instead of multiplicative.
   * Only when multiple switches are genuinely entangled in the same SCC does the compiler recursively split on scrutinees within that SCC (respecting geometric viewport domains so impossible combinations like `width < 600px && width >= 960px` are pruned).
3. **Unified Active-Arm Gating at Runtime:** Rather than storing $2^N$ pre-compiled schedules, the evaluator runs a single gated DAG schedule (plus tiny per-SCC local mini-schedules for direction-flipping SCCs), skipping inactive arms and only re-evaluating dirty active nodes when state or viewport size changes.

## Common Pitfalls

### 1. Non-Exhaustive Arms

Every structural `\match` must cover all possible values of its scrutinee (every variant of an `\Enum`, both `true` and `false` for a `Boolean`, or a `_` catch-all arm):

```dt
\use { WindowClass } from std:Media

\let cls = WindowClass.Compact;

\match cls {
    WindowClass.Compact => \Rect(x: 0, y: 0, width: 40px, height: 20px, color: #2563eb),
}
```

```text
Compile error: Non-exhaustive structural \match: missing pattern(s): WindowClass.Medium, WindowClass.Expanded (5:1)
```

### 2. Mismatched Exported Ports Across Arms

When a `\let`-bound `\match` (or a sibling read via `prev.<port>`) is referenced from outside the `\match`, every arm that can reach that read must expose that port with a compatible static type. For instance, if arm A renders a `\Rect` with `height` and arm B renders a custom component that forgets to expose `\alias height`, reading `slot.height` fails at compile time.

### 3. Hidden Cross-Branch Cycles

If arm A pushes `width` top-down while arm B derives `width` bottom-up, make sure the surrounding parent/child equations don't form a cycle under *either* arm—DirectedType's SCC verifier checks all reachable combinations statically at compile time:

```dt
\Component BadFlip(x: Distance = 0px, y: Distance = 0px, flag: Boolean = true) {
    \let a = \match flag {
        true => \Rect(x, y, width: b.width, height: 20px, color: #2563eb),
        false => \Rect(x, y, width: 40px, height: 20px, color: #2563eb),
    };
    \let b = \Rect(x, y: 30px, width: a.width, height: 20px, color: #0d9488);
}

\BadFlip
```

```text
Compile error: Cyclic layout dependency in structural \match combination:
     __MatchSlot#1.width (2:14)
  -> Rect#4.width (6:14)
  -> Rect#2.width (3:17)
  -> __MatchSlot#1.width (2:14)
  Active match conditions: __node_0.flag = true, viewport: w ∈ [0px, ∞)
```

Even if `flag` starts `false`, the compiler catches that `flag == true` creates a cycle between `a.width` and `b.width` before the app ever runs.

---

With `\Expr` and structural `\match`, your layouts can adapt structurally to viewport size and state. Next, we'll bring state and layout changes to life with time, easing curves, springs, and timers.
