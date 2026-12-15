# DirectedType Documentation Outline

A proposed structure for the full DirectedType documentation suite—progressing from the core mental model (`intro.dt.md`) through visual/typographic building blocks, standalone specialty deep dives, interactive applications, paged publishing, and CLI tooling.

Each chapter can be authored as a `.dt.md` file compiled with `docgen` so every code snippet is live-verified (`compiles` / `compile-error`) or live-rendered (`render`).

---

## Part I: Core Language & Layout Foundations

### 1. Introduction (`docs/tutorial/intro.dt.md`) — *Nearly Complete*
- Mental model: DOM tree + property DAG, single-pass evaluation
- Components, parameters, blocks, and component literals
- Property kinds: public parameters, private (`\let`), aliases (`\alias`) + overloading, environmental (`\env`), and state (`\state`)
- Navigating the DOM: `parent`, `children` aggregations (`only`, `min`, `max`, `sum`), sibling recurrence (`prev`, `next`)
- Thinking in DAGs: self-reference, cycles, and width-down / height-up flow (`\PadIn`, `\PadOut`, `\Pad`)

### 2. Values, Types, Expressions & Scoping
- **Primitive Types & Literals:** `Distance`, `Area`, `Float`, `Integer`, `String`, `Boolean`, `Color`, `Duration`, `Angle`
- **Units & Dimensional Analysis:** `px`, `pt`, `in`, `cm`, `mm`, `em` (and `window.dpi` / ambient `font`), why `Distance * Distance -> Area` and `Distance / Distance -> Float` prevent unit bugs
- **Strict Typing & Syntax:** `:` (port binding) vs `=` (declaration/default), optional type annotations
- **Operators & Value Expressions:** arithmetic, comparisons, boolean logic, ternary `? :`, operator precedence
- **Value `match` Expressions:** matching `\Enum` variants, `|` OR-patterns, boolean guard `match { ... }`, `_` wildcard
- **Built-in Functions:** scalar math (`min`, `max`, `clamp`, `abs`, `sin`, `cos`, `floor`, `ceil`, `round`), string/number formatting (`to_fixed`), color constructors (`rgb`, `rgba`, `hsl`), font metric queries
- **Enumerations (`\Enum`):** defining and referencing typed variants (e.g., `Align`, `LineCap`)
- **Scoping & Implicit Names:** `self`, `parent`, `children`, `prev`, `next`, `window`, automatic spatial aliases (`left`, `right`, `top`, `bottom`), and identifier resolution order
- **Compile-Time Assertions (`\assert`):** validating invariants (child counts, non-negative sizes, layout constraints) with custom messages

### 3. Modules, Components & Composition Patterns
- **Packages, Modules & Imports (`\use`):** `dt.toml` package roots, `/path` and `pkg:path` resolution, `\export` and `\private` visibility
- **Component Overloading:** defining multiple overloads by distinct required parameter sets (e.g., `PadIn` 1D vs 2D, `AreaBox` by width vs height)
- **Style & Theme Components:** passing grouped configuration via value components (`\NoteStyle`, `\CardStyle`) and shared theme files (`/theme/default`)
- **Standard Layout Library Tour (`std:layout`):**
  - Stacks: `VStack`, `HStack`, `VStackStretch`, `HStackStretch`
  - Spreading Space: `HSpread`, `VSpread`, `HSpreadStretch`, `VSpreadStretch`, `Spread` (`Between`, `Evenly`, `Around`)
  - Three-Slot Bars: `HThreeSlots`, `VThreeSlots`
  - Equal Splits: `HSplit`, `VSplit`, `HSplitStretch`, `VSplitStretch`
  - Padding: `Pad`, `PadIn`, `PadOut` (uniform, per-axis, and per-side padding)
  - Layering: `ZStack`
  - Alignment & Centering: `Center`, `HCenter`, `VCenter`, `Align`
  - Responsive Bounds: `MaxWidth`, `MaxHeight`
  - Spacing & Dividers: `Spacer`, `HDivider`, `VDivider`
  - Choosing the right component for your desired DAG direction (reference table of width/height flow per library component)

### 4. Visual Primitives, Clipping & Scrolling
- **`\Window` & `window`:** configuring viewport defaults (`title`, `vscroll`, `hscroll`, `dpi`, `min_width`, `min_height`) and reading `window.width`, `window.height`, `window.scroll_x`, `window.scroll_y`, `window.is_print`
- **Painter's Order & `z`-index:** default tree-order painting vs explicit `z` layering
- **`\Rect`:** fills, borders (`border_width`, `border_color`), uniform and per-corner `radius_*`, `opacity`, `cursor`
- **`\Line` & Graphics:** endpoints (`x1`/`y1`/`x2`/`y2`), `thickness`, `LineCap`, vector arrows (`components/graphics/Arrow.dt`)
- **`\Image`:** raster (PNG/JPEG) and vector (SVG) assets, intrinsic dimensions, aspect-ratio sizing
- **`\Shadow`:** drop shadows and elevation
- **`\Clip`, `\Box`, and `ScrollView`:** hardware-accelerated clip layers, `scroll_x`/`scroll_y` translation, building scrollable regions

---

## Part II: Typography & Rich Text

### 5. Text, Fonts & Paragraph Layout
- **`\Font` as a First-Class Node:** family, size, weight, italic, small caps, color; deriving modified fonts from `env font`
- **`\Text` Fundamentals:** content blocks vs `text:` expression port, unconstrained vs width-constrained wrapping, whitespace & paragraph coalescing rules
- **Optical Vertical Metrics (`\TextBounds`):** `TextStart` (`Capital`, `Ascender`, `EmTop`, `LineHeight`) and `TextEnd` (`Baseline`, `Descender`, `GapBottom`, `LineHeight`) for precise typographic alignment
- **`\ParagraphStyle` & Line Breaking:** alignment, full justification, Knuth-Plass optimal line breaking, hyphenation, first-line indent, line height, and letter spacing

### 6. Inline Components, Text Flow & Navigation
- **The Three Component Kinds:** comparing `\Component` (2D layout block), `\Span` (wrappable inline range), and `\InlineBox` (atomic 2D component embedded inside text)
- **Authoring `\Span` Components:** font forwarding, nested span flattening, post-shaping output ports
- **Authoring `\InlineBox` Components:** two-way DAG contract with the text shaper (width/height flowing into line layout, positioned `x`/`y` flowing back out)
- **Standard Text Components (`components/text/`):** `\Bold`, `\Italic`, `\Code`, `\SmallCaps`, `\Sup`, `\InlineImage`, `\List`
- **Anchors & Hyperlinks:** `\Anchor`, `\AnchorScope`, `\Link`, `\LinkStyle`, internal section navigation vs external URLs

---

## Part III: Specialty Language Deep Dives

### 7. Expressions as Properties (`\Expr`)
- **Zero-Parameter & Parameterized `\Expr`:** syntax (`\Expr { ... }`, `\Expr(p: Type = default) { ... }`), calling via `expr(...)`
- **Passing & Exporting Expressions:** `Expr` as component parameters (e.g., custom sizing callbacks or easing curves) and `\alias` ports
- **Dual-Scope Capture (`outer.` vs Evaluation Site):** capturing creation-site bindings via `outer.<prop>` while binding `parent.`, `prev`, etc. dynamically at the evaluation site
- **Combining `\Expr` with `match`:** reusable conditional formulas and lookup helpers

### 8. Structural Switches & Responsive Layouts (`\match`)
- **Structural `\match` vs Value `match`:** swapping entire DOM subtrees declaratively based on viewport size, media mode, or reactive state
- **Responsive Breakpoints (`components/Media.dt`):** `WindowClass` (`Compact`, `Medium`, `Expanded`), `Orientation` (`Portrait`, `Landscape`), and `window.is_print`
- **How Cycle Analysis Works Across Branches:** why DirectedType verifies cycle-freedom statically for all reachable branch combinations (SCC localization, slot proxies, active-arm gating) without exponential blowup
- **Common Pitfalls:** mismatched exported ports across arms, cross-branch dependencies, and reading compiler diagnostics

### 9. Timers, Transitions & Animation
- **The `Duration` Type:** `s` and `ms` literals, arithmetic, and conversions
- **Declarative Transitions (`\Transition`):**
  - Animating `Distance`, `Float`, and `Color` target expressions
  - Timing curves from `components/Easing.dt` and custom `\Expr(t: Float)` easing functions
  - Mid-flight interruption behavior: `InterruptMode.Proportional` vs `InterruptMode.Fixed`
  - Velocity-preserving damped springs (`duration` + `bounce` in `(-1.0, 1.0)`)
- **Explicit Timers (`\Timer` & `\IndefiniteTimer`):**
  - Fixed-duration `\Timer` (`progress`, auto-unset on completion, existence-checking with `? :`)
  - Continuous `\IndefiniteTimer` (`elapsed`, `dt`, `frames`—e.g., live FPS readouts or continuous motion)
  - Driving animations from `\state` vs `\let` timers

---

## Part IV: Interactive Applications & Companion Logic

### 10. Reactive State, Events & Companion Components
- **The One-Way Pipeline:** Input Events -> Companion Logic -> `\state` mutations -> Incremental DAG re-evaluation -> Pixels
- **Reactive State & Identity:** `\state` declarations, `key;` for stable component identity across DOM updates
- **Event Handler Ports:** wiring `on_click`, hover, press, focus, drag, and keyboard events from `.dt` to companion methods
- **Writing Rust / WebAssembly Companions:**
  - `#[component]` macro, `on_mount`, handler signatures, `Context` API (`get_port_*`, `set_state`, timer control)
  - `export_component!` and `directedtype-guest`
  - Building and auto-discovering `.wasm` companions (`cargo build-wasm`)
- **UI Component Gallery (`components/material/`):** overview of interactive widgets (`Button`, `Checkbox`, `Radio`, `Switch`, `Slider`, `Tabs`, `Card`, `AppBar`, `Chip`, `List`, `Palette`, `Typography`)

### 11. DOM Transforms & Prepare Hooks (`on_prepare`)
- **Static DOM Rewriting Before Expansion:** when to mutate the DOM tree vs using `\state`
- **The `PrepareContext` & `Transaction` API:** querying nodes (`query_by_tag`, `ancestors`), reading literal ports, wrapping and inserting generated components
- **Case Studies from the Standard Library:**
  - Auto-generated `TableOfContents` (`components/document/TableOfContents.rs`)
  - `Bibliography` and citation resolution (`components/document/Bibliography.rs`)

---

## Part V: Paged Documents, Books & Print Publishing

### 12. Page Layout & Multi-Page Pagination
- **Pagination Primitives:** `\PagedFlow`, `\Page`, `\FlowBody`, `\PageBreak`, `\Pagination` (`breakable`, orphan/widow limits)
- **Composable Cross-Page Buckets:**
  - `\PageValue` & `\PageList` (per-page state and collected items)
  - `\Deposit` & `\Collect` (depositing metadata, footnotes, and sidenotes from flowing prose and collecting them on the page where they land)
- **Running Headers, Footers & Two-Sided Spreads:** rolling chapter titles forward via `page.prev` without cycles, recto/verso mirrored margins, opener-page header suppression, and total page counts
- **Footnotes & Sidenotes:** transactional footnote packing (line rollback when a footnote pushes its callout to the next page) and baseline-aligned non-overlapping margin sidenotes
- **PDF Outlines & Navigation:** `\Bookmark` and internal cross-page links
- **Authoring with `Book.dt` & `Article.dt`:** building complete publications (walkthrough referencing `examples/book_demo.dt` and `examples/alice/`)
- **Single-Source Screen + Print:** adapting a document cleanly with `window.is_print`

---

## Part VI: Tooling, Debugging & Reference

### 13. CLI Tools & Developer Workflow
- **Interactive Viewer (`cargo viewer`):** live hot-reload, window sizing flags, and using the built-in **DOM / DAG Inspector** to debug properties and dependency chains
- **PDF Compiler (`cargo dt2pdf`):** rendering vector PDFs with embedded fonts, images, links, and outlines
- **Component Doc Generator (`cargo dtdoc`):** generating component reference PDFs
- **Tutorial & Doc Compiler (`cargo docgen`):** `.dt.md` code fence directives (`render`, `compiles`, `compile-error`, `hide-code`, `side-by-side`, `no-crop-marks`, `padding`), hidden `# ` preamble lines, `<!-- toc -->`, HTML/Markdown output, and `--watch` mode

### Appendices / Reference
- **Language Reference (`docs/language.md`):** concise grammar, types, operators, and built-in primitive port tables *(note: update to include newer features like `\Expr`, structural `\match`, `\Transition`/`\Timer`, `\Span`/`\InlineBox`, and Pagination primitives)*
- **Standard Library Quick Reference:** index of `components/lang`, `layout`, `text`, `document`, `material`, and `graphics`
- **Diagnostics & Troubleshooting Guide:** reading DAG cycle traces, missing required/env port errors, overload ambiguity, and `\assert` failures
