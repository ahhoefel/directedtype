# DirectedType Tutorial

DirectedType is a declarative markup language for building documents and interactive applications. Instead of cascading stylesheets and imperative layout passes, DirectedType models every document as a **DOM tree** whose properties are wired into a single **directed acyclic graph (DAG)**—evaluated in one deterministic pass from layout equations straight to GPU pixels or vector PDFs.

This tutorial walks through the entire language and toolchain, progressing from the core DAG mental model and standard layout library through typography, expressive abstractions, interactive Rust/WebAssembly companions, multi-page print pagination, and CLI workflows.

## Chapters

1. **[Introduction](intro.html)** — The DOM tree + property DAG mental model, components, property kinds (`\let`, `\alias`, `\env`, `\state`), DOM navigation (`parent`, `children`, `prev`, `next`), and width-down / height-up layout flow.
2. **[Values, Types, Expressions & Scoping](values_and_expressions.html)** — Static primitive types, physical & font-relative units (`px`, `pt`, `in`, `cm`, `mm`, `em`), dimensional analysis, operators, `\Enum`, value `match`, built-in functions, scoping, and compile-time `\assert`.
3. **[Modules, Components & Composition Patterns](modules_and_components.html)** — Packages (`dt.toml`), `\use` imports, visibility (`\export`, `\private`), component overloading, style & theme bundles, and a full tour of `std:layout`.
4. **[Visual Primitives, Clipping & Scrolling](visual_primitives.html)** — `\Window` and ambient `window`, painter's order (`z`), `\Rect`, `\Line`, `std:graphics/Arrow`, `\Image` (PNG/JPEG/SVG), `\Shadow`, hardware `\Clip` / `\Box`, and `std:layout/ScrollView`.
5. **[Text, Fonts & Paragraph Layout](text_fonts_and_paragraphs.html)** — First-class `\Font` nodes and live OpenType metrics, `\Text` baseline alignment and paragraph coalescing, optical vertical trimming (`\TextBounds`), and `\ParagraphStyle` (Knuth–Plass optimal line breaking and hyphenation).
6. **[Inline Components, Text Flow & Navigation](inline_components.html)** — Comparing `\Component`, `\Span`, and `\InlineBox`, post-shaping span geometry, standard text components (`std:text/*`), and navigation with `\Anchor`, `\AnchorScope`, `\Link`, and `\LinkStyle`.
7. **[Expressions as Properties (`\Expr`)](expressions_as_properties.html)** — Zero-parameter and parameterized `\Expr`, passing and exporting expressions, creation-site `outer.` vs. evaluation-site capture, and combining `\Expr` with `match`.
8. **[Structural Switches & Responsive Layouts (`\match`)](structural_match.html)** — Swapping DOM subtrees declaratively with structural `\match`, responsive breakpoints (`std:Media`), SCC-localized cycle analysis across branches, and common pitfalls.
9. **[Timers, Transitions & Animation](timers_and_transitions.html)** — Exact `Duration` arithmetic, declarative `\Transition` curves (`std:Easing`, `InterruptMode`) and velocity-preserving springs (`bounce`), plus explicit `\Timer` and `\IndefiniteTimer` clocks.
10. **[Reactive State, Events & Companion Components](reactive_state_and_companions.html)** — The one-way event pipeline, `\state` and component `key;` identity, event handler ports, writing sandboxed Rust/WebAssembly companions (`directedtype-guest`), and the `material:` UI widget gallery.
11. **[DOM Transforms & Prepare Hooks (`on_prepare`)](dom_transforms.html)** — Transactional pre-expansion DOM rewriting with `PrepareContext`, illustrated through `TableOfContents` and `Bibliography`.
12. **[Page Layout & Multi-Page Pagination](pagination.html)** — `\PagedFlow`, `\FlowBody`, `\PageBreak`, composable cross-page buckets (`\PageValue`, `\PageList`, `\Deposit`, `\Collect`), running headers, transactional footnotes, margin sidenotes, `\Bookmark`, and `Book` / `Article`.
13. **[CLI Tools & Developer Workflow](cli_tools.html)** — Interactive viewing and the built-in DOM/DAG Inspector (`cargo viewer`), vector PDF export (`cargo dt2pdf`), component reference generation (`cargo dtdoc`), and live-verified docs (`cargo docgen`).

## Reference

* **[Component Reference (PDF)](../components.pdf)** — Auto-generated reference of standard-library components, overloads, parameters, aliases, and enums.
