# Modules, Components & Composition Patterns

- [Packages & Modules](#packages--modules)
- [Importing with \use](#importing-with-use)
- [Visibility (\export and \private)](#visibility-export-and-private)
- [Component Overloading](#component-overloading)
  - [Defining Overloads](#defining-overloads)
  - [Overload Disjointness & Ambiguity Rules](#overload-disjointness--ambiguity-rules)
  - [How Call-Site Selection Works](#how-call-site-selection-works)
- [Style & Theme Components](#style--theme-components)
  - [Shared Theme Files (theme/default.dt)](#shared-theme-files-themedefaultdt)
- [Standard Layout Library Tour (std:layout)](#standard-layout-library-tour-stdlayout)
  - [Stacks: VStack, HStack, VStackStretch, HStackStretch](#stacks-vstack-hstack-vstackstretch-hstackstretch)
  - [Padding: Pad, PadIn, PadOut](#padding-pad-padin-padout)
  - [Alignment & Centering: Center, CenterNoClamp, HCenter, VCenter, HCenterUp, VCenterUp, Align](#alignment--centering-center-centernoclamp-hcenter-vcenter-hcenterup-vcenterup-align)
  - [Spacing & Dividers: Spacer, HDivider, VDivider](#spacing--dividers-spacer-hdivider-vdivider)
  - [Choosing the Right Component for Your DAG Direction](#choosing-the-right-component-for-your-dag-direction)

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

Import paths are **unquoted**, omit `.dt`, and always start from a package root (relative paths like `./` or `../` are not used):

* **`/path/File`** — resolves `path/File.dt` from your current package's root (`dt.toml`).
* **`std:path/File`** — resolves from DirectedType's built-in standard library (e.g., `std:layout/VStack`, `std:Align`, `std:text/Link`).
* **`pkg:path/File`** — resolves from a dependency declared in `dt.toml` (e.g., `material:Button`).

DirectedType has two forms of `\use`:

```dt
// 1. Single-symbol import: imports ONLY the symbol with the same name as the file,
//    with an optional `as` alias
\use std:layout/VStack
\use std:layout/HStack as Row
\use /examples/components/Card

// 2. Named import: imports ONLY the listed symbols from that file
\use { card_light, card_dark as dark_surface } from /theme/default
```

Trailing semicolons on `\use` statements are optional.

Use **form 1** for single-component files like `VStack.dt` or `Card.dt`—it imports *only* the symbol matching the filename (`VStack` or `Card`), leaving any other definitions in that file out of your scope. Use **form 2** for files with multiple tokens or helpers (like `/theme/default`, or when pulling `{ Card, CardStyle }` from one file). Every name you bring in appears explicitly in a `\use` line, so you can always see which file defines it.

Built-in components (`\Rect`, `\Text`, `\Font`, `\Window`, `\Clip`, `\Image`, `\Line`, etc.) are always available without importing them. Imports stay local to the file that writes them—if `VStack` uses `Align` internally, you still write `\use std:Align` when your own file uses `Align.Center`—and you can rename conflicting imports with `as`.

## Visibility (`\export` and `\private`)

Top-level declarations have three visibility levels:

* **No modifier (default) — package-internal:** usable by any file in the same package (`/...`), hidden from other packages.
* **`\export` — package-public:** usable both inside your package and by external packages (`pkg:...`).
* **`\private` — file-private:** usable only inside the file where it is defined.

Because package-internal is the default, you rarely need visibility keywords inside a document or site—every file in your package can freely import your components and themes. When writing a reusable library, mark its public API with `\export` and hide file-local helpers with `\private`:

```dt
// Badge.dt — inside a reusable UI package

\private \let default_radius = 10px;

// Package-internal (default): usable by other files in this package, hidden externally
\Component BadgeFrame(x: Distance, y: Distance, width: Distance, height: Distance, color: Color) {
    \Rect(x, y, width, height, color, radius: default_radius)
}

// Package-public: part of this package's external API
\export \Component Badge(x: Distance = 0px, y: Distance = 0px, label: String, color: Color = #2563eb, env font: Font) {
    \alias width = lbl.width + 14px;
    \alias height = 20px;
    \BadgeFrame(x, y, width, height, color)
    \let lbl = \Text(x: x + 7px, y: y + (height - lbl.height) / 2) { \(label) }
}
```

If a component has multiple overloads in the same file, all of them must share the same visibility.

## Component Overloading

In a single-pass DAG layout engine, a component's sizing mode determines the direction of its dependency edges:

* A component with **top-down width** accepts `width: Distance` as an input parameter and passes width down to its children.
* A component with **bottom-up width** omits `width` from its parameters and computes `\alias width = ...` from its children or content.

If you try to merge both modes into one signature with a sentinel default (like `width: Distance = 0` and `width > 0 ? width : parent.width`), the unused `parent.width` branch can remain in the dependency graph and trigger phantom cycle errors whenever the component is placed inside a bottom-up container.

DirectedType solves this with **compile-time component overloading**: multiple `\Component` definitions can share the same name as long as their parameter signatures are statically unambiguous.

### Defining Overloads

In the [Introduction](intro.html), we briefly saw `\Rectangle` overloaded by `(area, width)` and `(area, height)`. Each overload exposes the missing dimension as an `\alias`, so both produce the same `width` and `height` public ports while computing them in opposite directions:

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

Notice that both boxes have the exact same area (`4800px²`): the blue box takes `width: 120px` and derives `height = 40px`, while the purple box takes `height: 60px` and derives `width = 80px`.

The standard library uses this exact pattern everywhere:

* **`PadIn`** defines four overloads: 2D uniform (`padding`), 2D asymmetric (`padding_x`, `padding_y`), 1D horizontal (`padding_x` only, passing height bottom-up), and 1D vertical (`padding_y` only, passing width bottom-up).
* **`HDivider`** defines two overloads: a fluid divider that spans `parent.width` (no `width` parameter, exposes `\alias width = parent.width`), and a fixed divider that requires `width: Distance`.
* **`VStackStretch`** defines two overloads: `(width, height)` for a fixed box, and `(width)` with `\alias height` derived bottom-up from children.

### Overload Disjointness & Ambiguity Rules

To guarantee that overload resolution never relies on fragile heuristics, the compiler enforces a strict **definition-time disjointness rule**:

> Two overloads of the same component are valid together if and only if **at least one of them requires a parameter that the other overload does not accept at all** (neither as a required parameter nor as an optional parameter).

Equivalently, if every required parameter of overload A is accepted by overload B, *and* every required parameter of overload B is accepted by overload A, then a caller passing the union of both required sets could match both overloads. The compiler rejects such pairs immediately when the component is defined—even before any call site is written:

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

Look at why `PadIn`'s 1D and 2D overloads *do* pass this check:

* 2D asymmetric `PadIn(padding_x, padding_y, ...)` requires both `padding_x` and `padding_y`.
* 1D horizontal `PadIn(padding_x, ...)` does **not** accept `padding_y` at all—so the 2D overload requires a parameter (`padding_y`) outside the 1D overload's parameter set.
* Similarly, in `HDivider`, the fluid overload exposes `width` as an `\alias` rather than a parameter, so the fixed overload's required `width` parameter separates the two cleanly.

### How Call-Site Selection Works

When you instantiate an overloaded component like `\PadIn(padding_x: 16px) { ... }`, the compiler collects all ports supplied to that instance from three sources:

1. Explicit arguments written on the element (`padding_x: 16px`).
2. Ambient ports pushed down by the enclosing parent's `\Children(...)` directive (for example, `x`, `y`, or `width`).
3. Matching `\env` bindings in scope for `env` parameters.

It then selects the unique overload whose required parameters are all satisfied and whose parameter list accepts every supplied port.

Because ports injected by `\Children(...)` participate in overload selection, the exact same component literal can resolve to different overloads depending on its parent container. In the example below, `\Tag` has an intrinsic-width overload (blue) and a fixed-width overload (teal). Neither call site writes `width:`, yet placing `\Tag` inside `\StretchedList` supplies `width` via `\Children` and switches it to the second overload:

```dt
\env font = \Font(family: "Arial", size: 10pt, color: #ffffff);

// Overload 1: intrinsic width (does not accept a `width` parameter)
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

// Identical \Tag literals select different overloads based on their parent's \Children:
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

As components grow richer—cards with backgrounds, borders, corner radii, and padding, or buttons with normal, hover, and disabled colors—passing ten visual parameters into every call site quickly becomes tedious.

Custom `\Component` definitions do **not** need spatial ports (`x`, `y`, `width`, `height`) and can act like simple structs. This is useful for bundling visual properties into style components:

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

// Component that consumes a NoteStyle via an env parameter (overridable per instance)
\Component NoteCard(
    x: Distance = parent.left,
    y: Distance = parent.top,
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

\HStack(gap: 14px) {
    \NoteCard(title: "Light Theme") {
        Uses the ambient env note_style automatically.
    }
    \NoteCard(title: "Dark Override", note_style: dark_note) {
        Overrides note_style for just this instance.
    }
}
```

<img src="images/modules_and_components/example_3.png" alt="Example 3" width="442" height="105">

This pattern combines two strengths of DirectedType:

* **Overloaded style constructors** (like `NoteStyle` above, or `CardStyle` and `LinkStyle` in the repository) let callers pass either compact uniform values (`padding: 12px`) or detailed per-axis/per-state values (`padding_x: 14px, padding_y: 12px`), while exposing a uniform set of aliases (`style.padding_x`, `style.padding_y`) to consumer components.
* **Environmental propagation (`\env`)** lets you set a theme once for an entire document or section (`\env note_style = light_note;`) while still permitting local overrides (`note_style: dark_note`) on any individual instance.

### Shared Theme Files (`theme/default.dt`)

In larger projects, you collect reusable style tokens into a dedicated theme file and import only what you need. DirectedType ships with [`theme/default.dt`](../../theme/default.dt), which defines ready-to-use `CardStyle` (`card_light`, `card_dark`), `ButtonStyle` (`button_primary`, `button_secondary`, `button_outline`, `button_danger`, `button_success`, `button_ghost`), and `LinkStyle` (`link_default`, `link_subtle`, `link_danger`) presets:

```dt
\use std:layout/HStack
\use /examples/components/Card
\use { card_light, card_dark } from /theme/default;

\HStack(gap: 14px) {
    \Card(style: card_light, width: 204px, gap: 6px) {
        \Text(font: \Font(family: "Arial", size: 11pt, weight: 700, color: #0f172a)) { card_light }
        \Text(font: \Font(family: "Arial", size: 10pt, color: #475569)) { Imported directly from theme/default.dt. }
    }
    \Card(style: card_dark, width: 204px, gap: 6px) {
        \Text(font: \Font(family: "Arial", size: 11pt, weight: 700, color: #f8fafc)) { card_dark }
        \Text(font: \Font(family: "Arial", size: 10pt, color: #cbd5e1)) { Same Card component, swapped style bundle. }
    }
}
```

<img src="images/modules_and_components/example_4.png" alt="Example 4" width="458" height="118">

## Standard Layout Library Tour (`std:layout`)

Rather than rewriting `prev ? prev.bottom + gap : y` or centering math in every document, DirectedType provides a small, orthogonal set of layout primitives in `std:layout`. Each component encodes one clear DAG flow so you can compose arbitrarily complex layouts without guessing how constraints propagate.

### Stacks: `VStack`, `HStack`, `VStackStretch`, `HStackStretch`

Stacks arrange any number of children sequentially along a main axis with an optional `gap`:

* **`VStack`** stacks children top-to-bottom (`y: prev ? prev.bottom + gap : y`). By default, both `width` (`max(min_width, max(children.width))`) and `height` (`max(min_height, sum(children.height) + ...)`) flow **bottom-up** from children. Cross-axis alignment is controlled with `align: Align` (`Align.Left` default, `Align.Center`, or `Align.Right`).
* **`HStack`** stacks children left-to-right (`x: prev ? prev.right + gap : x`). Both `width` and `height` default to **bottom-up**, with cross-axis `align` (`Align.Top` default, `Align.Center`, or `Align.Bottom`).
* **`VStackStretch`** is the workhorse for document columns and vertical panels: it **requires `width`** (or receives `width` from its parent) and **pushes `width` down** to every child so text wraps and cards fill the column cleanly. It provides two overloads: `(width)` with bottom-up `height`, and `(width, height)` for a fixed box.
* **`HStackStretch`** is the horizontal counterpart: it **requires `height`** and **pushes `height` down** to every child (with `(height)` for bottom-up `width` and `(width, height)` for a fixed box).

Here is a side-by-side comparison of `VStack(align: Align.Center)` (intrinsic child widths, centered) and `VStackStretch(width: 140px)` (every child stretched to `140px`):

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

\HStack(gap: 24px) {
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

Notice that inside `\VStackStretch`, the `\Chip` elements do not even specify a `width`—they inherit `width: 140px` automatically from `\VStackStretch`'s `\Children(...)`.

### Padding: `Pad`, `PadIn`, `PadOut`

All three padding containers wrap a **single child** (`\assert children.len == 1`) and differ strictly in which axes flow top-down vs bottom-up:

* **`Pad`** follows the standard **width-down, height-up** document flow: it receives `width` from its parent (defaulting to `parent.width - 2 * (x - parent.left)`), subtracts `2 * padding_x` before passing `width` to its child, and computes its own `\alias height = only(children.height) + 2 * padding_y`. Accepts `padding` (default `0px`), or overrides `padding_x` and `padding_y`.
* **`PadIn`** pushes dimensions **inward (top-down)** from the parent to the child. Its four overloads cover 2D uniform (`padding`), 2D asymmetric (`padding_x, padding_y`), 1D horizontal (`padding_x`, height bottom-up), and 1D vertical (`padding_y`, width bottom-up).
* **`PadOut`** expands dimensions **outward (bottom-up)** around the child's intrinsic size. Its six overloads cover 2D uniform (`padding`), 2D asymmetric (`padding_x, padding_y`), 1D `padding_x` (with either bottom-up height or top-down `height` pass-through), and 1D `padding_y` (with either bottom-up width or top-down `width` pass-through).

```dt
\use std:layout/HStack
\use std:layout/Center
\use std:layout/Pad
\use std:layout/PadIn
\use std:layout/PadOut

\env font = \Font(family: "Arial", size: 10pt, color: #0f172a);

// Helper frame that outlines whatever size its single child resolves to
\Component Frame(x: Distance = parent.left, y: Distance = parent.top) {
    \alias width = only(children.width);
    \alias height = only(children.height);
    \Rect(x, y, width, height, color: #f8fafc, border_color: #94a3b8, border_width: 1px, radius: 6px)
    \Children(x: x, y: y)
}

\Component LabeledBox(x: Distance = parent.left, y: Distance = parent.top, width: Distance, height: Distance, color: Color, label: String, env font: Font) {
    \Rect(x, y, width, height, color, radius: 4px)
    \Center(x, y, width, height) { \Text { \(label) } }
}

\HStack(gap: 14px) {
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

<img src="images/modules_and_components/example_6.png" alt="Example 6" width="402" height="100">

### Alignment & Centering: `Center`, `CenterNoClamp`, `HCenter`, `VCenter`, `HCenterUp`, `VCenterUp`, `Align`

Cross-axis alignment enums live in `std:Align`:

```dt
\Enum Align {
    Left, Center, Right,
    Justify, JustifyAll,
    Top, Bottom, Stretch,
}
```

(`Left`, `Center`, `Right`, `Justify`, and `JustifyAll` are also used by `\ParagraphStyle`, while `VStack` uses `Left`/`Center`/`Right` and `HStack` uses `Top`/`Center`/`Bottom`.)

For centering a child inside available space, `std:layout` provides six focused containers so the off-axis always flows in the direction your layout needs:

* **`Center`** — centers a single child both horizontally and vertically. If the child is larger than the parent, `max(0, ...)` clamps the offset to the parent's `left`/`top` edge and expands `Center`'s own `width`/`height` to fit the child.
* **`CenterNoClamp`** — centers one or more children geometrically within the parent's exact `width`/`height` without clamping (so a child wider than the container overflows symmetrically on both sides).
* **`HCenter`** vs **`HCenterUp`** — both center a single child horizontally. `HCenter` takes its height **top-down** (`parent.bottom - y`), whereas `HCenterUp` takes its height **bottom-up** (`\alias height = only(children.height)`). Use `HCenterUp` inside vertical stacks so the container shrinks vertically to fit the centered item!
* **`VCenter`** vs **`VCenterUp`** — mirror image for vertical centering. `VCenter` takes its width **top-down** (`parent.right - x`), whereas `VCenterUp` takes its width **bottom-up** (`\alias width = only(children.width)`). Use `VCenterUp` inside horizontal rows (`HStackStretch`)!

```dt
\use std:layout/VStackStretch
\use std:layout/HStackStretch
\use std:layout/Center
\use std:layout/HCenterUp
\use std:layout/VCenterUp
\use std:layout/Pad

\env font = \Font(family: "Arial", size: 10pt, color: #0f172a);

\Component Pill(x: Distance = parent.left, y: Distance = parent.top, label: String, color: Color) {
    \env font = \Font(family: "Arial", size: 9pt, weight: 700, color: #ffffff);
    \alias width = lbl.width + 14px;
    \alias height = 20px;
    \Rect(x, y, width, height, color, radius: 10px)
    \Center(x, y, width, height) {
        \let lbl = \Text { \(label) }
    }
}

\let card = \Pad(x: 0, y: 0, width: 280px, padding: 12px) {
    \VStackStretch(gap: 10px) {
        // HCenterUp centers horizontally while shrinking height to its text
        \HCenterUp {
            \Text(font: \Font(family: "Arial", size: 11pt, weight: 700, color: #0f172a)) {
                Centered Header (HCenterUp)
            }
        }

        // HStackStretch pushes height: 32px down; VCenterUp centers vertically & keeps intrinsic width
        \HStackStretch(height: 32px, gap: 8px) {
            \VCenterUp { \Pill(label: "NEW", color: #16a34a) }
            \VCenterUp { \Text { Aligned on midline (VCenterUp) } }
        }
    }
}
\Rect(x: card.x, y: card.y, width: card.width, height: card.height, color: #f8fafc, border_color: #cbd5e1, border_width: 1px, radius: 8px, z: -1)
```

<img src="images/modules_and_components/example_7.png" alt="Example 7" width="316" height="113">

### Spacing & Dividers: `Spacer`, `HDivider`, `VDivider`

When a uniform `gap` isn't enough—for instance, when you want extra breathing room before a footer or a hairline rule separating sections—use `Spacer`, `HDivider`, and `VDivider`:

* **`Spacer`** is a non-rendering spatial element with three overloads:
  * `\Spacer(height: 16px)` inside a vertical stack (`\alias width = 0px`).
  * `\Spacer(width: 24px)` inside a horizontal stack (`\alias height = 0px`).
  * `\Spacer(width: 16px, height: 16px)` for explicit 2D separation.
* **`HDivider`** draws a horizontal hairline (`thickness: Distance = 1px`, `color: Color = #334155`). It has two overloads: fluid (`\alias width = parent.width`) and fixed (`width: Distance`).
* **`VDivider`** draws a vertical hairline (`thickness: Distance = 1px`, `color: Color = #334155`). It also has fluid (`\alias height = parent.height`) and fixed (`height: Distance`) overloads.

```dt
\use std:layout/VStackStretch
\use std:layout/HStackStretch
\use std:layout/VCenterUp
\use std:layout/Pad
\use std:layout/Spacer
\use std:layout/HDivider
\use std:layout/VDivider

\env font = \Font(family: "Arial", size: 10pt, color: #334155);

\let panel = \Pad(x: 0, y: 0, width: 260px, padding: 14px) {
    \VStackStretch(gap: 8px) {
        \Text(font: \Font(family: "Arial", size: 11pt, weight: 700, color: #0f172a)) { Deployment Summary }
        \HDivider(color: #cbd5e1)
        \Text { All checks passed across 3 regions. }
        \Spacer(height: 4px)
        \HStackStretch(height: 22px, gap: 10px) {
            \VCenterUp { \Text(font: \Font(family: "Arial", size: 9pt, weight: 700, color: #16a34a)) { US-East: OK } }
            \VDivider(color: #cbd5e1)
            \VCenterUp { \Text(font: \Font(family: "Arial", size: 9pt, weight: 700, color: #2563eb)) { EU-West: OK } }
            \Spacer(width: 8px)
            \VCenterUp { \Text(font: \Font(family: "Arial", size: 9pt, color: #64748b)) { 42ms } }
        }
    }
}
\Rect(x: panel.x, y: panel.y, width: panel.width, height: panel.height, color: #ffffff, border_color: #cbd5e1, border_width: 1px, radius: 8px, z: -1)
```

<img src="images/modules_and_components/example_8.png" alt="Example 8" width="296" height="144">

### Choosing the Right Component for Your DAG Direction

Every DAG cycle in layout comes from pairing a container that reads a dimension *bottom-up* with a child that reads the same dimension *top-down* (or vice versa). Use this reference table to pick the library component whose width and height flow match its parent and children:

| Component | Children | Width Flow | Height Flow | Common Use |
| :--- | :---: | :--- | :--- | :--- |
| **`VStack`** | Any | Bottom-up *(or explicit)* | Bottom-up *(or explicit)* | Compact vertical lists, icon+label stacks |
| **`HStack`** | Any | Bottom-up *(or explicit)* | Bottom-up *(or explicit)* | Button bars, inline badges, side-by-side cards |
| **`VStackStretch(width)`** | Any | **Top-down** (pushed to children) | **Bottom-up** | Document columns, cards, form sections |
| **`VStackStretch(width, height)`** | Any | **Top-down** (pushed to children) | **Top-down** (fixed) | Fixed-height panels with stretched rows |
| **`HStackStretch(height)`** | Any | **Bottom-up** | **Top-down** (pushed to children) | Toolbars, metadata strips with `VDivider` |
| **`HStackStretch(width, height)`** | Any | **Top-down** (fixed) | **Top-down** (pushed to children) | Fixed-size header bars |
| **`Pad`** | `1` | **Top-down** (inset to child) | **Bottom-up** (+ `2 * padding_y`) | Standard width-down, height-up page/card padding |
| **`PadIn(padding)` / `(padding_x, padding_y)`** | `1` | **Top-down** (inset to child) | **Top-down** (inset to child) | Insetting content inside a fixed-size box |
| **`PadIn(padding_x)`** | `1` | **Top-down** (inset to child) | **Bottom-up** (pass-through) | Horizontal page margins in a vertical flow |
| **`PadIn(padding_y)`** | `1` | **Bottom-up** (pass-through) | **Top-down** (inset to child) | Vertical inset inside a fixed-height row |
| **`PadOut(padding)` / `(padding_x, padding_y)`** | `1` | **Bottom-up** (+ `2 * padding_x`) | **Bottom-up** (+ `2 * padding_y`) | Wrapping intrinsic badges, pills, or fixed boxes |
| **`PadOut(padding_x)`** / **`(padding_x, height)`** | `1` | **Bottom-up** (+ `2 * padding_x`) | Bottom-up / Top-down pass-through | Horizontal padding around intrinsic items in a row |
| **`PadOut(padding_y)`** / **`(padding_y, width)`** | `1` | Bottom-up / Top-down pass-through | **Bottom-up** (+ `2 * padding_y`) | Vertical padding around wrapped text in a column |
| **`Center`** | `1` | Top-down (min-clamped by child) | Top-down (min-clamped by child) | Centering a label inside a button or box |
| **`CenterNoClamp`** | Any | **Top-down** (strict parent bounds) | **Top-down** (strict parent bounds) | Unclamped overlays or multi-child centering |
| **`HCenter`** | `1` | Top-down (min-clamped by child) | **Top-down** (`parent.bottom - y`) | Horizontally centering inside a fixed-height box |
| **`HCenterUp`** | `1` | Top-down (min-clamped by child) | **Bottom-up** (`only(children.height)`) | Horizontally centering headings/figures in a `VStackStretch` |
| **`VCenter`** | `1` | **Top-down** (`parent.right - x`) | Top-down (min-clamped by child) | Vertically centering inside a fixed-width box |
| **`VCenterUp`** | `1` | **Bottom-up** (`only(children.width)`) | Top-down (min-clamped by child) | Vertically centering badges/text in an `HStackStretch` |
| **`HDivider`** *(fluid / fixed)* | `0` | Top-down (`parent.width`) / Explicit | Explicit (`thickness`) | Separating sections in `VStackStretch` (fluid) or `VStack` (fixed) |
| **`VDivider`** *(fluid / fixed)* | `0` | Explicit (`thickness`) | Top-down (`parent.height`) / Explicit | Separating items in `HStackStretch` (fluid) or `HStack` (fixed) |
| **`Spacer`** | `0` | Explicit (or `0px`) | Explicit (or `0px`) | Inserting custom gaps inside stacks |

> **Rule of thumb:** In a standard **width-down, height-up** column (`VStackStretch`), reach for **`Pad`**, **`HCenterUp`**, and fluid **`HDivider`**. Inside an intrinsic **bottom-up** container (`VStack` or `HStack`), avoid fluid children that read `parent.width` or `parent.height`—use **`PadOut`**, **`VCenterUp`**, and fixed-size dividers (`\HDivider(width: ...)` / `\VDivider(height: ...)`) instead.

---

With modules, overloading, style bundles, and the standard layout library in hand, you can structure reusable layouts cleanly without fighting dependency cycles. Next, we'll look at DirectedType's visual primitives—`\Window`, painter's order (`z`), `\Rect`, `\Line`, `\Image`, `\Shadow`, `\Clip`, and `ScrollView`.
