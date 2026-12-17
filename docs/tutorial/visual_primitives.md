# Visual Primitives, Clipping & Scrolling

- [\Window & the Ambient window](#window--the-ambient-window)
  - [Configuring \Window(...)](#configuring-window)
  - [Reading window. Properties](#reading-window-properties)
- [Painter's Order & z-Index](#painters-order--z-index)
- [\Rect](#rect)
  - [Fills, Borders & Corner Radii](#fills-borders--corner-radii)
  - [Opacity & Cursor](#opacity--cursor)
- [\Line & Graphics](#line--graphics)
  - [Endpoint Caps (LineCap)](#endpoint-caps-linecap)
  - [Vector Arrows (std:graphics/Arrow)](#vector-arrows-stdgraphicsarrow)
- [\Image](#image)
  - [Aspect-Ratio-Preserving Overloads](#aspect-ratio-preserving-overloads)
  - [Styling & Output Ports](#styling--output-ports)
- [\Shadow](#shadow)
- [\Clip, \Box, and ScrollView](#clip-box-and-scrollview)
  - [\Box: Invisible Spatial Bounds](#box-invisible-spatial-bounds)
  - [\Clip: Hardware Clipping Layers](#clip-hardware-clipping-layers)
  - [Clip Escape Hatches](#clip-escape-hatches)
  - [GPU Scroll Translation (scroll_x & scroll_y)](#gpu-scroll-translation-scroll_x--scroll_y)
  - [Interactive Scrolling with std:layout/ScrollView](#interactive-scrolling-with-stdlayoutscrollview)

In [Modules, Components & Composition Patterns](modules_and_components.html), we organized components into packages, overloaded layout directions, and toured `std:layout`. Those layout containers compute *where* elements go; visual primitives are the leaf building blocks that actually put pixels on screen (and vectors into PDFs).

This chapter covers DirectedType's built-in visual and viewport primitives—`\Window`, painter's order and `z`-index, `\Rect`, `\Line`, `\Image`, `\Shadow`, `\Clip`, and `\Box`—along with standard-library vector graphics (`std:graphics/Arrow`) and scrollable containers (`std:layout/ScrollView`).

All built-in primitives (and the `LineCap` enum) are available automatically without `\use`. Standard-library components like `Arrow` and `ScrollView` are imported with `\use std:...`.

## `\Window` & the Ambient `window`

Every `.dt` document lives inside an implicit root node named `window`. Even without writing any configuration, every expression in your document can read live viewport properties such as `window.width`, `window.height`, and `window.dpi`.

When you want to customize the OS window title, root scrollbars, base DPI, or minimum viewport size, add an optional `\Window(...)` declaration at the top level of your document:

```dt
\Window(
    title: "Dashboard",
    vscroll: true,
    hscroll: false,
    dpi: 96.0,
    min_width: 480px,
    min_height: 320px
)

\env font = \Font(family: "Arial", size: 12pt, color: #0f172a);

// A sticky banner pinned to the top of the viewport while scrolling,
// switching to a flat print-friendly header when exported to PDF.
\let bar_color = window.is_print ? #ffffff : #0f172a;
\let text_color = window.is_print ? #0f172a : #ffffff;

\Rect(
    x: 0,
    y: window.is_print ? 0 : window.scroll_y,
    width: window.width,
    height: 44px,
    z: 10,
    color: bar_color
)
\Text(
    x: 16px,
    y: (window.is_print ? 0 : window.scroll_y) + 14px,
    z: 11,
    font: \Font(family: "Arial", size: 12pt, weight: 700, color: text_color)
) { Dashboard }
```

### Configuring `\Window(...)`

`\Window(...)` accepts no `{ ... }` body, may appear at most once in a document, and must be placed at the top level:

| Port | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `title` | `String` | `""` | Native OS window title in the interactive viewer. |
| `vscroll` | `Boolean` | `true` | Enables or disables root vertical scrolling and the vertical scrollbar. |
| `hscroll` | `Boolean` | `true` | Enables or disables root horizontal scrolling and the horizontal scrollbar. |
| `dpi` | `Float` | `96.0` | Logical pixels per inch used to convert physical units (`in`, `pt`, `cm`, `mm`) to `px`. |
| `min_width` | `Distance` | `0px` | Non-negative minimum layout width floor. When `hscroll: false`, hints the minimum OS window width; when the viewport narrows below `min_width`, horizontal scrolling activates automatically. |
| `min_height` | `Distance` | `0px` | Non-negative minimum layout height floor. When `vscroll: false`, hints the minimum OS window height; when the viewport shrinks below `min_height`, vertical scrolling activates automatically. |

Placing `\Window(...)` inside a `\Component` or element block is rejected at compile time:

```dt
\Component BadWrapper {
    \Window(title: "Not allowed here")
}

\BadWrapper
```

```text
Compile error: \Window declaration cannot be nested inside another element or component (2:5)
```

### Reading `window.*` Properties

Any expression in the DAG can read the ambient `window` node's output ports:

| Property | Type | Description |
| :--- | :--- | :--- |
| `window.x`, `window.left` | `Distance` | Always `0px`. |
| `window.y`, `window.top` | `Distance` | Always `0px`. |
| `window.width`, `window.right` | `Distance` | Current logical width of the viewport (updates live on resize). |
| `window.height`, `window.bottom` | `Distance` | Current logical height of the viewport (updates live on resize). |
| `window.scroll_x` | `Distance` | Current horizontal scroll offset of the root viewport (`0px` when scrolled to the left edge). |
| `window.scroll_y` | `Distance` | Current vertical scroll offset of the root viewport (`0px` when scrolled to the top). |
| `window.is_print` | `Boolean` | `false` in the interactive viewer and headless screen rendering; `true` when compiling to PDF (`dt2pdf`). |
| `window.dpi` | `Float` | Active logical DPI (configured by `\Window(dpi: ...)` or default `96.0`). |
| `window.min_width`, `window.min_height` | `Distance` | Configured minimum viewport floors (`0px` if unset). |
| `window.clip` | `Clip` | Root unclipped viewport clip reference (used as the default `env clip` and as an escape hatch out of nested clips). |

> **Tip:** Nodes whose vertical position depends on `window.scroll_y` (or horizontal position depends on `window.scroll_x`) are automatically excluded when the viewer computes scrollable content bounds. That means sticky toolbars or floating controls pinned to `window.scroll_y` won't cause the scrollbar to grow infinitely as you scroll down.

## Painter's Order & `z`-Index

Every paint primitive (`\Rect`, `\Line`, `\Image`, `\Text`) accepts an optional `z: Integer = 0` port that controls stacking order.

DirectedType paints the scene using a straightforward **painter's algorithm**:

1. Primitives are sorted primarily by **`z` ascending**—smaller values paint first (behind), larger values paint later (in front). Negative values (such as `z: -1`) paint behind default `z: 0` elements.
2. Ties with the same `z` are broken by **declaration (DOM tree) order**—elements declared later in the document paint on top of earlier ones.

Because `z` is an ordinary DAG port, you can promote a selected card, tooltip, or badge in front of later siblings—or tuck a decorative backdrop behind earlier ones—without reordering your DOM tree:

```dt
\env font = \Font(family: "Arial", size: 10pt, weight: 700, color: #ffffff);

// Left: default declaration order (all z: 0) — 1 behind 2 behind 3
\Text(x: 0, y: 0, font: \Font(family: "Arial", size: 9pt, weight: 700, color: #475569)) { Default order (z: 0) }

\Rect(x: 0,    y: 22px, width: 72px, height: 52px, radius: 8px, color: #ef4444)
\Text(x: 10px, y: 32px) { 1 }

\Rect(x: 28px, y: 40px, width: 72px, height: 52px, radius: 8px, color: #2563eb)
\Text(x: 38px, y: 50px) { 2 }

\Rect(x: 56px, y: 58px, width: 72px, height: 52px, radius: 8px, color: #f59e0b)
\Text(x: 66px, y: 68px) { 3 }

// Right: same declaration order, but Card 1 is lifted to z: 10 and a subtle backing band sits at z: -1
\Text(x: 170px, y: 0, font: \Font(family: "Arial", size: 9pt, weight: 700, color: #475569)) { Explicit z layering }

\Rect(x: 170px, y: 22px, width: 78px, height: 52px, radius: 8px, color: #ef4444, z: 10)
\Text(x: 180px, y: 32px, z: 10) { 1 (z: 10) }

\Rect(x: 204px, y: 40px, width: 102px, height: 52px, radius: 8px, color: #2563eb)
\Text(x: 254px, y: 48px) { 2 (z: 0) }

\Rect(x: 238px, y: 62px, width: 84px, height: 52px, radius: 8px, color: #f59e0b)
\Text(x: 256px, y: 88px) { 3 (z: 0) }

// Declared last, yet painted behind everything because z: -1
\Rect(x: 162px, y: 60px, width: 168px, height: 24px, radius: 6px, color: #cbd5e1, z: -1)
```

<img src="images/visual_primitives/example_1.png" alt="Example 1" width="366" height="150">

Notice that both Card 1's `\Rect` and its label `\Text` use `z: 10`: because the `\Text` is declared after the `\Rect` at the same `z`, the tie-breaker keeps the label on top of its own card while lifting both above Cards 2 and 3.

## `\Rect`

`\Rect` is the fundamental 2D shape primitive—used for card surfaces, buttons, badges, backgrounds, outlines, and interactive hit targets. `\Rect` is a leaf primitive and takes no children; to place content inside a rectangle, layer them with `\ZStack` or inside a custom `\Component`.

Its five required ports are `x`, `y`, `width`, `height`, and `color` (use `#00000000` for a transparent fill when you only want a border or shadow). Both `width` and `height` are implicitly asserted to be non-negative.

| Port | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `x`, `y`, `width`, `height` | `Distance` | *(required)* | Bounding box position and size (`width >= 0`, `height >= 0`). |
| `color` | `Color` | *(required)* | Fill color (`#00000000` for transparent). |
| `border_width` | `Distance` | `0px` | Stroke thickness drawn centered along the rectangle's outline. |
| `border_color` | `Color` | `#000000` | Stroke color when `border_width > 0px`. |
| `radius` | `Distance` | `0px` | Uniform corner rounding radius for all four corners. |
| `radius_left`, `radius_right` | `Distance` | `unset` | Override corner radius on both left or both right corners. |
| `radius_top`, `radius_bottom` | `Distance` | `unset` | Override corner radius on both top or both bottom corners. |
| `radius_top_left`, `radius_top_right`,<br>`radius_bottom_right`, `radius_bottom_left` | `Distance` | `unset` | Override individual corner radii (highest precedence). |
| `shadow` | `Shadow` | `\Shadow()` | Optional drop shadow bundle (see [`\Shadow`](#shadow)). |
| `opacity` | `Float` | `1.0` | Overall alpha multiplier in `0.0`–`1.0` (applies to fill, border, and shadow). |
| `cursor` | `String` | `"Default"` | Hover cursor in the interactive viewer (e.g., `"Pointer"` for clickable controls). |
| `z` | `Integer` | `0` | Stacking order. |
| `env clip` | `Clip` | `window.clip` | Active hardware clip layer (inherited automatically via `\env clip`). |

### Fills, Borders & Corner Radii

Corner radii resolve in order of increasing specificity:

1. `radius` sets all four corners.
2. `radius_left` / `radius_right` override the left or right pair of corners.
3. `radius_top` / `radius_bottom` override the top or bottom pair of corners.
4. `radius_top_left`, `radius_top_right`, `radius_bottom_right`, and `radius_bottom_left` override individual corners.

This lets you build tabs, segmented controls, chat bubbles, pills (`radius: height / 2`), and circles (`width == height`, `radius: width / 2`) without repeating all four corner ports:

```dt
\use std:layout/HStack
\use std:layout/VStack
\use std:layout/ZStack
\use std:layout/Center

\env font = \Font(family: "Arial", size: 9pt, weight: 600, color: #334155);

\HStack(x: 0, y: 0, gap: 12px) {
    // 1. Border-only outline (transparent fill)
    \ZStack(width: 72px, height: 48px) {
        \Rect(color: #00000000, border_color: #2563eb, border_width: 2px, radius: 8px)
        \Center { \Text(font: \Font(family: "Arial", size: 9pt, weight: 600, color: #2563eb)) { Outline } }
    }

    // 2. Top-rounded tab (radius_top)
    \ZStack(width: 72px, height: 48px) {
        \Rect(color: #e0f2fe, border_color: #0284c7, border_width: 1.5px, radius_top: 12px)
        \Center { \Text { Tab } }
    }

    // 3. Chat bubble (uniform radius with one sharp corner)
    \ZStack(width: 84px, height: 48px) {
        \Rect(color: #2563eb, radius: 14px, radius_bottom_left: 2px)
        \Center { \Text(font: \Font(family: "Arial", size: 9pt, weight: 600, color: #ffffff)) { Bubble } }
    }

    // 4. Pill (radius: height / 2)
    \ZStack(width: 72px, height: 32px) {
        \Rect(color: #16a34a, radius: 16px)
        \Center { \Text(font: \Font(family: "Arial", size: 9pt, weight: 600, color: #ffffff)) { Pill } }
    }

    // 5. Segmented control (radius_left + radius_right)
    \HStack(gap: 0px) {
        \ZStack(width: 44px, height: 32px) {
            \Rect(color: #0f172a, radius_left: 8px)
            \Center { \Text(font: \Font(family: "Arial", size: 9pt, weight: 600, color: #ffffff)) { Day } }
        }
        \ZStack(width: 52px, height: 32px) {
            \Rect(color: #f1f5f9, border_color: #cbd5e1, border_width: 1px, radius_right: 8px)
            \Center { \Text { Week } }
        }
    }
}
```

<img src="images/visual_primitives/example_2.png" alt="Example 2" width="480" height="84">

### Opacity & Cursor

`opacity` scales the alpha channel of a primitive's fill, border, and shadow together (`0.0` is fully invisible and skips painting; `1.0` is fully opaque). Unlike putting alpha directly in `color` (such as `#2563eb80`), `opacity` lets you fade an entire `\Rect`, `\Line`, `\Image`, or `\Text` uniformly with a single numeric expression:

```dt
\env font = \Font(family: "Arial", size: 9pt, weight: 700, color: #0f172a);

// Background stripe so translucency is clearly visible
\Rect(x: 0, y: 20px, width: 296px, height: 14px, radius: 4px, color: #0f172a)

\Rect(x: 8px,   y: 0, width: 62px, height: 54px, radius: 8px, color: #2563eb, opacity: 1.0)
\Rect(x: 80px,  y: 0, width: 62px, height: 54px, radius: 8px, color: #2563eb, opacity: 0.7)
\Rect(x: 152px, y: 0, width: 62px, height: 54px, radius: 8px, color: #2563eb, opacity: 0.4)
\Rect(x: 224px, y: 0, width: 62px, height: 54px, radius: 8px, color: #2563eb, opacity: 0.15)

\Text(x: 24px,  y: 62px) { 1.0 }
\Text(x: 96px,  y: 62px) { 0.7 }
\Text(x: 168px, y: 62px) { 0.4 }
\Text(x: 236px, y: 62px) { 0.15 }
```

<img src="images/visual_primitives/example_3.png" alt="Example 3" width="332" height="107">

For interactive elements in the viewer, pass `cursor: "Pointer"` on the `\Rect` (or `\Image` / `\Line` / `\Box`) that handles pointer events so the OS cursor switches to a hand icon on hover:

```dt
\Rect(
    x: 0,
    y: 0,
    width: 120px,
    height: 36px,
    radius: 8px,
    color: #2563eb,
    cursor: "Pointer"
)
```

## `\Line` & Graphics

`\Line` draws a stroked vector line segment from `(x1, y1)` to `(x2, y2)` at any angle.

| Port | Kind | Type | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `x1`, `y1`, `x2`, `y2` | Required Input | `Distance` | — | Start and end coordinates of the line segment. |
| `thickness` | Optional Input | `Distance` | `1px` | Stroke width of the line. |
| `color` | Optional Input | `Color` | `#000000` | Stroke color. |
| `cap` | Optional Input | `LineCap` | `LineCap.Butt` | Endpoint cap geometry (`Butt`, `Round`, or `Square`). |
| `opacity` | Optional Input | `Float` | `1.0` | Alpha multiplier (`0.0`–`1.0`). |
| `z`, `cursor`, `env clip` | Optional Input | — | `0`, `"Default"`, `window.clip` | Stacking order, hover cursor, and active clip layer. |
| `x`, `y` | Output | `Distance` | `min(x1, x2)`, `min(y1, y2)` | Top-left corner of the line's axis-aligned bounding box. |
| `width`, `height` | Output | `Distance` | `abs(x2 - x1)`, `abs(y2 - y1)` | Span of the line's bounding box (plus `left`, `top`, `right`, `bottom`). |
| `length` | Output | `Distance` | `hypot(x2 - x1, y2 - y1)` | Euclidean length of the segment. |

### Endpoint Caps (`LineCap`)

The built-in `LineCap` enum controls how thick lines terminate at `(x1, y1)` and `(x2, y2)`:

* **`LineCap.Butt`** *(default)* — cuts off flush right at the exact endpoints.
* **`LineCap.Round`** — adds a semicircle of radius `thickness / 2` beyond each endpoint.
* **`LineCap.Square`** — adds a flat half-thickness extension beyond each endpoint.

Below, two thin red guide lines mark the exact `x1` and `x2` coordinates so you can see how `Round` and `Square` extend past the endpoints:

```dt
\env font = \Font(family: "Arial", size: 10pt, color: #334155);

\let x_start = 110px;
\let x_end = 250px;

// Exact endpoint reference guides
\Line(x1: x_start, y1: 0, x2: x_start, y2: 96px, thickness: 1px, color: #ef4444, z: 5)
\Line(x1: x_end,   y1: 0, x2: x_end,   y2: 96px, thickness: 1px, color: #ef4444, z: 5)

\Text(x: 0, y: 12px) { LineCap.Butt }
\Line(x1: x_start, y1: 18px, x2: x_end, y2: 18px, thickness: 14px, color: #2563eb, cap: LineCap.Butt)

\Text(x: 0, y: 42px) { LineCap.Round }
\Line(x1: x_start, y1: 48px, x2: x_end, y2: 48px, thickness: 14px, color: #0d9488, cap: LineCap.Round)

\Text(x: 0, y: 72px) { LineCap.Square }
\Line(x1: x_start, y1: 78px, x2: x_end, y2: 78px, thickness: 14px, color: #7c3aed, cap: LineCap.Square)
```

<img src="images/visual_primitives/example_4.png" alt="Example 4" width="298" height="144">

For simple horizontal or vertical hairline dividers inside layout stacks, remember that `std:layout/HDivider` and `std:layout/VDivider` (introduced in [Modules, Components & Composition Patterns](modules_and_components.html)) automatically receive `width` or `height` from their enclosing stack.

### Vector Arrows (`std:graphics/Arrow`)

Because `\Line` takes arbitrary DAG expressions for its endpoints, you can compose higher-level vector graphics directly as `.dt` components. The standard library ships **`std:graphics/Arrow`** (`components/graphics/Arrow.dt`), which computes normalized direction and perpendicular vectors with `hypot` and draws a shaft plus two arrowhead wings from three `\Line` primitives.

`Arrow` accepts `x1`, `y1`, `x2`, `y2`, plus optional `thickness` (`2px`), `color` (`#334155`), `head_length` (`max(8px, thickness * 4)`), `head_width` (`max(8px, thickness * 4)`), and `cap` (`LineCap.Round`). It also exposes `x`, `y`, `width`, `height`, `left`, `top`, `right`, `bottom`, and `length`.

Wiring `Arrow` endpoints directly to sibling box ports keeps diagrams anchored automatically if any box moves or resizes:

```dt
\use std:graphics/Arrow
\use std:layout/ZStack
\use std:layout/Center

\env font = \Font(family: "Arial", size: 10pt, weight: 600, color: #0f172a);

\Component DiagramNode(x: Distance, y: Distance, label: String, accent: Color, env font: Font) {
    \alias width = 96px;
    \alias height = 40px;
    \ZStack(x, y, width, height) {
        \Rect(color: #ffffff, border_color: accent, border_width: 2px, radius: 8px)
        \Center { \Text { \(label) } }
    }
}

\let dom = \DiagramNode(x: 0,     y: 34px, label: "DOM Tree", accent: #2563eb);
\let dag = \DiagramNode(x: 136px, y: 0,    label: "DAG Eval", accent: #7c3aed);
\let gpu = \DiagramNode(x: 136px, y: 68px, label: "GPU Scene", accent: #0d9488);

\Arrow(
    x1: dom.right + 4px,
    y1: dom.top + dom.height / 2,
    x2: dag.left - 4px,
    y2: dag.top + dag.height / 2,
    color: #7c3aed
)

\Arrow(
    x1: dom.right + 4px,
    y1: dom.top + dom.height / 2,
    x2: gpu.left - 4px,
    y2: gpu.top + gpu.height / 2,
    color: #0d9488
)

\Arrow(
    x1: dag.left + dag.width / 2,
    y1: dag.bottom + 3px,
    x2: gpu.left + gpu.width / 2,
    y2: gpu.top - 3px,
    thickness: 1.5px,
    head_length: 6px,
    head_width: 6px,
    color: #64748b
)
```

<img src="images/visual_primitives/example_5.png" alt="Example 5" width="268" height="144">

## `\Image`

`\Image` embeds raster and vector images directly into the layout DAG:

* **Raster formats:** PNG and JPEG. The compiler preloads and validates assets upfront, automatically applies JPEG EXIF orientation tags so photos always appear upright, and reads embedded DPI metadata (PNG `pHYs` chunks and JPEG EXIF/JFIF density headers).
* **Vector format:** SVG. SVGs are parsed into resolution-independent vector trees, rendering razor-sharp at any display scale factor or PDF zoom level.

The `src` port has type `Path` and is written as a string path resolved relative to the current `.dt` file (falling back to the document directory).

### Aspect-Ratio-Preserving Overloads

To prevent accidental stretching or distortion, `\Image` provides **three mutually exclusive sizing overloads**—you specify at most one of `dpi`, `width`, or `height`, and the compiler computes the remaining dimensions from the file's intrinsic aspect ratio:

| Overload | Required Ports | Sizing Behavior | Computed Outputs |
| :--- | :--- | :--- | :--- |
| **1. Intrinsic / DPI** | `src`, `x`, `y` *(optional `dpi`)* | Uses the asset's intrinsic size: pixel dimensions scaled by `window.dpi / dpi` (where `dpi` defaults to `window.dpi`), or physical units (`in`, `pt`, `cm`, `mm`) for SVGs that declare them. | `width`, `height`, `aspect_ratio`, `file_dpi` |
| **2. Width-constrained** | `src`, `x`, `y`, `width` | Fixes `width` and preserves aspect ratio (`height = width / aspect_ratio`). Ideal inside `VStackStretch` or `MaxWidth`. | `height`, `aspect_ratio`, `file_dpi` |
| **3. Height-constrained** | `src`, `x`, `y`, `height` | Fixes `height` and preserves aspect ratio (`width = height * aspect_ratio`). Ideal inside `HStackStretch` or toolbars. | `width`, `aspect_ratio`, `file_dpi` |

Attempting to pass both `width` and `height` (or combining `dpi` with either) is caught as an overload error at compile time:

```dt
\Image(
    src: "../../examples/linkedin_assets/avatar_andrew.svg",
    x: 0,
    y: 0,
    width: 80px,
    height: 40px
)
```

```text
Compile error: No matching overload for component 'Image' with provided properties ["height", "src", "width", "x", "y"] (1:1)
```

### Styling & Output Ports

`\Image` shares the same framing ports as `\Rect`: uniform and per-corner `radius*` (clipping the image cleanly to rounded corners or circles), `border_width`, `border_color`, `shadow`, `opacity`, `z`, `cursor`, `env clip`, plus an optional `alt: String = ""` description.

It also exposes two metadata outputs:

* **`aspect_ratio: Float`** — intrinsic `width / height` ratio of the asset.
* **`file_dpi: Float`** — physical DPI stored in the PNG/JPEG header (falling back to `window.dpi` when absent).

Here is both a raster PNG and a vector SVG sized by width and height, with rounded corners, borders, and computed dimensions read back in the DAG:

```dt
\use std:layout/HStack
\use std:layout/VStack

\env font = \Font(family: "Arial", size: 9pt, color: #475569);

\HStack(x: 0, y: 0, gap: 20px) {
    // Raster PNG: width-constrained (height computed from aspect_ratio)
    \VStack(gap: 6px) {
        \let png = \Image(
            src: "../../examples/alice/images/tenniel_02.png",
            width: 110px,
            radius: 8px,
            border_color: #cbd5e1,
            border_width: 1px
        );
        \Text { PNG: \(png.width.to_px().to_fixed(0))x\(png.height.to_px().to_fixed(0))px }
        \Text { ratio: \(png.aspect_ratio.to_fixed(2)) }
    }

    // Vector SVG: height-constrained circular avatar (radius: height / 2)
    \VStack(gap: 6px) {
        \let avatar = \Image(
            src: "../../examples/linkedin_assets/avatar_andrew.svg",
            height: 84px,
            radius: 42px,
            border_color: #2563eb,
            border_width: 2px
        );
        \Text { SVG avatar: \(avatar.width.to_px().to_fixed(0))x\(avatar.height.to_px().to_fixed(0))px }
    }

    // Vector SVG: intrinsic size (default overload — no width, height, or dpi)
    \VStack(gap: 6px) {
        \let star = \Image(
            src: "../../examples/alice/images/asterism_star.svg"
        );
        \Text { Intrinsic SVG: \(star.width.to_px().to_fixed(0))x\(star.height.to_px().to_fixed(0))px }
    }
}
```

<img src="images/visual_primitives/example_6.png" alt="Example 6" width="436" height="234">

## `\Shadow`

`\Shadow` is a non-rendering styling bundle—like `\Font`—that defines a drop shadow passed to the `shadow:` port of `\Rect` or `\Image`.

| Port | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `offset_x` | `Distance` | `0px` | Horizontal shift (positive moves right). |
| `offset_y` | `Distance` | `0px` | Vertical shift (positive moves down). |
| `blur` | `Distance` | `0px` | Softness / Gaussian blur spread (`0px` produces a crisp hard-edged offset shadow). |
| `spread` | `Distance` | `0px` | Expands (positive) or contracts (negative) the shadow box on all sides before blurring. |
| `color` | `Color` | `#00000000` | Shadow color, typically a semi-transparent black or tinted accent color (e.g., `#0f172a28`). |

The shadow automatically follows its host `\Rect` or `\Image`'s corner radius (adjusted by `spread`) and multiplies its alpha by the host's `opacity`.

Because `\Shadow(...)` is a first-class value, you can bind reusable elevation tokens with `\let` (or place them in a shared theme module) to keep depth consistent across your interface:

```dt
\use std:layout/HStack
\use std:layout/ZStack
\use std:layout/Center

\env font = \Font(family: "Arial", size: 9pt, weight: 600, color: #334155);

\let shadow_sm = \Shadow(offset_y: 1px, blur: 4px,  color: #0f172a24);
\let shadow_md = \Shadow(offset_y: 4px, blur: 12px, color: #0f172a28);
\let shadow_lg = \Shadow(offset_y: 10px, blur: 24px, color: #0f172a30);
\let glow_blue = \Shadow(offset_y: 4px, blur: 14px, spread: 1px, color: #2563eb48);

\HStack(x: 0, y: 0, gap: 20px) {
    \ZStack(width: 72px, height: 52px) {
        \Rect(color: #ffffff, border_color: #e2e8f0, border_width: 1px, radius: 10px, shadow: shadow_sm)
        \Center { \Text { Subtle } }
    }
    \ZStack(width: 72px, height: 52px) {
        \Rect(color: #ffffff, border_color: #e2e8f0, border_width: 1px, radius: 10px, shadow: shadow_md)
        \Center { \Text { Raised } }
    }
    \ZStack(width: 72px, height: 52px) {
        \Rect(color: #ffffff, border_color: #e2e8f0, border_width: 1px, radius: 10px, shadow: shadow_lg)
        \Center { \Text { Floating } }
    }
    \ZStack(width: 72px, height: 52px) {
        \Rect(color: #2563eb, radius: 10px, shadow: glow_blue)
        \Center { \Text(font: \Font(family: "Arial", size: 9pt, weight: 600, color: #ffffff)) { Glow } }
    }
}
```

<img src="images/visual_primitives/example_7.png" alt="Example 7" width="404" height="108">

You can also compute shadow parameters mathematically from an integer elevation level—for example, `components/material/Paper.dt` drives `offset_y` and `blur` directly from its `elevation` parameter.

## `\Clip`, `\Box`, and `ScrollView`

In many UI frameworks, clipping is coupled tightly to DOM nesting—making it hard to pop a badge or tooltip out of a clipped container, or slow to scroll without re-laying out every child.

In DirectedType, **clipping is an explicit GPU layer state passed through the DAG via `env clip`**. It is built from two cooperating primitives—`\Box` and `\Clip`—which `std:layout/ScrollView` wraps into a ready-to-use scrollable container.

### `\Box`: Invisible Spatial Bounds

`\Box` is an invisible geometric container with required `width` and `height` (and optional `x = 0px`, `y = 0px`, `radius = 0px`, `z`, `opacity`, `cursor`, `env clip`, and event handlers). Unlike `\Rect`, `\Box` emits no paint commands; it can hold children, act as a transparent hit-test area, or serve as the bounding geometry handed to `\Clip`.

### `\Clip`: Hardware Clipping Layers

`\Clip` establishes a rectangular or rounded-rectangle GPU clip region and an optional hardware translation `(scroll_x, scroll_y)`:

| Port | Kind | Type | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `box` | **Required Input** | `Node` (e.g. `\Box`) | — | Node whose `x`, `y`, `width`, `height`, and optional `radius` define the clip mask. |
| `up` | Optional Input | `Clip` | `parent.clip` (via `env clip`) | Parent clip layer in the clip hierarchy; nested clips automatically intersect with their ancestors. |
| `scroll_x` | Optional Input | `Distance` | `0px` | Horizontal scroll offset translating clipped content by `-scroll_x` on the GPU. |
| `scroll_y` | Optional Input | `Distance` | `0px` | Vertical scroll offset translating clipped content by `-scroll_y` on the GPU. |
| `x`, `y`, `width`, `height` | Output | `Distance` | `box.x`, `box.y`, `box.width`, `box.height` | Bounding geometry forwarded from `box`. |
| `clip` | Output | `Clip` | Self reference | Reference to this `\Clip` node. |

To clip a component's children, create a `\Clip` referencing a `\Box` and forward it through `\Children(clip: inner_clip, ...)`. Every component automatically propagates its `clip` port down to its subtree via `env clip`, so deeply nested `\Rect`, `\Text`, `\Line`, and `\Image` nodes are clipped automatically.

### Clip Escape Hatches

Because `clip` is just a port, any descendant inside a clipped region can opt out of its container's clip mask:

* **`clip: window.clip`** — bypasses all enclosing clips (ideal for floating badges, tooltips, or popovers that straddle a card's border).
* **`clip: clip.up`** — steps up one level in the clip chain (escaping an inner clip while staying inside an outer viewport).

Here is a rounded clip container whose overflowing stripes and text are trimmed cleanly against its `14px` corners, paired with a floating `"UNCLIPPED"` pill that breaks out across the top-right edge using `clip: window.clip`:

```dt
\env font = \Font(family: "Arial", size: 10pt, color: #e2e8f0);

\Component ClippedPanel(x: Distance, y: Distance, width: Distance, height: Distance, radius: Distance = 14px) {
    // 1. Visual frame (uses outer clip)
    \Rect(x, y, width, height, color: #0f172a, border_color: #38bdf8, border_width: 2px, radius: radius)

    // 2. Hardware rounded clip mask
    \let inner_clip = \Clip(
        up: clip,
        box: \Box(x, y, width, height, radius: radius)
    );

    // 3. Children inherit inner_clip automatically
    \Children(
        clip: inner_clip,
        x: x + 16px,
        y: prev ? prev.bottom + 10px : y + 16px
    )
}

\ClippedPanel(x: 0, y: 12px, width: 260px, height: 112px) {
    \Text(font: \Font(family: "Arial", size: 11pt, weight: 700, color: #38bdf8)) {
        Rounded Hardware Clip
    }

    // Intentionally wider than the 260px panel — clipped at the right edge
    \Rect(width: 320px, height: 30px, radius: 6px, color: #6366f1)

    // Overflows the bottom rounded edge
    \Text(width: 228px) {
        This content extends past the bottom boundary and is masked smoothly against the 14px corner radius.
    }

    // Escapes the panel's clip mask using clip: window.clip
    \Rect(
        clip: window.clip,
        x: parent.right - 88px,
        y: parent.top - 12px,
        width: 80px,
        height: 24px,
        radius: 12px,
        color: #ec4899,
        z: 5
    )
    \Text(
        clip: window.clip,
        x: parent.right - 78px,
        y: parent.top - 5px,
        z: 6,
        font: \Font(family: "Arial", size: 8pt, weight: 700, color: #ffffff)
    ) { UNCLIPPED }
}
```

<img src="images/visual_primitives/example_8.png" alt="Example 8" width="320" height="176">

### GPU Scroll Translation (`scroll_x` & `scroll_y`)

Setting `scroll_x` or `scroll_y` on a `\Clip` shifts everything rendered inside that clip layer by `(-scroll_x, -scroll_y)` directly on the GPU.

Crucially, the children's own `x` and `y` equations do **not** mention `scroll_x` or `scroll_y`. Their layout coordinates remain static while scrolling, so DirectedType reuses the cached Vello sub-scene and simply updates the GPU translation transform—zero re-layout and zero text re-shaping per scroll frame!

Below, two identical clipped viewports contain the same five numbered rows. The left viewport has `scroll_y: 0px`, while the right viewport sets `scroll_y: 46px` on its `\Clip`:

```dt
\use std:layout/HStack
\use std:layout/ZStack
\use std:layout/VCenter

\env font = \Font(family: "Arial", size: 9pt, weight: 600, color: #1e293b);

\Component RowItem(x: Distance, y: Distance, label: String, stripe: Color, env font: Font) {
    \alias width = 148px;
    \alias height = 28px;
    \ZStack(x, y, width, height) {
        \Rect(color: stripe, radius: 5px)
        \VCenter { \Text(x: x + 10px) { \(label) } }
    }
}

\Component ScrollDemoBox(x: Distance, y: Distance, offset_y: Distance, title: String, env font: Font) {
    \alias width = 168px;
    \alias height = 114px;

    \Text(x: x, y: y, font: \Font(family: "Arial", size: 9pt, weight: 700, color: #475569)) { \(title) }

    \let frame_y = y + 18px;
    \let frame_h = 96px;

    \Rect(x: x, y: frame_y, width: width, height: frame_h, color: #f8fafc, border_color: #cbd5e1, border_width: 1px, radius: 8px)

    \let sc = \Clip(
        up: clip,
        box: \Box(x: x, y: frame_y, width: width, height: frame_h, radius: 8px),
        scroll_y: offset_y
    );

    \Children(
        clip: sc,
        x: x + 10px,
        y: prev ? prev.bottom + 6px : frame_y + 10px
    )
}

\HStack(x: 0, y: 0, gap: 20px) {
    \ScrollDemoBox(offset_y: 0px, title: "scroll_y: 0px") {
        \RowItem(label: "1. Overview",   stripe: #e0f2fe)
        \RowItem(label: "2. Geometry",   stripe: #ede9fe)
        \RowItem(label: "3. Typography", stripe: #dcfce7)
        \RowItem(label: "4. Clipping",   stripe: #fef3c7)
        \RowItem(label: "5. Scrolling",  stripe: #fee2e2)
    }

    \ScrollDemoBox(offset_y: 46px, title: "scroll_y: 46px") {
        \RowItem(label: "1. Overview",   stripe: #e0f2fe)
        \RowItem(label: "2. Geometry",   stripe: #ede9fe)
        \RowItem(label: "3. Typography", stripe: #dcfce7)
        \RowItem(label: "4. Clipping",   stripe: #fef3c7)
        \RowItem(label: "5. Scrolling",  stripe: #fee2e2)
    }
}
```

<img src="images/visual_primitives/example_9.png" alt="Example 9" width="392" height="154">

### Interactive Scrolling with `std:layout/ScrollView`

When you want a scrollable region that responds to the mouse wheel, trackpad gestures, and a clickable/draggable scrollbar out of the box, import **`std:layout/ScrollView`**:

| Port | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `x`, `y`, `width`, `height` | `Distance` | *(required)* | Position and fixed viewport dimensions of the scrollable pane. |
| `padding` | `Distance` | `0px` | Inner padding around the scrollable content. |
| `radius` | `Distance` | `0px` | Corner radius applied to both the frame and the hardware `\Clip` mask. |
| `bg` | `Color` | `#00000000` | Background fill color of the viewport frame. |
| `border_color`, `border_width` | `Color`, `Distance` | `#00000000`, `0px` | Optional border around the viewport frame. |
| `scrollbar_color` | `Color` | `#64748b80` | Color of the rounded scrollbar thumb (hidden automatically when content fits). |
| `scrollbar_width` | `Distance` | `6px` | Resting width of the scrollbar thumb (set to `0px` to hide the scrollbar). |

`ScrollView` stacks its children vertically inside its padded viewport and automatically computes its scrollbar thumb size and position whenever the content overflows `height`:

```dt
\use std:layout/ScrollView
\use std:layout/VStackStretch
\use std:layout/ZStack
\use std:layout/Pad

\env font = \Font(family: "Arial", size: 9.5pt, color: #334155);

\Component LogEntry(x: Distance, y: Distance, width: Distance, title: String, detail: String, env font: Font) {
    \alias height = root.height;
    \let root = \ZStack(x, y, width) {
        \Rect(height: parent.height, color: #f8fafc, border_color: #e2e8f0, border_width: 1px, radius: 6px)
        \Pad(padding: 8px) {
            \VStackStretch(gap: 4px) {
                \Text(font: \Font(family: "Arial", size: 9.5pt, weight: 700, color: #0f172a)) { \(title) }
                \Text { \(detail) }
            }
        }
    }
}

\ScrollView(
    x: 0,
    y: 0,
    width: 280px,
    height: 148px,
    padding: 12px,
    radius: 10px,
    bg: #ffffff,
    border_color: #cbd5e1,
    border_width: 1px,
    scrollbar_color: #64748b99
) {
    \VStackStretch(width: 244px, gap: 8px) {
        \LogEntry(title: "01. Parse AST", detail: "Tokenizes .dt files and resolves imports.")
        \LogEntry(title: "02. Expand DOM", detail: "Instantiates components and resolves overloads.")
        \LogEntry(title: "03. Evaluate DAG", detail: "Computes all layout ports in one topological pass.")
        \LogEntry(title: "04. Render Scene", detail: "Paints primitives and translates cached clip layers.")
    }
}
```

<img src="images/visual_primitives/example_10.png" alt="Example 10" width="318" height="186">

Under the hood, `ScrollView` (`components/layout/ScrollView.dt`) is built purely from the primitives in this chapter plus a small Rust companion (`components/layout/ScrollView.rs`):

1. A background `\Rect` draws the frame and captures `on_scroll` wheel/trackpad events.
2. A `\Clip(up: clip, box: \Box(x, y, width, height, radius), scroll_x: scroll_x, scroll_y: clamped_scroll_y)` establishes the hardware clip mask and GPU translation, driven by `\state scroll_y` and `\state scroll_x`.
3. `\Children(clip: inner_clip, ...)` routes all child content into that clip layer with static coordinates.
4. A pair of `\Rect` primitives on the outer `clip` render the dynamic pill-shaped scrollbar thumb (sized proportionally to `height / content_height`) and capture pointer hover/drag events along the track.

In Part II (*Inline Components, Text Flow & Navigation*), we'll also see how `\Link(url: "#section", view: my_scroll_view)` can target a named `ScrollView` directly to jump to anchors inside a pane; and in Part IV, we'll cover how reactive `\state` and Rust/WebAssembly companions work in detail.

---

With `\Window`, painter's order, `\Rect`, `\Line`, `\Image`, `\Shadow`, `\Clip`, `\Box`, and `ScrollView`, Part I's core language and visual layout foundations are complete. In Part II, we turn to DirectedType's typographic engine—starting with `\Font`, `\Text`, optical vertical metrics (`\TextBounds`), and Knuth-Plass paragraph layout.
