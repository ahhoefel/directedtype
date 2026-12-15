# Modules, Components & Composition Patterns

- [Packages & Modules](#packages--modules)
- [Importing with \use](#importing-with-use)
- [Visibility (\export and \private)](#visibility-export-and-private)
- [Component Overloading](#component-overloading)
  - [Keeping Overloads Unambiguous](#keeping-overloads-unambiguous)
  - [How Overloads Are Chosen](#how-overloads-are-chosen)
- [Style & Theme Components](#style--theme-components)
  - [Shared Theme Files](#shared-theme-files)
- [Standard Layout Library (std:layout)](#standard-layout-library-stdlayout)
  - [Stacks: VStack, HStack, VStackStretch, HStackStretch](#stacks-vstack-hstack-vstackstretch-hstackstretch)
  - [Spreading Space: HSpread, VSpread, HSpreadStretch, VSpreadStretch, Spread](#spreading-space-hspread-vspread-hspreadstretch-vspreadstretch-spread)
  - [Three-Slot Bars: HThreeSlots, VThreeSlots](#three-slot-bars-hthreeslots-vthreeslots)
  - [Equal Splits: HSplit, VSplit, HSplitStretch, VSplitStretch](#equal-splits-hsplit-vsplit-hsplitstretch-vsplitstretch)
  - [Padding: Pad, PadIn, PadOut](#padding-pad-padin-padout)
  - [Layering: ZStack](#layering-zstack)
  - [Alignment & Centering: Center, HCenter, VCenter, Align](#alignment--centering-center-hcenter-vcenter-align)
  - [Responsive Bounds: MaxWidth and MaxHeight](#responsive-bounds-maxwidth-and-maxheight)
  - [Spacing & Dividers: Spacer, HDivider, VDivider](#spacing--dividers-spacer-hdivider-vdivider)
  - [Quick Reference: Choosing by Size Direction](#quick-reference-choosing-by-size-direction)

In the [Introduction](intro.html) and [Values, Types, Expressions & Scoping](values_and_expressions.html), we built components in a single file using DirectedType's expression language and DAG model. Real documents and applications quickly grow beyond one file: you want to split components into reusable modules, support multiple sizing directions cleanly, bundle visual tokens into themes, and compose layouts from battle-tested building blocks.

This chapter covers packages and modules, imports (`\use`), visibility (`\export` and `\private`), component overloading, style and theme bundles, and a tour of DirectedType's standard layout library (`std:layout`).

## Packages & Modules

Every `.dt` file is a **module**—any top-level `\Component`, `\Span`, `\InlineBox`, `\Enum`, `\let`, `\env`, or `\state` defined in it can be imported by other files.

A **package** is a folder of `.dt` files with a `dt.toml` manifest at its root:

```text
my-site/
├── dt.toml
├── index.dt
├── components/
│   └── Card.dt
└── theme/
    └── default.dt
```

Here is a minimal `dt.toml`:

```toml
[package]
name = "my-site"
version = "0.1.0"

[dependencies]
material = { path = "../material" }
```

`dt.toml` anchors the root of your package (so imports work the same way from `index.dt` and from deeply nested pages) and maps external package names under `[dependencies]`. If you are writing a standalone `.dt` file that only uses built-ins and the standard library (`std:`), you do not need a `dt.toml` at all.

## Importing with `\use`

Modules are imported by `\use` followed by an import path to the module. Import paths are unquoted, omit `.dt`, and always start from a package root.

* **`/path/File`** — resolves `path/File.dt` from your current package's root (`dt.toml`).
* **`pkg:path/File`** — resolves from a dependency declared in `dt.toml` (e.g., `material:Button`).

DirectedType's built-in standard library does not need to be listed as a dependency in `dt.toml`. It can always be imported using the `std` package prefix.

DirectedType has two forms of `\use`:

```dt
// Imports ONLY the symbol with the same name as the file
\use std:layout/VStack
\use std:layout/HStack as Row
\use /examples/components/Card

// Imports the listed symbols from that file
\use { card_light, card_dark as dark_surface } from /theme/default
```

Trailing semicolons on `\use` statements are optional and `as` renames a symbol to avoid collisions.

Certain built-in components like `\Rect` and `\Text` are always available without importing them. The complete list can be found in the documentation of `std:lang`.

## Visibility (`\export` and `\private`)

By default, any symbol in any module (file) can be imported by another module in the same package. A `\private` visibility modifier can be put before any symbol definition to prevent this. However, to import a symbol from another package, that package needs to mark it with `\export`. This gives us three visibility levels:

* **Package Public:** `\export`.
* **Package Private, Module Public:** default.
* **Module Private:** `\private`.

Because package-private is the default, you rarely need visibility keywords inside a document or site—every file in your package can freely import your components and themes. When writing a reusable library, mark its public API with `\export` and hide file-local helpers with `\private`:

```dt
// Badge.dt — inside a reusable UI package

// Module Private
\private \let default_radius = 10px;

// Package Private, Module Public
\Component BadgeFrame(x: Distance, y: Distance, width: Distance, height: Distance, color: Color) {
    \Rect(x, y, width, height, color, radius: default_radius)
}

// Package Public
\export \Component Badge(x: Distance = 0px, y: Distance = 0px, label: String, color: Color = #2563eb, env font: Font) {
    \alias width = lbl.width + 14px;
    \alias height = 20px;
    \BadgeFrame(x, y, width, height, color)
    \let lbl = \Text(x: x + 7px, y: y + (height - lbl.height) / 2) { \(label) }
}
```

If a component has multiple overloads in the same file, all of them must share the same visibility.

## Component Overloading

Sometimes a component needs to be sized in more than one way—for example, taking an explicit `width` from its parent in one place, or sizing itself to fit its contents in another. Because DirectedType resolves layout in a single DAG pass, trying to combine both directions into one component with a default like `width = 0` and an `if/else` fallback can leave unused dependency edges behind and cause cycle errors.

Instead, DirectedType lets you define multiple **overloads** of the same component, each with its own parameter list and dependency direction.

In the [Introduction](intro.html), we briefly saw `\Rectangle` overloaded by `(area, width)` and `(area, height)`. Here is a rendered version, `\AreaBox`: each overload computes the missing dimension as an `\alias`, so both expose the same `width` and `height` properties while computing them in opposite directions:

```dt
\env font = \Font(family: "Arial", size: 10pt, color: #ffffff);

// Overload 1: given area and width, compute height
\Component AreaBox(x: Distance, y: Distance, area: Area, width: Distance, color: Color, env font: Font) {
    \alias height = area / width;
    \Rect(x, y, width, height, color, radius: 6px)
    \let lbl = \Text(
        x: x + (width - lbl.width) / 2,
        y: y + (height - lbl.height) / 2
    ) { \(width.to_px().to_fixed(0))x\(height.to_px().to_fixed(0)) }
}

// Overload 2: given area and height, compute width
\Component AreaBox(x: Distance, y: Distance, area: Area, height: Distance, color: Color, env font: Font) {
    \alias width = area / height;
    \Rect(x, y, width, height, color, radius: 6px)
    \let lbl = \Text(
        x: x + (width - lbl.width) / 2,
        y: y + (height - lbl.height) / 2
    ) { \(width.to_px().to_fixed(0))x\(height.to_px().to_fixed(0)) }
}

\let target_area = 4800px * 1px;
\AreaBox(x: 0, y: 0, area: target_area, width: 120px, color: #2563eb)
\AreaBox(x: 136px, y: 0, area: target_area, height: 60px, color: #7c3aed)
```

<img src="images/modules_and_components/example_1.png" alt="Example 1" width="252" height="96">

Both boxes have the same area (`4800px²`): the blue box takes `width: 120px` and computes `height = 40px`, while the purple box takes `height: 60px` and computes `width = 80px`.

### Keeping Overloads Unambiguous

When two overloads share a name, it must be impossible for any call to match both. At least one of the two overloads must **require** a parameter that the other does **not accept at all** (not even with a default value).

In `AreaBox` above, overload 1 requires `width` and doesn't accept `height`, while overload 2 requires `height` and doesn't accept `width`. By contrast, the two `Panel` overloads below both accept `width` and `height` (just with different defaults), so a call passing both would match either one. The compiler catches this right when the overloads are defined:

```dt
\Component Panel(width: Distance, height: Distance = 40px) {
    \Rect(x: 0, y: 0, width, height, color: #cbd5e1)
}

\Component Panel(height: Distance, width: Distance = 100px) {
    \Rect(x: 0, y: 0, width, height, color: #94a3b8)
}

\Panel(width: 120px, height: 60px)
```

```text
Compile error: Potentially ambiguous overloads for component 'Panel': signatures ["width", "height"] and ["height", "width"] both accept properties ["height", "width"] (1:1)
```

### How Overloads Are Chosen

When you use an overloaded component, DirectedType gathers all the properties supplied to it from three places:

1. Explicit arguments written on the component (`label: "Compact"`).
2. Properties passed down by its parent's `\Children(...)` directive (such as `x`, `y`, or `width`).
3. Matching `\env` bindings in scope for `env` parameters.

It then picks the overload whose required parameters are all present and that accepts every supplied property.

Because `\Children(...)` participates in this choice, the exact same component literal can pick different overloads depending on its parent. Below, `\Tag` has an intrinsic-width overload (blue) and a fixed-width overload (teal). Neither call writes `width:`, yet placing `\Tag` inside `\StretchedList` supplies `width` through `\Children` and switches it to the second overload:

```dt
\env font = \Font(family: "Arial", size: 10pt, color: #ffffff);

// Overload 1: intrinsic width (does not accept `width`)
\Component Tag(x: Distance, y: Distance, label: String, env font: Font) {
    \alias width = lbl.width + 20px;
    \alias height = 26px;
    \Rect(x, y, width, height, color: #2563eb, radius: 6px)
    \let lbl = \Text(x: x + 10px, y: y + (height - lbl.height) / 2) { \(label) }
}

// Overload 2: explicit width (requires `width`)
\Component Tag(x: Distance, y: Distance, width: Distance, label: String, env font: Font) {
    \alias height = 26px;
    \Rect(x, y, width, height, color: #0d9488, radius: 6px)
    \let lbl = \Text(x: x + (width - lbl.width) / 2, y: y + (height - lbl.height) / 2) { \(label) }
}

\Component FreeList(x: Distance) {
    \Children(x: x, y: prev ? prev.bottom + 8px : 0)
}

\Component StretchedList(x: Distance, width: Distance) {
    \Children(x: x, y: prev ? prev.bottom + 8px : 0, width: width)
}

// Identical \Tag literals pick different overloads based on their parent's \Children:
\FreeList(x: 0) {
    \Tag(label: "Compact")
    \Tag(label: "Intrinsic Width")
}

\StretchedList(x: 140px, width: 150px) {
    \Tag(label: "Compact")
    \Tag(label: "Stretched Width")
}
```

<img src="images/modules_and_components/example_2.png" alt="Example 2" width="326" height="96">

## Style & Theme Components

As components grow richer—cards with backgrounds, borders, corner radii, and padding, or buttons with hover and disabled colors—passing ten visual parameters into every call quickly gets tedious.

Custom `\Component` definitions do **not** need spatial properties (`x`, `y`, `width`, `height`) and can act like simple structs. You can use them to bundle visual settings into reusable style objects, overload them for convenience (such as uniform `padding` vs. separate `padding_x` and `padding_y`), and pass them down automatically with `\env`:

```dt
\use std:layout/HStack

// Style bundle with uniform-padding and asymmetric-padding overloads
\Component NoteStyle(
    bg: Color,
    border: Color,
    accent: Color,
    text_color: Color,
    radius: Distance = 8px,
    padding: Distance = 12px
) {
    \alias padding_x = padding;
    \alias padding_y = padding;
}

\Component NoteStyle(
    bg: Color,
    border: Color,
    accent: Color,
    text_color: Color,
    padding_x: Distance,
    padding_y: Distance,
    radius: Distance = 8px
) {}

// Component that reads NoteStyle from env (still overridable per instance)
\Component NoteCard(
    x: Distance,
    y: Distance,
    width: Distance = 196px,
    title: String,
    env note_style: NoteStyle
) {
    \let header_font = \Font(family: "Arial", size: 11pt, weight: 700, color: note_style.accent);
    \let body_font = \Font(family: "Arial", size: 11pt, color: note_style.text_color);

    \let inner_w = width - 2 * note_style.padding_x;
    \alias height = title_t.height + 6px + body_t.height + 2 * note_style.padding_y;

    \Rect(x, y, width, height, color: note_style.bg, border_color: note_style.border, border_width: 1px, radius: note_style.radius)
    \let title_t = \Text(x: x + note_style.padding_x, y: y + note_style.padding_y, width: inner_w, font: header_font) { \(title) }
    \let body_t = \Text(x: x + note_style.padding_x, y: title_t.bottom + 6px, width: inner_w, font: body_font) { \Children }
}

\let light_note = \NoteStyle(bg: #f8fafc, border: #cbd5e1, accent: #2563eb, text_color: #334155, padding_x: 14px, padding_y: 12px);
\let dark_note = \NoteStyle(bg: #0f172a, border: #334155, accent: #38bdf8, text_color: #e2e8f0, padding_x: 14px, padding_y: 12px);

\env note_style = light_note;

\HStack(x: 0, y: 0, gap: 14px) {
    \NoteCard(title: "Light Theme") {
        Uses the ambient env note_style automatically.
    }
    \NoteCard(title: "Dark Override", note_style: dark_note) {
        Overrides note_style for just this instance.
    }
}
```

<img src="images/modules_and_components/example_3.png" alt="Example 3" width="442" height="105">

Both `NoteStyle` overloads expose `padding_x` and `padding_y`, so `NoteCard` never has to care which one the caller used. Setting `\env note_style = light_note` applies a theme across a whole section, while passing `note_style: dark_note` overrides it for a single card.

### Shared Theme Files

In a larger project, collect your shared style presets in a theme module (like `/theme/default`) and import only the presets you need:

```dt
\use std:layout/HStack
\use /examples/components/Card
\use { card_light, card_dark } from /theme/default;

\HStack(x: 0, y: 0, gap: 14px) {
    \Card(style: card_light, width: 204px, gap: 6px) {
        \Text(font: \Font(family: "Arial", size: 11pt, weight: 700, color: #0f172a)) { card_light }
        \Text(font: \Font(family: "Arial", size: 10pt, color: #475569)) { Imported directly from /theme/default. }
    }
    \Card(style: card_dark, width: 204px, gap: 6px) {
        \Text(font: \Font(family: "Arial", size: 11pt, weight: 700, color: #f8fafc)) { card_dark }
        \Text(font: \Font(family: "Arial", size: 10pt, color: #cbd5e1)) { Same Card component, swapped style bundle. }
    }
}
```

<img src="images/modules_and_components/example_4.png" alt="Example 4" width="458" height="118">

## Standard Layout Library (`std:layout`)

Instead of rewriting positioning math in every document, `std:layout` provides building blocks for stacks, space distribution, padding, centering, layering, and dividers. Two conventions apply across the whole library:

* **Explicit positioning (`x`, `y`):** Every layout container requires `x` and `y`. Enclosing containers pass them automatically via `\Children`, and you supply them explicitly (e.g. `x: 0, y: 0`) on the root element.
* **Clear size direction & bounds assertions:** Each component moves width and height in a clear direction—either **top-down** from the parent or **bottom-up** from its children—so you can combine them without cycles. Whenever a container is given an explicit bound, it uses `\assert` to verify that its children fit rather than silently overflowing.

### Stacks: `VStack`, `HStack`, `VStackStretch`, `HStackStretch`

Stacks line up any number of children along a row or column with a fixed `gap`:

* **`VStack`** stacks children top-to-bottom and breaks cleanly across pages in paged layouts. Both width and height shrink-wrap its children by default, and `align` aligns children horizontally (`Align.Left`, `Align.Center`, or `Align.Right`). You can set a minimum width floor with `min_width` *or* pass an explicit `width` (mutually exclusive), and optionally fix `height`.
* **`HStack`** stacks children left-to-right. Both width and height shrink-wrap its children by default, and `align` aligns children vertically (`Align.Top`, `Align.Center`, or `Align.Bottom`). You can set a minimum height floor with `min_height` *or* pass an explicit `height` (mutually exclusive), and optionally fix `width`.
* **`VStackStretch`** is the workhorse for columns and cards (and is also breakable across pages): it requires a `width` (passed explicitly or inherited from its parent) and pushes that `width` down to every child so text wraps and cards fill the column. Height defaults to bottom-up, or can be fixed by passing `height`.
* **`HStackStretch`** is the horizontal counterpart: it requires a `height` and pushes it down to every child, with width either bottom-up or fixed.

Whenever a stack has an explicit (or parent-injected) width or height, it asserts that its children fit along both axes—catching children whose total length plus gaps exceed the main axis, or any child whose width/height overrides the container's cross axis.

Here is `VStack(align: Align.Center)` next to `VStackStretch(width: 140px)`:

```dt
\use std:Align
\use std:layout/HStack
\use std:layout/VStack
\use std:layout/VStackStretch

\env font = \Font(family: "Arial", size: 10pt, color: #334155);

\Component Chip(x: Distance, y: Distance, width: Distance, color: Color) {
    \alias height = 20px;
    \Rect(x, y, width, height, color, radius: 4px)
}

\HStack(x: 0, y: 0, gap: 24px) {
    \VStack(gap: 6px, align: Align.Center) {
        \Text { VStack (Center) }
        \Chip(width: 60px, color: #3b82f6)
        \Chip(width: 110px, color: #6366f1)
        \Chip(width: 80px, color: #8b5cf6)
    }

    \VStackStretch(width: 140px, gap: 6px) {
        \Text { VStackStretch }
        \Chip(color: #0ea5e9)
        \Chip(color: #14b8a6)
        \Chip(color: #10b981)
    }
}
```

<img src="images/modules_and_components/example_5.png" alt="Example 5" width="310" height="124">

Inside `\VStackStretch`, the `\Chip` elements don't specify a `width`—they receive `140px` automatically from `\VStackStretch`.

### Spreading Space: `HSpread`, `VSpread`, `HSpreadStretch`, `VSpreadStretch`, `Spread`

While stacks pack children tightly with a fixed `gap`, **`HSpread`** and **`VSpread`** distribute leftover space across a **required** major-axis length (`width` for `HSpread`, `height` for `VSpread`—passed explicitly or inherited from a parent like `VStackStretch` or `Card`).

Instead of `gap`, both accept an optional **`min_gap`** (default `0`) enforced by `\assert`, guaranteeing that items never crowd closer than `min_gap`. The `mode` parameter takes a `Spread` enum from `std:layout/Spread`:

* **`Spread.Between`** *(default)*: pins the first child to the start edge and the last child to the end edge with equal gaps between items (a single child is start-aligned).
* **`Spread.Evenly`**: puts equal space between items and on both outer edges.
* **`Spread.Around`**: puts equal half-gaps on the outer edges and full gaps between items.

On the cross axis, `HSpread` and `VSpread` mirror `HStack` and `VStack`: they align children with `align`, shrink-wrap by default (with optional `min_height` / `min_width`), or accept an explicit `height` / `width` with an off-axis overflow assertion. When you want children stretched across the cross axis as well—such as a full-height sidebar with top navigation and a bottom-pinned footer, or a fixed-height toolbar—use **`VSpreadStretch`** or **`HSpreadStretch`** (requiring both `width` and `height`).

```dt
\use std:Align
\use std:layout/VStackStretch
\use std:layout/HStack
\use std:layout/HSpread
\use std:layout/Spread
\use std:layout/Center
\use std:layout/Pad

\env font = \Font(family: "Arial", size: 9pt, color: #334155);

\Component Dot(x: Distance, y: Distance, width: Distance = 48px, label: String, color: Color) {
    \env font = \Font(family: "Arial", size: 9pt, weight: 700, color: #ffffff);
    \alias height = 22px;
    \Rect(x, y, width, height, color, radius: 4px)
    \Center(x, y, width, height) { \Text { \(label) } }
}

\Component Track(x: Distance, y: Distance, width: Distance) {
    \alias height = only(children.height);
    \Rect(x, y, width, height, color: #f1f5f9, border_color: #cbd5e1, border_width: 1px, radius: 6px)
    \Children(x: x, y: y, width: width)
}

\VStackStretch(x: 0, y: 0, width: 320px, gap: 8px) {
    // Classic header bar: default Spread.Between pins items to opposite edges
    \Track {
        \Pad(padding_x: 10px, padding_y: 8px) {
            \HSpread(align: Align.Center, min_gap: 16px) {
                \Text(font: \Font(family: "Arial", size: 11pt, weight: 700, color: #0f172a)) { DirectedType }
                \HStack(gap: 6px) {
                    \Dot(width: 44px, label: "Docs", color: #64748b)
                    \Dot(width: 52px, label: "Sign In", color: #2563eb)
                }
            }
        }
    }

    // Comparing Between, Evenly, and Around across 3 items
    \Text { Spread.Between }
    \Track {
        \Pad(padding_y: 6px) {
            \HSpread(mode: Spread.Between, min_gap: 8px) {
                \Dot(label: "A", color: #3b82f6)
                \Dot(label: "B", color: #6366f1)
                \Dot(label: "C", color: #8b5cf6)
            }
        }
    }

    \Text { Spread.Evenly }
    \Track {
        \Pad(padding_y: 6px) {
            \HSpread(mode: Spread.Evenly, min_gap: 8px) {
                \Dot(label: "A", color: #0ea5e9)
                \Dot(label: "B", color: #14b8a6)
                \Dot(label: "C", color: #10b981)
            }
        }
    }

    \Text { Spread.Around }
    \Track {
        \Pad(padding_y: 6px) {
            \HSpread(mode: Spread.Around, min_gap: 8px) {
                \Dot(label: "A", color: #f59e0b)
                \Dot(label: "B", color: #f97316)
                \Dot(label: "C", color: #ef4444)
            }
        }
    }
}
```

<img src="images/modules_and_components/example_6.png" alt="Example 6" width="356" height="250">

### Three-Slot Bars: `HThreeSlots`, `VThreeSlots`

With three items of unequal width—like an app bar with `[Back]`, `[Title]`, and `[Cancel, Save]`, or a book running header with `[Chapter]`, `[Book Title]`, and `[Page]`—`HSpread` makes the *gaps* equal, which pulls the middle item off center whenever the left and right sides differ in size.

**`HThreeSlots`** and **`VThreeSlots`** solve that exact pattern:

* Both assert `children.len == 3` and require their major-axis length (`width` on `HThreeSlots`, `height` on `VThreeSlots`).
* Child 1 is pinned flush start, child 2 is **dead-center** along the container, and child 3 is pinned flush end.
* An optional **`min_gap`** (default `0`) is asserted on *both* gaps around the middle child so the outer slots never collide with the center slot.
* On the cross axis, both match `HSpread`/`VSpread`: `align`, shrink-wrapping by default (`min_height` / `min_width`), or explicit `height` / `width` with an off-axis overflow assertion.

Below, the same three items are placed in `HSpread` and `HThreeSlots` over a faint centerline:

```dt
\use std:Align
\use std:layout/VStackStretch
\use std:layout/HStack
\use std:layout/HSpread
\use std:layout/HThreeSlots
\use std:layout/Center
\use std:layout/Pad

\env font = \Font(family: "Arial", size: 9pt, color: #334155);

\Component Pill(x: Distance, y: Distance, width: Distance, label: String, color: Color) {
    \env font = \Font(family: "Arial", size: 9pt, weight: 700, color: #ffffff);
    \alias height = 22px;
    \Rect(x, y, width, height, color, radius: 4px)
    \Center(x, y, width, height) { \Text { \(label) } }
}

\Component Bar(x: Distance, y: Distance, width: Distance) {
    \alias height = only(children.height);
    \Rect(x, y, width, height, color: #f1f5f9, border_color: #cbd5e1, border_width: 1px, radius: 6px)
    // Vertical centerline guide to show true geometric center
    \Rect(x: x + width / 2, y: y + 1px, width: 1px, height: height - 2px, color: #fb7185)
    \Children(x: x, y: y, width: width)
}

\VStackStretch(x: 0, y: 0, width: 360px, gap: 8px) {
    \Text { HSpread (equal gaps — Title shifts left) }
    \Bar {
        \Pad(padding_x: 10px, padding_y: 8px) {
            \HSpread(align: Align.Center, min_gap: 12px) {
                \Pill(width: 44px, label: "Back", color: #64748b)
                \Pill(width: 76px, label: "Title", color: #0f172a)
                \HStack(gap: 6px) {
                    \Pill(width: 54px, label: "Cancel", color: #64748b)
                    \Pill(width: 44px, label: "Save", color: #2563eb)
                }
            }
        }
    }

    \Text { HThreeSlots (dead-center Title) }
    \Bar {
        \Pad(padding_x: 10px, padding_y: 8px) {
            \HThreeSlots(align: Align.Center, min_gap: 12px) {
                \Pill(width: 44px, label: "Back", color: #64748b)
                \Pill(width: 76px, label: "Title", color: #0f172a)
                \HStack(gap: 6px) {
                    \Pill(width: 54px, label: "Cancel", color: #64748b)
                    \Pill(width: 44px, label: "Save", color: #2563eb)
                }
            }
        }
    }
}
```

<img src="images/modules_and_components/example_7.png" alt="Example 7" width="396" height="154">

### Equal Splits: `HSplit`, `VSplit`, `HSplitStretch`, `VSplitStretch`

Unlike `HStack` (where children supply their own widths), **`HSplit`** divides its required `width` into equal tracks separated by `gap` and **pushes the computed column width down** to every child—handy for metric strips, feature columns, and side-by-side wrapping text. **`VSplit`** is the vertical counterpart, dividing `height` into equal-height rows.

On the cross axis, `HSplit` and `VSplit` align children with `align` (shrink-wrapping by default with optional `min_height`/`min_width`, or accepting an explicit `height`/`width`). When you want every cell stretched on *both* axes—like an equal-width tab bar or uniform tile row—use **`HSplitStretch`** or **`VSplitStretch`**, which require both `width` and `height`. All four assert that `gap` fits inside the container and that no child overrides its size beyond its track.

```dt
\use std:layout/VStackStretch
\use std:layout/HSplit
\use std:layout/HSplitStretch
\use std:layout/ZStack
\use std:layout/Center
\use std:layout/Pad

\env font = \Font(family: "Arial", size: 9pt, color: #334155);

\Component MetricCard(x: Distance, y: Distance, width: Distance, value: String, label: String, env font: Font) {
    \alias height = root.height;
    \let root = \ZStack(x, y, width) {
        \Rect(height: parent.height, color: #f8fafc, border_color: #cbd5e1, border_width: 1px, radius: 6px)
        \Pad(padding: 8px) {
            \VStackStretch(gap: 3px) {
                \Text(font: \Font(family: "Arial", size: 12pt, weight: 700, color: #0f172a)) { \(value) }
                \Text { \(label) }
            }
        }
    }
}

\Component Tab(x: Distance, y: Distance, width: Distance, height: Distance, label: String, active: Boolean) {
    \env font = \Font(family: "Arial", size: 9pt, weight: 700, color: active ? #ffffff : #334155);
    \ZStack(x, y, width, height) {
        \Rect(color: active ? #2563eb : #e2e8f0, radius: 5px)
        \Center { \Text { \(label) } }
    }
}

\VStackStretch(x: 0, y: 0, width: 340px, gap: 10px) {
    // HSplit: equal column widths pushed down; each card sizes its own height
    \HSplit(gap: 10px) {
        \MetricCard(value: "142", label: "Profile views")
        \MetricCard(value: "38", label: "Post impressions this week")
        \MetricCard(value: "24", label: "Search appearances")
    }

    // HSplitStretch: equal column widths AND full 30px height pushed to every tab
    \HSplitStretch(height: 30px, gap: 6px) {
        \Tab(label: "Overview", active: true)
        \Tab(label: "Activity", active: false)
        \Tab(label: "Settings", active: false)
    }
}
```

<img src="images/modules_and_components/example_8.png" alt="Example 8" width="376" height="130">

### Padding: `Pad`, `PadIn`, `PadOut`

All three padding containers wrap a single child, accept cascading uniform (`padding`), per-axis (`padding_x`, `padding_y`), and per-side (`padding_left`, `padding_right`, `padding_top`, `padding_bottom`) padding with partial overrides (e.g. `padding: 12px, padding_top: 24px`), and differ only in which way size flows (`Pad` and `PadIn` also assert that padding does not exceed their given bounds):

* **`Pad`** uses standard document flow (**width down, height up**): it insets its given `width` for the child and grows its height around the child.
* **`PadIn`** pushes dimensions **inward (top-down)** from its given bounds to the child—overloaded for 2D `(width, height)`, 1D horizontal `(width)`, or 1D vertical `(height)`.
* **`PadOut`** expands **outward (bottom-up)** around a child's own size—overloaded for 2D bottom-up, or 1D with top-down pass-through on the unpadded axis (`width` or `height`).

```dt
\use std:layout/HStack
\use std:layout/Center
\use std:layout/Pad
\use std:layout/PadIn
\use std:layout/PadOut

\env font = \Font(family: "Arial", size: 10pt, color: #0f172a);

// Helper frame that outlines whatever size its single child resolves to
\Component Frame(x: Distance, y: Distance) {
    \alias width = only(children.width);
    \alias height = only(children.height);
    \Rect(x, y, width, height, color: #f8fafc, border_color: #94a3b8, border_width: 1px, radius: 6px)
    \Children(x: x, y: y)
}

\Component LabeledBox(x: Distance, y: Distance, width: Distance, height: Distance, color: Color, label: String, env font: Font) {
    \Rect(x, y, width, height, color, radius: 4px)
    \Center(x, y, width, height) { \Text { \(label) } }
}

\HStack(x: 0, y: 0, gap: 14px) {
    // 1. Pad: width flows down (126px -> 102px text), height flows up
    \Frame {
        \Pad(width: 126px, padding: 12px) {
            \Text { Pad: width down, height up. }
        }
    }

    // 2. PadIn: both width (120px) and height (64px) flow down into the inner box
    \Frame {
        \PadIn(width: 120px, height: 64px, padding: 12px) {
            \LabeledBox(color: #bfdbfe, label: "PadIn")
        }
    }

    // 3. PadOut: both width and height flow up from the inner box (68x28 -> 92x52)
    \Frame {
        \PadOut(padding: 12px) {
            \LabeledBox(width: 68px, height: 28px, color: #bbf7d0, label: "PadOut")
        }
    }
}
```

<img src="images/modules_and_components/example_9.png" alt="Example 9" width="402" height="100">

### Layering: `ZStack`

**`ZStack`** stacks children back-to-front in source order (painter's order), without manual `z:` indices. It has four pass-through overloads covering every combination of top-down and bottom-up sizing:

* **`ZStack(x, y)`**: both `width` and `height` shrink-wrap to `max(children.width)` and `max(children.height)`.
* **`ZStack(x, y, width)`**: passes `width` down to every child and computes `height` bottom-up—ideal for cards and banners inside `VStackStretch`.
* **`ZStack(x, y, height)`**: passes `height` down to every child and computes `width` bottom-up—ideal inside `HStackStretch`.
* **`ZStack(x, y, width, height)`**: passes both `width` and `height` down to every child (for fixed-size buttons, badges, or overlays).

Whenever `width` or `height` is supplied, `ZStack` asserts that no child exceeds it. Any child can override `x` or `y` for custom corner placement (like a status dot on an avatar), and a background `\Rect` can reference `parent.height` (or `parent.width`) without causing a cycle—DirectedType automatically excludes parent-dependent children from `max(children.*)`:

```dt
\use std:Align
\use std:layout/HSpread
\use std:layout/Spread
\use std:layout/VStackStretch
\use std:layout/ZStack
\use std:layout/Center
\use std:layout/Pad

\env font = \Font(family: "Arial", size: 10pt, color: #334155);

\HSpread(x: 0, y: 0, width: 56px + 230px + 40px, align: Align.Center, mode: Spread.Around) {
    // 1. Intrinsic ZStack(x, y): avatar with corner status dot overriding x/y
    \ZStack {
        \ZStack(width: 56px, height: 56px) {
            \Rect(color: #2563eb, radius: 28px)
            \Center {
                \Text(font: \Font(family: "Arial", size: 14pt, weight: 700, color: #ffffff)) { AH }
            }
        }
        \Rect(
            x: parent.right - 15px,
            y: parent.bottom - 15px,
            width: 14px,
            height: 14px,
            color: #16a34a,
            border_color: #ffffff,
            border_width: 2px,
            radius: 7px
        )
    }

    // 2. Width-down ZStack(x, y, width): background Rect matches wrapped content height
    \ZStack(width: 230px) {
        \Rect(height: parent.height, color: #f8fafc, border_color: #cbd5e1, border_width: 1px, radius: 8px)
        \Pad(padding: 12px) {
            \VStackStretch(gap: 4px) {
                \Text(font: \Font(family: "Arial", size: 11pt, weight: 700, color: #0f172a)) { Layered Card }
                \Text { Background Rect matches the wrapped text height with no z-index needed. }
            }
        }
    }
}
```

<img src="images/modules_and_components/example_10.png" alt="Example 10" width="362" height="116">

### Alignment & Centering: `Center`, `HCenter`, `VCenter`, `Align`

Alignment values live in `std:Align`:

```dt
\Enum Align {
    Left, Center, Right,
    Justify, JustifyAll,
    Top, Bottom, Stretch,
}
```

`VStack`, `VSpread`, `VThreeSlots`, and `VSplit` use `Left`/`Center`/`Right`; `HStack`, `HSpread`, `HThreeSlots`, and `HSplit` use `Top`/`Center`/`Bottom`; and `\ParagraphStyle` uses `Left`/`Center`/`Right`/`Justify`/`JustifyAll`.

For centering a child inside available space, `std:layout` provides three containers:

* **`Center`** centers a single child both horizontally and vertically within its given `(x, y, width, height)` bounds, asserting that the child fits inside.
* **`HCenter`** centers a single child horizontally within its given `(x, y, width)` bounds (asserting `only(children.width) <= width`). By default it shrinks its height to fit the child (ideal inside `VStackStretch`); when given an explicit or parent-pushed `height` (e.g., inside `PadIn` or `HStackStretch`), it uses and forwards that height.
* **`VCenter`** centers a single child vertically within its given `(x, y, height)` bounds (asserting `only(children.height) <= height`). By default it shrinks its width to fit the child (ideal inside `HStackStretch`); when given an explicit or parent-pushed `width` (e.g., inside `PadIn` or `Paper`), it uses and forwards that width.

```dt
\use std:layout/VStackStretch
\use std:layout/HStackStretch
\use std:layout/ZStack
\use std:layout/Center
\use std:layout/HCenter
\use std:layout/VCenter
\use std:layout/Pad

\env font = \Font(family: "Arial", size: 10pt, color: #0f172a);

\Component Pill(x: Distance, y: Distance, label: String, color: Color) {
    \env font = \Font(family: "Arial", size: 9pt, weight: 700, color: #ffffff);
    \alias width = lbl.width + 14px;
    \alias height = 20px;
    \ZStack(x, y, width, height) {
        \Rect(color, radius: 10px)
        \Center { \let lbl = \Text { \(label) } }
    }
}

\ZStack(x: 0, y: 0, width: 280px) {
    \Rect(height: parent.height, color: #f8fafc, border_color: #cbd5e1, border_width: 1px, radius: 8px)
    \Pad(padding: 12px) {
        \VStackStretch(gap: 10px) {
            // HCenter centers horizontally while shrinking height to its text
            \HCenter {
                \Text(font: \Font(family: "Arial", size: 11pt, weight: 700, color: #0f172a)) {
                    Centered Header (HCenter)
                }
            }

            // HStackStretch pushes height: 32px down; VCenter centers vertically & keeps intrinsic width
            \HStackStretch(height: 32px, gap: 8px) {
                \VCenter { \Pill(label: "NEW", color: #16a34a) }
                \VCenter { \Text { Aligned on midline (VCenter) } }
            }
        }
    }
}
```

<img src="images/modules_and_components/example_11.png" alt="Example 11" width="316" height="113">

### Responsive Bounds: `MaxWidth` and `MaxHeight`

On wide screens, you usually don't want a page column or navbar stretching edge-to-edge. **`MaxWidth`** clamps its incoming `width` to `min(width, max_width)`, centers its single child horizontally by default (or aligns it with `Align.Left` / `Align.Right`), and passes that clamped width down. Wrap it inside `\Pad` for side gutters—on narrow viewports the child fills the available space, and on wide viewports it caps out and stays centered.

**`MaxHeight`** is the vertical counterpart, clamping `height` to `min(height, max_height)` and centering vertically by default. Both accept either an intrinsic cross axis (`MaxWidth` breaks cleanly across pages) or an explicit pass-through cross axis.

```dt
\use std:layout/VStackStretch
\use std:layout/ZStack
\use std:layout/Pad
\use std:layout/MaxWidth

\env font = \Font(family: "Arial", size: 9pt, color: #334155);

\Component PageCard(x: Distance, y: Distance, width: Distance, title: String, env font: Font) {
    \alias height = root.height;
    \let root = \ZStack(x, y, width) {
        \Rect(height: parent.height, color: #ffffff, border_color: #2563eb, border_width: 1.5px, radius: 6px)
        \Pad(padding: 10px) {
            \Text { \(title) }
        }
    }
}

\VStackStretch(x: 0, y: 0, width: 340px, gap: 10px) {
    // Wide container (340px): clamped to 200px and centered inside 12px side gutters
    \ZStack {
        \Rect(height: parent.height, color: #f1f5f9, border_color: #cbd5e1, border_width: 1px, radius: 6px)
        \Pad(padding: 12px) {
            \MaxWidth(max_width: 200px) {
                \PageCard(title: "Wide (340px): clamped to 200px & centered")
            }
        }
    }

    // Narrow container (180px): below max_width, so it uses the full inner width
    \ZStack(width: 180px) {
        \Rect(height: parent.height, color: #f1f5f9, border_color: #cbd5e1, border_width: 1px, radius: 6px)
        \Pad(padding: 12px) {
            \MaxWidth(max_width: 200px) {
                \PageCard(title: "Narrow (180px): fills available width")
            }
        }
    }
}
```

<img src="images/modules_and_components/example_12.png" alt="Example 12" width="376" height="180">

### Spacing & Dividers: `Spacer`, `HDivider`, `VDivider`

When a uniform `gap` isn't enough—for extra breathing room or a dividing line—use `Spacer`, `HDivider`, and `VDivider`:

* **`Spacer`** inserts empty space: `\Spacer(height: 16px)` in a vertical stack, `\Spacer(width: 24px)` in a horizontal stack, or `\Spacer(width: 16px, height: 16px)` for both axes.
* **`HDivider`** draws a horizontal line (`thickness`, `color`) across its given `width`—received automatically from `VStackStretch` or passed explicitly.
* **`VDivider`** draws a vertical line (`thickness`, `color`) across its given `height`—received automatically from `HStackStretch` or passed explicitly.

```dt
\use std:layout/VStackStretch
\use std:layout/HStackStretch
\use std:layout/ZStack
\use std:layout/VCenter
\use std:layout/Pad
\use std:layout/Spacer
\use std:layout/HDivider
\use std:layout/VDivider

\env font = \Font(family: "Arial", size: 10pt, color: #334155);

\ZStack(x: 0, y: 0, width: 260px) {
    \Rect(height: parent.height, color: #ffffff, border_color: #cbd5e1, border_width: 1px, radius: 8px)
    \Pad(padding: 14px) {
        \VStackStretch(gap: 8px) {
            \Text(font: \Font(family: "Arial", size: 11pt, weight: 700, color: #0f172a)) { Deployment Summary }
            \HDivider(color: #cbd5e1)
            \Text { All checks passed across 3 regions. }
            \Spacer(height: 4px)
            \HStackStretch(height: 22px, gap: 10px) {
                \VCenter { \Text(font: \Font(family: "Arial", size: 9pt, weight: 700, color: #16a34a)) { US-East: OK } }
                \VDivider(color: #cbd5e1)
                \VCenter { \Text(font: \Font(family: "Arial", size: 9pt, weight: 700, color: #2563eb)) { EU-West: OK } }
                \Spacer(width: 8px)
                \VCenter { \Text(font: \Font(family: "Arial", size: 9pt, color: #64748b)) { 42ms } }
            }
        }
    }
}
```

<img src="images/modules_and_components/example_13.png" alt="Example 13" width="296" height="144">

### Quick Reference: Choosing by Size Direction

Layout cycles happen when a container tries to size itself from a child while that child tries to size itself from the container along the same axis. Use this cheat sheet to match a container with its parent and children:

| Component | Children | Width Flow | Height Flow | Common Use |
| :--- | :---: | :--- | :--- | :--- |
| **`VStack`** | Any | Bottom-up *(`min_width`)* or explicit | Bottom-up *(or explicit)* | Compact vertical lists, icon+label stacks |
| **`HStack`** | Any | Bottom-up *(or explicit)* | Bottom-up *(`min_height`)* or explicit | Button bars, inline badges, side-by-side cards |
| **`VStackStretch`** | Any | **Top-down** (pushed to children) | Bottom-up *(or fixed)* | Document columns, cards, form sections |
| **`HStackStretch`** | Any | Bottom-up *(or fixed)* | **Top-down** (pushed to children) | Toolbars, metadata rows with `VDivider` |
| **`HSpread`** / **`HSpreadStretch`** | Any | **Top-down** (required) | Bottom-up / explicit *(pushed in Stretch)* | Navbars, card headers/footers, evenly spaced toolbars |
| **`VSpread`** / **`VSpreadStretch`** | Any | Bottom-up / explicit *(pushed in Stretch)* | **Top-down** (required) | Sidebars with top nav + bottom footer, pinned card sections |
| **`HThreeSlots`** | `3` | **Top-down** (required) | Bottom-up *(`min_height`)* or explicit | App bars and running headers with a dead-center title |
| **`VThreeSlots`** | `3` | Bottom-up *(`min_width`)* or explicit | **Top-down** (required) | Vertical panels with pinned top, dead-center middle, and bottom |
| **`HSplit`** / **`HSplitStretch`** | Any | **Top-down** (equal tracks pushed) | Bottom-up / explicit *(pushed in Stretch)* | Metric strips, multi-column cards, equal-width tab bars |
| **`VSplit`** / **`VSplitStretch`** | Any | Bottom-up / explicit *(pushed in Stretch)* | **Top-down** (equal tracks pushed) | Equal-height vertical bands and split panels |
| **`Pad`** | `1` | **Top-down** (inset) | **Bottom-up** (+ padding) | Standard width-down, height-up page/card padding |
| **`PadIn`** | `1` | **Top-down** (on padded axes) | **Top-down** (on padded axes) | Padding inside a fixed-size box or margins |
| **`PadOut`** | `1` | **Bottom-up** (on padded axes) | **Bottom-up** (on padded axes) | Padding around intrinsic badges, pills, or fixed boxes |
| **`Center`** | `1` | **Top-down** | **Top-down** | Centering a label or overlay inside a box |
| **`HCenter`** | `1` | **Top-down** | **Bottom-up** *(or explicit `height`)* | Centering headings/figures in a `VStackStretch` or fixed box |
| **`VCenter`** | `1` | **Bottom-up** *(or explicit `width`)* | **Top-down** | Centering badges/text in an `HStackStretch` or fixed box |
| **`MaxWidth`** | `1` | **Top-down** (clamped to `max_width`) | **Bottom-up** *(or explicit `height`)* | Responsive centered page columns and navbars |
| **`MaxHeight`** | `1` | **Bottom-up** *(or explicit `width`)* | **Top-down** (clamped to `max_height`) | Vertically capped panels or overlays |
| **`ZStack`** | Any | Top-down (pushed) or bottom-up | Top-down (pushed) or bottom-up | Layered backgrounds, avatar badges, fixed overlays |
| **`HDivider`** / **`VDivider`** | `0` | Top-down (pushed or explicit) | Top-down (pushed or explicit) | Hairline rules between stack items |
| **`Spacer`** | `0` | Explicit (or `0px`) | Explicit (or `0px`) | Extra space inside stacks |

> **Rule of thumb:** All `std:layout` containers require `x` and `y`—injected automatically by enclosing layout containers, and passed explicitly (e.g. `x: 0, y: 0`) on the root element. In a standard **width-down, height-up** column (`VStackStretch`), use **`Pad`**, **`MaxWidth`**, **`HSpread`**, **`HSplit`**, **`HCenter`**, and **`HDivider`**. Inside a **bottom-up** container (`VStack` or `HStack`), pass explicit sizes to top-down children (`\HSpread(width: ...)`, `\HSplit(width: ...)`, `\HDivider(width: ...)`, `\VDivider(height: ...)`, `\HCenter(width: ...)`) or use **`PadOut`** / **`VCenter`**.

---

With packages, modules, overloading, style bundles, and `std:layout` in hand, you have the building blocks for structured, reusable layouts. Next, we'll look at DirectedType's visual primitives—`\Window`, painter's order (`z`), `\Rect`, `\Line`, `\Image`, `\Shadow`, `\Clip`, and `ScrollView`.
