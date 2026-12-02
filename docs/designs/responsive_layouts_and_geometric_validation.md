# DirectedType (DTML) Design Document: Responsive Media Modes, Structural `\match`, & Compile-Time Geometric Validation

- **Status:** Proposed Architecture
- **Topic:** Responsive Layouts, Media Types, Structural DOM Substitution, Minimum Window Bounds, & Static `min_width` Verification
- **Target Areas:** Parser (`src/parser/`), AST (`src/ast.rs`), Expansion (`src/compiler/expand/`), Verification (`src/compiler/`), Text Shaping (`src/compiler/text.rs`), Component DOM (`src/dom/`), Viewer (`src/render/viewer.rs`), PDF Backend (`src/pdf/`)
- **Related Docs:** [`overloading.md`](./overloading.md), [`dom.md`](./dom.md), [`state_and_logic.md`](./state_and_logic.md), [`scrolling_gpu.md`](./scrolling_gpu.md)

---

## 1. Executive Summary & Problem Statement

In DirectedType, layout is compiled into a **Directed Acyclic Graph (DAG)** of algebraic equations evaluated in a single topological pass. For fixed-page documents (books, articles, PDFs), pure **top-down `width` + bottom-up `height`** works effortlessly because the page dimensions are known at compile time.

When building **responsive interactive UIs**, however, two distinct problems appear:

1. **Structural Divergence Across Form Factors:** A layout designed for a wide monitor (e.g., side-by-side navigation rail and multi-column grid, or `\HStackStretch`) often needs a fundamentally different DOM structure, overload selection, or DAG flow direction on a narrow phone (e.g., bottom bar and `\VStackStretch`). A single static DAG cannot flip dependency directions between runtime branches without creating false compile-time cycles.
2. **Crushed Text Areas & Word Overflow on Window Resize:** In a pure top-down `width` model, shrinking `window.width` pushes arbitrarily narrow widths into `\Text` components. Two failure modes collide:
   - **Geometric bugs:** Layout formulas accidentally squeeze a text column down to an unreadable or negative width (e.g., `window.width * 0.5 - 64px` shrinking below a readable measure, or below `0px`).
   - **Content overflow:** Even at a healthy column width, dynamic runtime text (e.g., a product description containing a long compound word or URL) can exceed the column width if words cannot break.

### Why Not Adopt a Dual `target_width` / `BoxConstraints` Protocol?

We considered adding Flutter-style constraints (`target_width` ↓, actual `width` ↑) alongside the direct `width` model. Maintaining two coexisting protocols across the component library creates **combinatorial overload explosion**, **chain-rule fragility** (one unadapted middle component breaks propagation), and **"two-colored components"** that hurt readability and hermeticity.

### Proposed Solution: Four Complementary Pillars

Instead of complicating the runtime layout protocol, we keep DirectedType's clean **top-down `width`, bottom-up `height`** model and lean into DirectedType's unique superpower—**an explicit, statically analyzable layout DAG**:

1. **Window Floors & Media Modes (`\Window(min_width, min_height)` + `\Media`):** Declare minimum supported window dimensions (forcing scrolling below the floor) and partition the supported viewport/target space into a finite set of named media modes (e.g., `Compact`, `Medium`, `Expanded`, `Print`).
2. **Structural `\match` (DOM Subtree Substitution):** Allow switching component subtrees, overloads, and DAG directions over finite media (or enum) modes. Each mode pre-compiles to its own independent, cycle-checked `CompiledDocument` with instant $O(1)$ breakpoint switching and keyed `\state` preservation.
3. **Compile-Time Geometric Range Validation (`min_width` on `\Text` + Range-Checked Spatial Invariants):** Propagate viewport ranges (`[W_lo, W_hi] × [H_lo, H_hi]`) through each mode's DAG at compile time to prove that every `\Text` component satisfies `width >= min_width` (and no container reaches negative dimensions) for *all* window sizes in that mode—completely independent of runtime text content.
4. **Runtime Content Resilience (Automatic Hyphenation & Emergency Word-Breaking):** Guarantee that arbitrary runtime strings (product descriptions, URLs, long words) wrap cleanly inside any geometrically valid column without ever causing runtime compilation errors or horizontal overflow.

---

## 2. Media Types & Minimum Window Dimensions

### 2.1 Window Minimum Size & Forced Scrolling

Extend `\Window` in [`components/lang/Window.dt`](../../components/lang/Window.dt) and `WINDOW_SPEC` in [`src/compiler/expand/builtins/window.rs`](../../src/compiler/expand/builtins/window.rs):

```dt
\Window(
    title: "Product Catalog",
    min_width: 320px,
    min_height: 480px,
    vscroll: true,
    hscroll: false,
    dpi: 96.0
)
```

#### Schema Additions (`WINDOW_SPEC`)

| Port | Type | Default | Semantics |
| :--- | :--- | :--- | :--- |
| `min_width` | `Distance` | `0px` | Minimum logical width guaranteed to the layout DAG (`window.width >= min_width`). Must be a compile-time constant `>= 0px`. |
| `min_height` | `Distance` | `0px` | Minimum logical height guaranteed to the layout DAG (`window.height >= min_height`). Must be a compile-time constant `>= 0px`. |

#### Runtime Semantics in `viewer.rs` & `CompiledDocument`

Let `(viewport_w, viewport_h)` be the logical canvas dimensions available to the document (after subtracting the browser nav bar and inspector panel in [`ViewerApp::update_layout_for_size`](../../src/render/viewer.rs#L2038-L2055)):

1. **Clamped Layout Dimensions:**
   ```rust
   let layout_w = viewport_w.max(window_min_width);
   let layout_h = viewport_h.max(window_min_height);
   ```
   `CompiledDocument::resize_window(layout_w, layout_h)` evaluates the DAG with `window.width = layout_w` and `window.height = layout_h`. Thus the compile-time invariant `window.width >= min_width` and `window.height >= min_height` is **sound at runtime**, even if an OS tiling window manager or an open Inspector side-panel shrinks the visible canvas below `min_width`.

2. **Forced Scrolling Below the Floor:**
   Currently, [`src/render/viewer.rs`](../../src/render/viewer.rs#L719-L756) already overrides `hscroll: false` / `vscroll: false` when `self.zoom > 1.001`. Extend the same condition to the floor:
   ```rust
   let force_hscroll = viewport_w < window_min_width || self.zoom > 1.001;
   let force_vscroll = viewport_h < window_min_height || self.zoom > 1.001;
   let effective_hscroll = self.is_hscroll_enabled() || force_hscroll;
   let effective_vscroll = self.is_vscroll_enabled() || force_vscroll;
   ```
   When `viewport_w < min_width`, the content width is at least `min_width > viewport_w`, so the horizontal scrollbar appears automatically and lets the user pan across the clamped layout without crushing any component.

3. **Optional OS Window Minimum Hint:**
   The native viewer may optionally pass `(min_width, min_height)` to `winit::window::Window::set_min_inner_size(...)` when `hscroll == false` (while still keeping the scroll fallback for tiling WMs, inspector panels, and small displays).

---

### 2.2 Defining Media Types & Breakpoint Modes (`\Media`)

Introduce a top-level `\Media` declaration that defines a **finite enum whose variants are bound to statically analyzable viewport/media predicates**:

```dt
\Media Screen {
    Compact  when window.width < 600px,
    Medium   when window.width >= 600px && window.width < 900px,
    Expanded when window.width >= 900px,
}
```

Orientation and print/paged targets fit the same construct cleanly:

```dt
\Media Layout {
    Print          when media.print,
    PhonePortrait  when window.width < 600px && window.height >= window.width,
    PhoneLandscape when window.width < 900px && window.width > window.height,
    Desktop        when _,
}
```

#### Allowed Predicates in `\Media` Clauses

To guarantee that the compiler can extract exact geometric domains `[W_lo, W_hi] × [H_lo, H_hi]` for every variant, `\Media` guards are restricted to a clean, decidable fragment:
- Comparisons of `window.width` or `window.height` against constant `Distance` literals (`<`, `<=`, `>`, `>=`, `==`).
- Orientation comparisons (`window.width >= window.height`, `window.width > window.height`, etc.).
- Built-in target flags: `media.screen`, `media.print` (evaluated to `true`/`false` by `viewer` vs. `dt2pdf`).
- Boolean connectives (`&&`, `||`, `!`) and wildcard fallback (`when _`).

#### Semantics & Static Guarantees

1. **First-Match Priority:** Clauses are evaluated top-to-bottom (matching DirectedType's existing `match` semantics). Each variant's effective domain $D_i$ is its own predicate intersected with the negation of all earlier variants' predicates, intersected with the `\Window` floor $[W_{\min}, \infty) \times [H_{\min}, \infty)$.
2. **Exhaustiveness Check (Compile Error):** The union of all variant domains must cover the entire declared window domain $[W_{\min}, \infty) \times [H_{\min}, \infty)$ for the active target (`screen` / `print`). If a gap exists (e.g., `min_width: 320px` with no clause covering `[320px, 400px)`), compilation fails with a clear diagnostic naming the uncovered region.
3. **Unreachable Mode Warning:** If a variant's effective domain $D_i$ is empty (e.g., `window.width < 300px` when `min_width: 320px`), emit a warning (and skip compiling that dead variant).
4. **First-Class Enum & Ambient `env`:**
   - A `\Media Name { ... }` declaration registers `Name` as an `\Enum` type (`Screen.Compact`, `Screen.Medium`, `Screen.Expanded`), usable in component parameters, `env`, value `match` expressions, and structural `\match` blocks.
   - Its active value can be bound into the environment cleanly (e.g., `\env screen: Screen = Screen;` or directly referenced as `Screen.current` / `media.Screen`—to be finalized during parser design; using an explicit `\env screen = Screen.current;` keeps hermeticity identical to all other `\env` bindings).
5. **Standard Library Preset:** Provide a standard `components/Media.dt` defining a default `WindowClass` (`Compact < 600px`, `Medium < 900px`, `Expanded >= 900px`) and `Orientation` (`Portrait`, `Landscape`) so most apps don't need to reinvent breakpoints.

---

## 3. Structural `\match`: DOM Subtree Substitution

### 3.1 Syntax

DirectedType uses a leading `\` for structural commands and components (`\Component`, `\Children`, `\Enum`, `\let`, `\env`, `\assert`) and bare `match` for value expressions. Structural DOM switching therefore uses **`\match`**:

```dt
\match screen {
    Compact => {
        \VStackStretch(width: window.width, gap: 16px) {
            \MobileTopBar
            \MainContent("main";)
        }
    }
    Medium | Expanded => {
        \HStackStretch(height: window.height, gap: 24px) {
            \DesktopSidebar(width: 240px)
            \MainContent("main"; width: window.width - 264px)
        }
    }
}
```

#### Grammar Rules

- **Valid Positions:**
  1. Top-level document `Item` (`Document.items`).
  2. Inside any component literal block or `\Component` body (`ContentItem`).
  3. On the right-hand side of a component-literal `\let` binding (`\let body = \match screen { ... }`), *provided* every arm evaluates to a single element node and any referenced public ports exist on all arms.
- **Patterns:** Enum variants (`Compact`, `Screen.Compact`), OR-patterns (`Medium | Expanded`), and wildcard (`_`). Must be exhaustive over the scrutinee's enum type.
- **Arm Bodies:** Either a single element (`Compact => \MobileNav`) or a braced block (`Compact => { ... }`) containing zero or more `ContentItem`s (nodes, `\let`, `\env`, `\Children`, `\assert`, nested `\match`). An empty arm (`Compact => {}`) cleanly omits a subtree—replacing CSS `display: none` without paying layout/shaping/hit-test costs!
- **Scrutinee Restriction (Phase 1):** The scrutinee must resolve to a **compile-time finite enum** derived from `\Media` (either directly or passed through component parameters / `env`). Arbitrary continuous expressions (`window.width < 600px`) are disallowed directly in `\match`—authors declare them in `\Media` so the compiler knows the exact mode domains statically.
  *(Phase 2 extension: finite `\state` enums, e.g., switching tabs or modal drawers, can reuse the exact same structural `\match` machinery via lazy or bounded multi-variant expansion.)*

### 3.2 Semantics

1. **Pre-Expansion Specialization (Zero Phantom Cycles):**
   For a given active mode assignment $M$ (e.g., `Screen = Compact`), structural `\match` selects the matching arm **during AST expansion (`compiler::expand`)**, *before* overload resolution, DAG construction, and cycle detection. Inactive arms contribute **zero nodes and zero dependency edges** to that mode's DAG.
   - One arm can use `\VStackStretch` (top-down `width`, bottom-up `height`) while another uses `\HStackStretch` (top-down `height`, bottom-up `width`).
   - One arm can select `\Paper(width)` while another selects `\Paper(width, height)`.
   - One arm can omit an entire sidebar (`{}`) while another renders it.

2. **Interaction with `\Children` inside `\Component` Bodies:**
   A `\Component` definition may place `\Children(...)` inside arms of a structural `\match`:
   ```dt
   \Component ResponsiveShell(env screen: Screen) {
       \match screen {
           Compact => \VStackStretch(width: window.width) { \Children }
           Medium | Expanded => \HStackStretch(height: window.height) { \Children }
       }
   }
   ```
   Because only one arm is active in any compiled mode $M$, the existing "at most one `\Children` per component expansion" invariant is preserved per mode.

3. **Interaction with `\let` and Sibling References (`prev` / `next`):**
   - A `\match` arm that expands to multiple children splices those children flatly into the enclosing container's child list for `prev`/`next` and `children.*` aggregations (and an empty arm `{}` splices zero children, avoiding phantom gaps in `\VStack`/`\HStack`).
   - `\let` bindings declared *inside* an arm are lexically scoped to that arm.

4. **State, Companion, & Focus Preservation Across Breakpoint Transitions:**
   When a window resize crosses a breakpoint (e.g., `Compact` → `Expanded`):
   - Components with an **explicit `ComponentKey`** (e.g., `\MainContent("main";)` or `\ScrollView("feed";)`) retain their `\state` overrides (`Dom::state_overrides`), companion Rust/WASM struct instances, scroll offsets, and keyboard focus across the mode switch.
   - Components without keys (or whose keys do not appear in the target mode) cleanly unmount/mount with their initial state.

### 3.3 Compiler & Runtime Implementation

#### AST (`src/ast.rs`) & DOM (`src/dom/node.rs`)
Add a `StructuralMatch` node:
```rust
pub struct StructuralMatchNode {
    pub scrutinee: Expr,
    pub arms: Vec<StructuralMatchArm>,
    pub span: Span,
}

pub struct StructuralMatchArm {
    pub pattern: MatchPattern, // Variants | Wildcard
    pub body: Vec<ContentItem>,
    pub span: Span,
}
```
Store `StructuralMatch` directly in the **Component DOM** (`DomNode::Match(...)`) so DOM mutations (`append_child`, `set_port`, etc.) operate on the unexpanded authoring tree and preserve all branches.

#### Multi-Variant Compilation (`ResponsiveCompiledDocument`)
1. **Mode Enumeration:** Collect all `\Media` declarations referenced by any structural `\match` in the document (or reachable imported components).
   - If zero `\Media` declarations are used in structural `\match`es (the common case for static docs/books), compile a single `CompiledDocument` with zero overhead.
   - Otherwise, compute the reachable Cartesian product of mode assignments $\mathcal{M} = \{M_1, \dots, M_k\}$ (pruning combinations whose intersected `(width, height)` domain is empty; e.g., `PhonePortrait` and `Desktop` cannot both hold). Enforce a sanity cap (e.g., 32 reachable mode combinations, emitting a clear diagnostic if exceeded).
2. **Per-Mode Expansion & Verification:** For each reachable mode $M_i$ with domain $D_i$:
   - Bind each `\Media` symbol in the expansion context to its concrete variant in $M_i$.
   - Expand, resolve overloads, typecheck, build `VariableGraph`, topologically sort, and run **Geometric Range Verification** over $D_i$ (Section 4).
   - Store `(mode_predicate_i, domain_i, CompiledDocument_i)` in `ResponsiveCompiledDocument`.
3. **Runtime Resize (`resize_window`):**
   - Clamp `(viewport_w, viewport_h)` to `(min_width, min_height)`.
   - Evaluate `\Media` predicates to find the active mode index `idx`.
   - **Fast path (same mode, 99.9% of resize frames):** Call `variants[idx].resize_window(layout_w, layout_h)` — pure DAG incremental re-evaluation, zero re-expansion.
   - **Breakpoint transition (`idx != active_idx`):** Switch `active_idx = idx`, migrate keyed `state_overrides` / companion states / focus by `ComponentKey`, and call `variants[idx].resize_window(layout_w, layout_h)`.

---

## 4. `min_width` on `\Text` & Compile-Time Geometric Range Validation

### 4.1 The `min_width` Port on `\Text` and `\ParagraphStyle`

Add an optional geometric `min_width` port to [`components/lang/Text.dt`](../../components/lang/Text.dt) and [`components/lang/ParagraphStyle.dt`](../../components/lang/ParagraphStyle.dt):

```dt
// In ParagraphStyle.dt
\BuiltIn ParagraphStyle(
    ...
    min_width: Distance = 0px,
    hyphens: Hyphens = Hyphens.Manual,
    overflow_wrap: OverflowWrap = OverflowWrap.BreakWord,
)

// In Text.dt (both y and baseline overloads)
\BuiltIn Text(
    ...
    width: Distance = unset,
    min_width: Distance = unset, // defaults to paragraph_style.min_width (which defaults to 0px)
    ...
)
```

#### Why Default to `0px` (Not a Hardcoded Constant Like `120px`)?
- **Unconstrained `\Text`** (`width == unset`): Single-line labels (`"OK"`, `"1"`, icon badges) measure their intrinsic width bottom-up; `min_width` validation does **not** apply when `width` is unset.
- **Constrained `\Text`** (`width` provided or pushed top-down):
  - Even when `min_width` is omitted (`0px`), the compiler **always** enforces `width >= 0px` (preventing negative widths when padding exceeds container width!).
  - For body copy, cards, and typography styles (e.g., `Body1`, `Paragraph`, or a document-level `\env paragraph_style = \ParagraphStyle(min_width: 12em)`), authors specify a legible floor in `px` or `em`. Because `12em` depends only on `font.size`—never on the string content—it is purely geometric.

#### Generalizing to Spatial `\assert`s
Notice that `Text.width >= Text.min_width` is an instance of a general spatial invariant:
- `\Text` implicitly emits `\assert width >= min_width` whenever `width` is set.
- Any container or user component can also write `\assert width >= 0px` or `\assert inner_width >= 100px as "Card body too narrow"`, and the **exact same verification pass** checks them across the entire viewport range!

---

### 4.2 Static Geometric Range Verification Algorithm

For each compiled mode $M_i$, we know its exact viewport domain:
$$W \in [W_{\text{lo}}, W_{\text{hi}}], \quad H \in [H_{\text{lo}}, H_{\text{hi}}]$$
(plus any orientation half-space like $W \ge H$ or $W < H$).

Our goal: prove that for every constrained `\Text` node (and every spatial `\assert`),
$$\inf_{(W, H) \in D_i} \big(\text{Text.width}(W, H) - \text{Text.min\_width}(W, H)\big) \ge 0$$
and if violated, find a concrete **counterexample witness** $(W^*, H^*) \in D_i$.

#### Abstract Domain: Piecewise-Affine Forms (`GeomRange`)

Naive interval arithmetic suffers from the *dependency problem*: given $W \in [600, 900]$, computing $W - 0.5 W$ as $[600, 900] - [300, 450] = [150, 600]$ over-approximates the true range $[300, 450]$ and causes false errors.

Instead, because DirectedType width formulas are overwhelmingly **piecewise-affine** in $(W, H)$, represent each `Distance` node during the verification pass as a **piecewise-affine form** (or an affine form with bounded remainder):

$$f(W, H) = a_W \cdot W + a_H \cdot H + c + [r_{\text{lo}}, r_{\text{hi}}]$$

where:
- Constants (e.g., `32px`, `12em` resolved at document DPI & font size) have $a_W = 0, a_H = 0, r = [0, 0]$.
- `window.width` is $1 \cdot W + 0 + [0, 0]$; `window.height` is $1 \cdot H + 0 + [0, 0]$.
- **Linear operations (`+`, `-`, `* const`, `/ const`) are 100% exact:**
  - `window.width - 0.5 * window.width` simplifies cleanly to $0.5 \cdot W + 0 + [0, 0]$ (zero dependency loss!).
  - `PadIn(padding_x: 32px)` on `Paper(width: window.width * 0.5)` produces $0.5 \cdot W - 64 + [0, 0]$.
- **`min(f, g)` and `max(f, g)` (for 1D functions of $W$):**
  - Compute the exact crossing point $W_{\text{cross}}$ where $f(W) = g(W)$ (a single linear equation!).
  - Split $[W_{\text{lo}}, W_{\text{hi}}]$ at $W_{\text{cross}}$ if $W_{\text{cross}} \in (W_{\text{lo}}, W_{\text{hi}})$, maintaining a small list of exact piecewise-linear segments!
- **Branching (`cond ? a : b` and `match` on `window.width`):**
  - Split the domain at threshold constants in `cond` (e.g., `window.width < 800px` splits `[600, ∞)` into `[600, 800)` and `[800, ∞)`), keeping exact formulas on each segment!
- **Nonlinear / opaque terms** (e.g., `Text.height`, `\state` variables, `floor(...)`, variable multiplication):
  - Fold into the conservative interval remainder $[r_{\text{lo}}, r_{\text{hi}}]$ (or mark the node as `Dynamic` if it depends on mutable `\state` without bounds).

#### Evaluating the Invariant & Finding a Witness

On each convex polygon / interval segment $S \subseteq D_i$:
- An affine function $a_W W + a_H H + c$ attains its minimum at a **vertex** (endpoint) of $S$!
- For an unbounded segment $[W_{\text{lo}}, \infty)$:
  - If $a_W < 0$, the expression decreases without bound as $W \to \infty$ (immediately flagged with a large witness like `window.width = 10000px` and a note: *"width decreases as window grows"*!).
  - If $a_W \ge 0$, the exact minimum is attained at $W^* = W_{\text{lo}}$!
- **Fast Verification Confirmation:** Once a candidate witness $(W^*, H^*)$ is found where the affine bound drops below `min_width`, optionally run the real DAG evaluator at $(W^*, H^*)$ to confirm the exact concrete pixel values for the error trace (eliminating any false positives from conservative remainder terms!).

#### Phased Implementation Path
- **Phase 1 (Immediate, high-value v1):** Run exact piecewise-affine propagation in 1D over `window.width` (handling `window.width`, `+`, `-`, `* const`, `/ const`, `min`, `max`, `clamp`, and threshold ternaries) + evaluate concrete DAG at all mode boundary points $(W_{\text{lo}}, H_{\text{lo}})$.
- **Phase 2:** Extend to full 2D `(W, H)` convex polygons (for orientation constraints like `window.height >= window.width` and expressions mixing `window.width` and `window.height`).

---

### 4.3 Error Diagnostics & Severity Policy

#### Compile-Time Diagnostic Format

Errors should tell the author **which mode failed**, **at what exact window size**, **which component violated `min_width`**, and **the formula chain that caused it**:

```text
Error[E0412]: Text width violates min_width in media mode 'Compact' (window.width in [320px, 600px))
  --> examples/dag_flow.dt:19:17
   |
19 |                 \Text(min_width: 180px) {
   |                 ^^^^^^^^^^^^^^^^^^^^^^^ computed width = 96px < min_width = 180px (at window.width = 320px)
   |
   = trace at window.width = 320px:
       window.width            = 320px
       Paper.width             = 160px   (window.width * 0.5)   [dag_flow.dt:13:12]
       VCenter.width           = 160px   (from Paper)
       PadIn.width             = 160px   (from VCenter)
       PadOut.width            = 96px    (width - 2 * 32px)     [PadIn.dt:54:16]
       Text.width              = 96px    (from PadOut)
   = help: In mode 'Compact', increase the card width (e.g. `window.width - 32px`),
           raise `\Window(min_width: 488px)`, or lower `Text.min_width`.
```

#### Distinct Error / Warning Variants (`CompileError`)

| Diagnostic | Kind | Trigger |
| :--- | :--- | :--- |
| `TextMinWidthViolated` | Error (compile) / Warning (runtime DOM) | `Text.width < Text.min_width` at witness `(W*, H*)` in mode `M`. |
| `NegativeDimensionViolated` | Error (compile) / Warning (runtime DOM) | Any spatial `width < 0px` or `height < 0px` at witness `(W*, H*)` in mode `M` (e.g., padding exceeds container size). |
| `MediaIncompleteCoverage` | Compile Error | `\Media` clauses do not cover `[Window.min_width, ∞) × [Window.min_height, ∞)`. |
| `MediaUnreachableVariant` | Compile Warning | A `\Media` variant's domain is empty given `\Window(min_width, min_height)` and earlier clauses. |
| `NonExhaustiveStructuralMatch` | Compile Error | Structural `\match` omits one or more variants of its `\Media` / `\Enum` scrutinee. |
| `UnverifiableStateBound` | Info / Optional Lint | A `\Text`'s `width` depends on an unbounded mutable `\state` variable and cannot be statically proven across the range. |

#### Compile-Time vs. Runtime DOM Mutation Policy

This directly addresses dynamically generated UIs:

1. **Authoring / Static Build (`cargo dt2pdf`, `docgen`, initial load & hot-reload in `viewer`):**
   Geometric violations (`TextMinWidthViolated`, `NegativeDimensionViolated`) are **compile errors** (with a CLI/document flag to downgrade to warnings if needed during prototyping).
2. **Runtime DOM Mutation (WASM companion calling `dom.append_child(...)` / `dom.set_port(...)`):**
   A live interactive app must **never crash or blank the screen** because a dynamic list added an extra horizontal sibling or an unexpected runtime mutation narrowed a column:
   - Structural errors (actual DAG cycles, type errors) still reject the DOM transaction as today.
   - Geometric `min_width` / negative-dimension violations triggered by a runtime DOM mutation are emitted as **non-fatal diagnostics** to the Dev Console / Inspector overlay, while runtime clamping (`width.max(0.0)`) and word-breaking keep the UI rendering cleanly.
3. **Why Most Dynamic DOMs Still Stay Verified:**
   - Vertical lists (`VStackStretch`, `List`, `ScrollView`) push the *same* `width` formula regardless of child count `N`, so compile-time verification holds for all $N \ge 0$.
   - Responsive multi-column grids compute `cols = max(1, floor(width / min_col_width))`, algebraically guaranteeing every cell has `width >= min_col_width` for any runtime item count.

---

## 5. Complementary Pieces ("What Else We Need")

To make the entire design airtight end-to-end, five supporting pieces should be specified alongside the three core features above:

### 5.1 Automatic Hyphenation & Emergency Word-Breaking (The Runtime Content Safety Net)

Currently, [`src/compiler/text.rs`](../../src/compiler/text.rs) supports **manual** soft hyphens (`\-` / `U+00AD`) and Knuth–Plass line breaking, but does *not* automatically hyphenate arbitrary runtime words or break unbreakable tokens (like long URLs) that exceed `Text.width`.

Without this, runtime-substituted text (like a product description) can still visually overflow a geometrically valid `180px` column!

Add two orthogonal controls to [`components/lang/ParagraphStyle.dt`](../../components/lang/ParagraphStyle.dt):
- `hyphens: Hyphens = Hyphens.Manual` (`None | Manual | Auto`), plus `lang: String = "en-US"` (using Liang/Knuth hyphenation patterns—e.g., the Rust `hyphenation` crate—to inject discretionary break points before Knuth–Plass / Parley line breaking).
- `overflow_wrap: OverflowWrap = OverflowWrap.BreakWord` (`Normal | BreakWord`): if a single unbreakable token (after hyphenation, e.g., a URL or hash) still exceeds `Text.width`, break it at grapheme cluster boundaries so it never bleeds outside its container.

### 5.2 Optional Static Content-Width Lint (for Books & Fixed Copy)

For static documents where text is known at compile time (books, marketing pages), offer an optional `--check-text-overflow` lint (analogous to TeX's overfull `\hbox` warning): compute Parley's `layout.calculate_content_widths().min` (widest unbreakable word) and warn if `widest_word > Text.width.lo` when `hyphens == Manual` and `overflow_wrap == Normal`.

### 5.3 Font `em` Units, DPI, & Viewer Zoom

- If `Text.min_width` uses `em` (e.g., `12em`), resolve it using the `\Text` node's resolved `font.size` and the document's `window.dpi` during geometric verification.
- Viewer zoom (`self.zoom` in `viewer.rs`) scales the rendered pixels rather than shrinking `window.width` below `min_width`, preserving all compile-time geometric guarantees while enabling pan/scroll at high zoom levels.

### 5.4 Print / PDF Media Integration (`dt2pdf`)

`dt2pdf` evaluates `\Media` with `media.print = true` and `window.width = page_width`, `window.height = page_height` (a degenerate point domain `[page_w, page_w] × [page_h, page_h]`). This unifies interactive screen apps and paginated print books under one `.dt` source and one `\Media` system.

### 5.5 Inspector & DevTools Support

- Display the active `\Media` mode (e.g., `Screen.Expanded`) and clamped `window.width` / `min_width` in the Inspector header.
- Allow manually scrubbing viewport width or toggling media modes in the Inspector to preview breakpoints without resizing the OS window.
- Surface runtime DOM geometric warnings (`TextMinWidthViolated` during WASM mutations) in the Dev Console viewport.

---

## 6. Phased Implementation Roadmap

1. **Phase 1 — Window Floors & Forced Scrolling (`Window.dt`, `window.rs`, `viewer.rs`):**
   - Add constant `min_width` / `min_height` ports to `\Window`.
   - Clamp `resize_window` dimensions and trigger forced scrollbars when `viewport < min`.
2. **Phase 2 — `Text.min_width` & Automatic Hyphenation / `OverflowWrap` (`Text.dt`, `ParagraphStyle.dt`, `text.rs`):**
   - Add `min_width`, `hyphens`, `lang`, and `overflow_wrap` ports.
   - Implement emergency grapheme-cluster word breaking (`OverflowWrap.BreakWord`) and dictionary hyphenation (`Hyphens.Auto`).
3. **Phase 3 — `\Media` Declarations & Structural `\match` (`ast.rs`, `parser/`, `expand/`, `dom/`, `compiled.rs`):**
   - Parse `\Media` declarations with domain extraction and exhaustiveness checking.
   - Parse and expand structural `\match` into `ResponsiveCompiledDocument` (one verified `CompiledDocument` per reachable mode).
   - Implement $O(1)$ breakpoint switching in `viewer.rs` with `ComponentKey`-based `\state` and companion preservation.
4. **Phase 4 — Static Geometric Range Verification Pass (`src/compiler/verify.rs`):**
   - Implement 1D piecewise-affine range propagation over `window.width` (then 2D `(W, H)` polygons) for every mode's domain.
   - Check `Text.width >= Text.min_width`, `width >= 0px` / `height >= 0px`, and user spatial `\assert`s; emit rich trace diagnostics with concrete counterexample witnesses.
   - Wire non-fatal runtime DOM diagnostic reporting into the Dev Console / Inspector.
