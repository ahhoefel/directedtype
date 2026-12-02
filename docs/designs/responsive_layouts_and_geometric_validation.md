# DirectedType (DTML) Design Document: Responsive Layouts, Structural `\match`, & Compile-Time Layout Assertions

- **Status:** Phase 1 Implemented; Phases 2–4 Proposed Architecture
- **Topic:** Window Minimum Floors, Responsive Layouts via `\Enum` + `match`, Structural `\match` DOM Substitution, & Cone-Scoped Universal Layout `\assert`s
- **Target Areas:** Parser (`src/parser/`), AST (`src/ast.rs`), Expansion (`src/compiler/expand/`), Verification (`src/compiler/`), Text Shaping (`src/compiler/text.rs`), Component DOM (`src/dom/`), Viewer (`src/render/viewer.rs`), PDF Backend (`src/pdf/`)
- **Related Docs:** [`overloading.md`](./overloading.md), [`dom.md`](./dom.md), [`state_and_logic.md`](./state_and_logic.md), [`scrolling_gpu.md`](./scrolling_gpu.md)

---

## 1. Executive Summary & Problem Statement

In DirectedType, layout is compiled into a **Directed Acyclic Graph (DAG)** of algebraic equations evaluated in a single topological pass. For fixed-page documents (books, articles, PDFs), pure **top-down `width` + bottom-up `height`** works effortlessly because page dimensions are known at compile time.

When building **responsive interactive UIs**, however, two distinct problems appear:

1. **Structural Divergence Across Form Factors:** A layout designed for a wide monitor (e.g., side-by-side navigation rail and multi-column grid, or `\HStackStretch`) often needs a fundamentally different DOM structure, overload selection, or DAG flow direction on a narrow phone (e.g., bottom bar and `\VStackStretch`). A single static DAG cannot flip dependency directions between runtime branches without creating false compile-time cycles.
2. **Crushed Text Areas & Word Overflow on Window Resize:** In a pure top-down `width` model, shrinking `window.width` pushes arbitrarily narrow widths into `\Text` components. Two failure modes collide:
   - **Geometric bugs:** Layout formulas accidentally squeeze a text column down to an unreadable or negative width (e.g., `window.width * 0.5 - 64px` shrinking below a readable measure, or below `0px`).
   - **Content overflow:** Even at a healthy column width, dynamic runtime text (e.g., a product description containing a long compound word or URL) can exceed the column width if words cannot break.

### Why Not Adopt a Dual `target_width` / `BoxConstraints` Protocol?

We considered adding Flutter-style constraints (`target_width` ↓, actual `width` ↑) alongside the direct `width` model. Maintaining two coexisting protocols across the component library creates **combinatorial overload explosion**, **chain-rule fragility** (one unadapted middle component breaks propagation), and **"two-colored components"** that hurt readability and hermeticity.

### Proposed Solution: Minimal, Unified Primitives

Following DirectedType's philosophy of **having one right way of doing things**, we avoid introducing parallel layout protocols or redundant enum-like keywords (such as a separate `\Media` keyword). Instead, we keep DirectedType's clean **top-down `width`, bottom-up `height`** model and build on four orthogonal primitives:

1. **Window Floors (`\Window(min_width, min_height)` — *Implemented*):** Declare minimum supported window dimensions (clamping `window.width`/`window.height` in the DAG, forcing scrollbars below the floor, and hinting OS minimum window size when scrolling is disabled).
2. **Responsive Breakpoints Using Standard `\Enum` + `\env` + `match`:** Express viewport/media modes with DirectedType's existing `\Enum`, `\env`, and guard-style `match { ... }`—no new type declaration syntax, preserving strict type-vs-value separation.
3. **Structural `\match` (DOM Subtree Substitution):** Allow switching component subtrees, overloads, and DAG directions over any finite-branch scrutinee (`\Enum`, `Boolean`, or guard `\match`). Each reachable branch pre-compiles to its own independent, cycle-checked `CompiledDocument` with instant $O(1)$ breakpoint switching and keyed `\state` preservation.
4. **Universal Layout `\assert`s + Runtime Content Resilience:** Generalize `\assert` from expansion-time checks (`children.len == 1`) to **compile-time geometric assertions** verified over the active viewport domain and all finite (`\Enum`/`Boolean`) `\state` variables in each assertion's upstream DAG cone. `ParagraphStyle.min_width` becomes a standard layout `\assert width >= min_width` on constrained `\Text`, backed at runtime by automatic hyphenation (`hypher`) and emergency word-breaking so arbitrary dynamic strings never overflow or crash.

---

## 2. Window Minimum Floors & Responsive Breakpoints

### 2.1 Window Minimum Size, Forced Scrolling, & OS Hinting *(Implemented)*

`\Window` in [`components/lang/Window.dt`](../../components/lang/Window.dt) and `WINDOW_SPEC` in [`src/compiler/expand/builtins/window.rs`](../../src/compiler/expand/builtins/window.rs) supports:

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

| Port | Type | Default | Semantics |
| :--- | :--- | :--- | :--- |
| `min_width` | `Distance` | `0px` | Minimum logical width guaranteed to the layout DAG (`window.width >= min_width`). Must evaluate to `>= 0px`. |
| `min_height` | `Distance` | `0px` | Minimum logical height guaranteed to the layout DAG (`window.height >= min_height`). Must evaluate to `>= 0px`. |

#### Implemented Semantics
1. **DAG-Level Clamping ([`src/compiler/graph.rs`](../../src/compiler/graph.rs), [`src/compiler/compiled.rs`](../../src/compiler/compiled.rs)):**
   When `min_width` / `min_height` is declared on `\Window`, `window.width` evaluates `max(viewport_width, window.min_width)` (and `window.right = window.width`; symmetrically for `height`/`bottom`). Physical units (e.g., `4in` with `dpi`) work naturally, negative values are rejected in [`src/compiler/eval.rs`](../../src/compiler/eval.rs), and self-referential definitions like `min_width: window.width` fail with `CyclicDependency`.
2. **Forced Scrolling Below the Floor ([`src/render/viewer.rs`](../../src/render/viewer.rs)):**
   `ViewerApp::is_hscroll_active()` and `is_vscroll_active()` activate scrolling and scrollbars whenever `viewport_w < min_width` or `viewport_h < min_height` (just like zoom `> 1.001`), even if `hscroll: false` or `vscroll: false`.
3. **Optional OS Window Minimum Size Hint ([`src/render/viewer.rs`](../../src/render/viewer.rs)):**
   `ViewerApp::os_min_inner_size()` passes `LogicalSize::new(min_w, min_h)` to `winit` (`with_min_inner_size` / `set_min_inner_size`) on any axis where scrolling is disabled (`!hscroll` / `!vscroll`), while preserving forced scrolling as a fallback if a tiling WM or the Inspector side-panel narrows the canvas below the floor.

---

### 2.2 Expressing Breakpoints & Media Modes with Standard `\Enum` + `match`

Rather than adding a separate `\Media` declaration keyword (which would blur types and singleton values, conflicting with `BareEnumUse` in [`tests/enum_tests.rs`](../../tests/enum_tests.rs#L79)), responsive modes are expressed using DirectedType's existing **`\Enum`**, **`\env`**, and **guard-style `match { ... }`**:

```dt
\Window(min_width: 320px, min_height: 480px)

\Enum Screen {
    Compact,
    Medium,
    Expanded,
}

\env screen: Screen = match {
    window.width < 600px => Screen.Compact,
    window.width < 900px => Screen.Medium,
    _ => Screen.Expanded,
};
```

Print / paged media uses the exact same pattern via an ambient read-only flag on `window` (e.g., `window.is_print: Boolean`, `false` in `viewer` and `true` in `dt2pdf`):

```dt
\Enum Target {
    Print,
    PhonePortrait,
    PhoneLandscape,
    Desktop,
}

\env target: Target = match {
    window.is_print => Target.Print,
    window.width < 600px && window.height >= window.width => Target.PhonePortrait,
    window.width < 900px && window.width > window.height => Target.PhoneLandscape,
    _ => Target.Desktop,
};
```

#### Why No Special Tag Is Needed on `\env screen`
In DirectedType's DAG, `screen` is simply a **derived node**, not an independent input:
- The only independent (root) varying inputs of a document are `window.width ∈ [min_width, ∞)`, `window.height ∈ [min_height, ∞)`, and mutable `\state` roots.
- When `screen` appears in a structural `\match` (Section 3) or in the upstream cone of a layout `\assert` (Section 4), the compiler automatically traces `screen` back to its defining `match { ... }` expression and extracts each variant's exact viewport domain $D_i \subseteq [W_{\min}, \infty) \times [H_{\min}, \infty)$.
- **Type-vs-value separation stays clean:** `Screen` is an ordinary `\Enum` type. Components accept `env screen: Screen` or `screen: Screen`, and unit tests or preview panes can pass `Screen.Compact` directly with zero magic.
- **Standard Library Preset:** Provide `components/Media.dt` exporting standard `WindowClass` (`Compact`, `Medium`, `Expanded`) and `Orientation` (`Portrait`, `Landscape`) enums plus helper expressions so apps don't repeat boilerplate.

#### Statically Analyzable Guard Fragment
To extract exact geometric domains $D_i$ from a `match { ... }` defining a mode enum (or from a direct guard `\match`):
- Guards may compare `window.width` / `window.height` against constant `Distance` expressions (`<`, `<=`, `>`, `>=`, `==`), compare `window.width` against `window.height` (orientation), read `window.is_print`, and combine via `&&`, `||`, `!`, and `_`.
- **First-match priority:** Each arm's effective domain $D_i$ is its own guard intersected with the negation of all earlier arms' guards and intersected with the `\Window` floor $[W_{\min}, \infty) \times [H_{\min}, \infty)$.
- **Unreachable branch warning:** If an arm's effective domain $D_i$ is empty given `\Window(min_width, min_height)` and earlier guards (e.g., `window.width < 300px` when `min_width: 320px`), emit a warning and skip compiling that dead branch.

---

## 3. Structural `\match`: DOM Subtree Substitution

### 3.1 Syntax

DirectedType uses a leading `\` for structural directives and components (`\Component`, `\Children`, `\Enum`, `\let`, `\env`, `\assert`) and bare `match` for value expressions. Structural DOM switching therefore uses **`\match`**:

#### Form A: Matching on a Finite `\Enum` or `Boolean` Scrutinee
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

#### Form B: Direct Guard `\match` (No Named Enum Needed for One-Off Breakpoints)
```dt
\match {
    window.width < 600px => \VStackStretch(width: window.width) { \Children }
    _ => \HStackStretch(height: window.height) { \Children }
}
```

#### Grammar Rules
- **Valid Positions:**
  1. Top-level document `Item` (`Document.items`).
  2. Inside any component literal block or `\Component` body (`ContentItem`).
  3. On the right-hand side of a component-literal `\let` binding (`\let body = \match screen { ... }`), *provided* every arm evaluates to a single element node and any referenced public ports exist on all arms.
- **Patterns:** Enum variants (`Compact`, `Screen.Compact`), `Boolean` literals (`true`, `false`), OR-patterns (`Medium | Expanded`), guard conditions (in scrutinee-less `\match { ... }`), and wildcard (`_`). Must be exhaustive.
- **Arm Bodies:** Either a single element (`Compact => \MobileNav`) or a braced block (`Compact => { ... }`) containing zero or more `ContentItem`s (nodes, `\let`, `\env`, `\Children`, `\assert`, nested `\match`). An empty arm (`Compact => {}`) cleanly omits a subtree—replacing CSS `display: none` without paying layout/shaping/hit-test costs.
- **Why Finite Branches Are Required Here:** Structural `\match` alters the expanded DOM tree and DAG topology itself (different components, different overloads, flipped dependency directions). Because the compiler must expand and cycle-check each topology statically, a structural `\match` must have a **finite** number of branches—either a finite `\Enum`/`Boolean` scrutinee (derived from viewport guards or, in Phase 2, a finite `\state` enum/boolean) or a finite list of guard arms over viewport predicates.

### 3.2 Semantics

1. **Pre-Expansion Specialization (Zero Phantom Cycles):**
   For each active branch combination $M$, structural `\match` selects the matching arm **during AST expansion (`compiler::expand`)**, *before* overload resolution, DAG construction, and cycle detection. Inactive arms contribute **zero nodes and zero dependency edges** to that mode's DAG.
   - One arm can use `\VStackStretch` (top-down `width`, bottom-up `height`) while another uses `\HStackStretch` (top-down `height`, bottom-up `width`).
   - One arm can select `\Paper(width)` while another selects `\Paper(width, height)`.
   - One arm can omit an entire sidebar (`{}`) while another renders it.

2. **Interaction with `\Children` inside `\Component` Bodies:**
   A `\Component` definition may place `\Children(...)` inside arms of a structural `\match`. Because only one arm is active in any compiled branch $M$, the existing "at most one `\Children` per component expansion" invariant holds per branch.

3. **Interaction with `\let` and Sibling References (`prev` / `next`):**
   - An arm expanding to multiple children splices those children flatly into the enclosing container's child list for `prev`/`next` and `children.*` aggregations (and an empty arm `{}` splices zero children, avoiding phantom gaps in `\VStack`/`\HStack`).
   - `\let` bindings declared *inside* an arm are lexically scoped to that arm.

4. **State, Companion, & Focus Preservation Across Mode Transitions:**
   When a resize crosses a breakpoint (e.g., `Compact` → `Expanded`):
   - Components with an **explicit `ComponentKey`** (e.g., `\MainContent("main";)` or `\ScrollView("feed";)`) retain their `\state` overrides (`Dom::state_overrides`), companion Rust/WASM struct instances, scroll offsets, and keyboard focus across the transition.
   - Components without keys (or whose keys do not appear in the target mode) cleanly unmount/mount with their initial state.

### 3.3 Compiler & Runtime Implementation

#### AST (`src/ast.rs`) & DOM (`src/dom/node.rs`)
Add a `StructuralMatchNode` variant to `Item`, `ContentItem`, and `DomNode`:
```rust
pub struct StructuralMatchNode {
    pub scrutinee: Option<Expr>, // Some(expr) for `\match x { ... }`, None for guard `\match { ... }`
    pub arms: Vec<StructuralMatchArm>,
    pub span: Span,
}

pub struct StructuralMatchArm {
    pub pattern: MatchPattern, // Variants | Condition(Expr) | Wildcard
    pub body: Vec<ContentItem>,
    pub span: Span,
}
```
Storing `StructuralMatchNode` in the **Component DOM** ensures imperative DOM mutations operate on the unexpanded authoring tree and preserve all arms.

#### Multi-Variant Compilation (`ResponsiveCompiledDocument`)
1. **Branch Discovery & Pruning:** Collect all structural `\match` decision points in the document. Compute the reachable combinations $\mathcal{M} = \{M_1, \dots, M_k\}$, pruning combinations whose intersected viewport domain $D_i \subseteq [W_{\min}, \infty) \times [H_{\min}, \infty)$ is empty. Enforce a sanity cap (e.g., 32 reachable structural variants, emitting a clear diagnostic if exceeded). If a document contains no structural `\match`es, compile a single `CompiledDocument` with zero overhead.
2. **Per-Variant Expansion & Verification:** For each reachable variant $M_i$ with viewport domain $D_i$:
   - Expand with $M_i$'s chosen arms, resolve overloads, typecheck, build `VariableGraph`, topologically sort, and run **Universal Layout `\assert` Verification** over $D_i$ (Section 4).
   - Store `(predicate_i, domain_i, CompiledDocument_i)` in `ResponsiveCompiledDocument`.
3. **Runtime Resize (`resize_window`):**
   - Evaluate branch predicates on the clamped `(layout_w, layout_h)` to find the active variant index `idx`.
   - **Same variant (fast path):** Call `variants[idx].resize_window(layout_w, layout_h)` — pure incremental DAG re-evaluation, zero re-expansion.
   - **Breakpoint crossing (`idx != active_idx`):** Switch `active_idx = idx`, migrate keyed `state_overrides`, companion instances, and focus by `ComponentKey`, and call `variants[idx].resize_window(layout_w, layout_h)`.

---

## 4. Universal Layout `\assert`s & `ParagraphStyle.min_width`

### 4.1 Unifying `ParagraphStyle.min_width` into General Layout `\assert`

Currently, `\assert` in DirectedType is evaluated strictly at expansion time for constant structural invariants (such as `\assert children.len == 1 as "Should have only one child."`).

We extend the **same `\assert <condition> as "<message>"` syntax** to support **DAG layout expressions** referencing spatial ports (`width`, `height`, `x`, `y`, `left`, `right`, `top`, `bottom`, `min_width`, `window.*`, `\state`, etc.):

```dt
// In PadIn.dt:
\assert width >= 2 * padding as "PadIn padding exceeds available width";

// In any user component:
\assert sidebar.right <= main.left as "Sidebar overlaps main content";
\assert submit_btn.width >= 44px as "Button narrower than minimum tap target";
```

#### `min_width` on `\ParagraphStyle`
Add geometric `min_width`, `hyphens`, and `overflow_wrap` ports to [`components/lang/ParagraphStyle.dt`](../../components/lang/ParagraphStyle.dt), and `env lang` to [`components/lang/Text.dt`](../../components/lang/Text.dt):

```dt
// In ParagraphStyle.dt
\Enum Hyphens {
    None,
    Manual,
    Auto,
}

\Enum OverflowWrap {
    AllowOverflow,
    BreakWord,
}

\BuiltIn ParagraphStyle(
    ...
    min_width: Distance = 0px,
    hyphens: Hyphens = Hyphens.Auto,
    overflow_wrap: OverflowWrap = OverflowWrap.BreakWord,
)

// In Text.dt (both y and baseline overloads)
\BuiltIn Text(
    ...
    width: Distance = unset,
    env paragraph_style: ParagraphStyle,
    env lang: String = "en-US",
    ...
)
```

Instead of inventing a special-case verification rule for `\Text` (or duplicating `ParagraphStyle` fields onto `\Text`), a width-constrained `\Text` node simply emits a standard layout assertion using `paragraph_style.min_width`:
```dt
\assert width >= min_width as "Text width is below min_width";
```
- **Unconstrained `\Text`** (`width == unset`): computes intrinsic single-line width bottom-up; the assertion is not emitted.
- **Constrained `\Text`** (`width` passed or pushed top-down):
  - Even when `min_width` is omitted (`0px`), `width >= 0px` is always verified (catching negative widths when padding exceeds container width).
  - Body typography components (e.g., `Body1`, `Paragraph`) or document-level `\env paragraph_style = \ParagraphStyle(min_width: 12em)` declare a purely geometric floor (in `px` or `em`)—completely independent of runtime string content.
- **Universal non-negativity:** Spatial primitives (`\Rect`, `\Image`, `\Box`, `\Text`) similarly enforce `width >= 0px` and `height >= 0px` via the same assertion verifier.

---

### 4.2 Cone-Scoped Verification Algorithm

A layout `\assert cond` must hold **universally** over every valid combination of independent inputs that can affect `cond`:
1. **Continuous viewport inputs:** all $(W, H) \in D_i$ (the active mode's viewport domain, bounded below by `\Window(min_width, min_height)`).
2. **Discrete finite `\state` inputs:** all possible values of every `Boolean` or `\Enum` `\state` variable in `cond`'s **upstream DAG cone**.

#### Symmetric & Correlated Cone Analysis
Cone discovery is completely **symmetric** across every sub-expression of an assertion. For `\assert lhs >= rhs` (or `==`, `>`, `&&`, etc.), the verifier walks upstream edges from **both** `lhs` and `rhs` and evaluates the **correlated difference** `diff = lhs - rhs >= 0` in one symbolic expression rather than comparing independent `[lo, hi]` ranges.
- In `\assert width >= min_width`, `min_width` is traced back just as deeply as `width`—whether it is a constant (`180px`), an `\env` binding, a `match` on `screen`, or a formula referencing `window.width`.
- Correlated terms cancel exactly: if `lhs = window.width * 0.5` and `rhs = window.width * 0.25`, `diff = 0.25 * window.width` proves `>= 80px` at `W >= 320px` (which independent interval arithmetic would fail to prove).

#### Why Cone-of-Influence Pruning Solves State Explosion
A real UI may have dozens of independent `\state` variables (e.g., 30 buttons each with `\state hovered: Boolean` and `\state pressed: Boolean`, representing $2^{60}$ global states).

Because DirectedType compiles to an explicit `VariableGraph`:
- For each layout `\assert cond`, walk upstream edges in `VariableGraph` to compute `upstream_cone(cond)`.
- Only finite `\state` roots (`Boolean` / `\Enum`) *inside* `upstream_cone(cond)` are enumerated for that assertion!
- For example, if `Text.width` depends only on `window.width` and `\state sidebar_open: Boolean`, the verifier ignores all 30 buttons and checks just **2 cases** (`sidebar_open = false`, `sidebar_open = true`) over `window.width ∈ [W_lo, W_hi]`.
- Per-assertion cap: if a single assertion's upstream cone has a state product exceeding a threshold (e.g., 256 combinations), emit an `UnverifiableStateBound` diagnostic rather than hanging compilation.

#### Continuous Range Solver: Piecewise-Affine Forms (`GeomRange`)

Within each discrete `\state` assignment, check `cond` over $(W, H) \in D_i$ using **piecewise-affine propagation**. This pass operates **purely on algebraic DAG nodes** (zero extra text shaping), making it $O(|\text{cone}|)$ and fast enough for interactive development:

Represent each `Distance` variable in topological order as:
$$f(W, H) = a_W \cdot W + a_H \cdot H + c + [r_{\text{lo}}, r_{\text{hi}}]$$

- **Constants** (`32px`, `12em` resolved at font size & DPI): $a_W = 0, a_H = 0, r = [0, 0]$.
- **Viewport roots:** `window.width` $\mapsto 1 \cdot W$, `window.height` $\mapsto 1 \cdot H$.
- **Affine operations (`+`, `-`, `* const`, `/ const`):** Exact—correlated terms cancel cleanly (`W - 0.5*W = 0.5*W`).
- **`min(f, g)` / `max(f, g)` (1D in $W$):** Solve the linear crossing point $f(W) = g(W)$ and split the domain segment there if it lies inside $(W_{\text{lo}}, W_{\text{hi}})$, maintaining exact piecewise-linear segments.
- **Conditional branches (`cond ? a : b` and value `match` on `window.width`):** Split the domain at threshold constants in `cond` (e.g., `window.width < 800px` splits `[600, ∞)` into `[600, 800)` and `[800, ∞)`).
- **Clamped numeric `\state`:** A numeric `\state` passed through `clamp(s, lo, hi)` folds cleanly into the bounded interval remainder $[lo, hi]$.
- **Non-geometric / shaping-dependent cones (e.g., `\assert Text.width > Text.height`):**
  Unlike container arithmetic, `Text.height` (and any bottom-up height derived from it, such as a `VStack`'s height) crosses a **HarfBuzz / Knuth–Plass text-shaping boundary**: it is nonlinear, step-wise in line count, and depends on text content. Similarly, cones containing nonlinear math or unbounded runtime `\state` (e.g., `String` text or unclamped `Distance`) cannot be reduced to a closed-form affine expression. How these are handled is controlled by the **Verification Hierarchy** in Section 4.3.

#### Finding Concrete Counterexamples
For an inequality `lhs >= rhs` (i.e., `diff = lhs - rhs >= 0`) on each convex segment $S \subseteq D_i$:
- An affine function attains its minimum at a **vertex / endpoint** of $S$.
- On an unbounded segment $[W_{\text{lo}}, \infty)$: if $a_W < 0$, the margin shrinks without bound as $W \to \infty$ (flagged immediately); if $a_W \ge 0$, the exact minimum is at $W^* = W_{\text{lo}}$.
- Whenever the lower bound drops below `0`, run the concrete DAG evaluator at the candidate witness `(W*, H*, state_assignment)` to confirm the violation and collect exact pixel values for the diagnostic trace (preventing false positives from conservative remainders).

---

### 4.3 Assertion Verification Hierarchy, Performance, & Optionality

Assertion verification must stay **fast** during iterative development and **optional** for both development builds and dynamic UIs with live DOM mutations. Rather than inventing multiple assertion keywords, a single `\assert` primitive is governed by an explicit **tiered verification hierarchy** (`--assert-level=<tier>`, plus a runtime setting for dynamic DOM mutations):

| Level | Name | What Runs | Performance Profile | Default Scope |
| :--- | :--- | :--- | :--- | :--- |
| **0** | `off` | Expansion-time structural `\assert`s only (`children.len == 1`). No DAG layout verification. | **Zero overhead** | Release runtime DOM mutations; opt-in fast mode in dev (`--assert-level=off`) |
| **1** | `geometric` | **Purely geometric cones only:** cone-scoped piecewise-affine proofs across $D_i$ × finite `\state` combos (exact, zero extra text shaping). Non-geometric cones (e.g., `\assert Text.width > Text.height`, nonlinear math, or unbounded `\state`) are **not** experimentally sampled; they emit a compile-time warning/note (`UnverifiableNonGeometricAssert`) and, when already shaped at the active frame, can be checked cheaply once. | **Fast** ($O(|\text{cone}|)$ algebraic arithmetic; no extra HarfBuzz shaping passes) | **Default** for static builds (`dt2pdf`, `docgen`, `viewer` load/hot-reload); optional (non-fatal) for dev-mode dynamic DOM mutations |
| **2** | `critical` | Everything in Level 1 **plus** concrete DAG evaluation (including text shaping) for static non-geometric assertions at the **geometric critical points** extracted from the assertion's upstream cone: domain min/max vertices (e.g., `600px` and `900px - ε` for `Medium`; floor + representative wide width for unbounded domains) and `min`/`max`/`clamp`/`match` kinks (e.g., `672px` for `min(W - 32px, 640px)`), crossed with finite `\state` combos in the cone. | **Slower / Opt-in** (invokes text shaping at each critical point; remains opt-in unless incremental shaping cache makes it fast enough to promote) | Opt-in (`--assert-level=critical`, CI checks) |
| **3** | `sample` | Everything in Level 2 **plus** extra intermediate sweep points (`--assert-samples=N`) or explicit viewport test matrices (`--assert-viewports=320x480,768x1024,1440x900`) for complex non-monotonic shaping relationships (e.g., multi-column reflows or aspect-ratio invariants). | **Thorough / Slowest** | Opt-in CI / pre-release layout audit |

#### Why Critical-Point Evaluation (Level 2) Works Without Fixed Media Enums
Consider `\assert Text.width > Text.height` on static text inside a responsive layout:
- Even though `Text.height` is non-geometric, every input *into* `Text` (`Text.width`, padding, breakpoints) is geometric, so Level 1's domain/kink extraction already knows every extreme value `Text.width` can reach.
- Because wrapped `Text.height` is monotonically non-increasing as `Text.width` grows, `Text.width - Text.height` attains its worst case at the **minimum `Text.width`**, which is guaranteed to be one of the extracted critical points.
- If any critical point violates the assertion, Level 2 emits a **compile error** with the exact `(W, H, state)` witness; if all critical points pass, it reports *"Verified at N critical points; not universally provable due to `Text.height`"* (optionally upgradable to an error via `--strict-asserts`).

---

### 4.4 Diagnostics & Compile-Time vs. Runtime Policy

#### Diagnostic Format
```text
Error[E0412]: Layout assertion failed: "Text width is below min_width"
  --> examples/dag_flow.dt:19:17
   |
19 |                 \Text {
   |                 ^^^^^ width (96px) >= min_width (180px) violated
   |
   = counterexample:
       screen         = Screen.Compact  (window.width in [320px, 600px))
       sidebar_open   = true
       window.width   = 320px
   = trace at counterexample:
       window.width   = 320px
       Paper.width    = 160px   (window.width * 0.5)   [dag_flow.dt:13:12]
       PadIn.width    = 160px   (from VCenter)
       Text.width     = 96px    (width - 2 * 32px)     [PadIn.dt:54:16]
   = help: Increase the column width in Screen.Compact, disallow sidebar_open in Compact,
           raise `\Window(min_width: 488px)`, or lower `min_width`.
```

#### Diagnostic Variants (`CompileError`)

| Diagnostic | Kind | Trigger |
| :--- | :--- | :--- |
| `LayoutAssertionViolated` | Compile Error / Runtime DOM Warning | A layout `\assert` (including `Text.width >= min_width` and `width >= 0px`) fails at witness `(W*, H*, state*)` (either proven algebraically at Level 1 or caught at a critical/sample point at Level 2–3). |
| `NonExhaustiveStructuralMatch` | Compile Error | Structural `\match` omits one or more variants or lacks `_`. |
| `UnreachableStructuralMatchArm` | Compile Warning | A structural `\match` arm's effective viewport domain is empty given `\Window(min_width, min_height)` and earlier guards. |
| `UnverifiableNonGeometricAssert` | Warning / Info (Error with `--strict-asserts`) | A layout `\assert`'s upstream cone crosses a non-geometric node (e.g., shaped `Text.height` or nonlinear math) that cannot be algebraically proved at Level 1 (or only empirically checked at Level 2–3). |
| `UnverifiableStateBound` | Warning / Info (Error with `--strict-asserts`) | A layout `\assert`'s upstream cone depends on an unbounded numeric/`String` `\state` or exceeds the per-assertion finite-state cap. |

#### Compile-Time vs. Runtime DOM Mutation Policy
1. **Static Build (`dt2pdf`, `docgen`, initial load & hot-reload in `viewer`):** Defaults to **Level 1 (`geometric`)** — fast algebraic proofs with layout `\assert` failures as **compile errors**. Authors can pass `--assert-level=off` for zero-cost prototyping, `--assert-level=critical` / `sample` for thorough shaping checks, or a non-strict flag to downgrade failures to warnings.
2. **Runtime DOM Mutation (WASM companion mutating `Dom`):**
   - Structural errors (DAG cycles, type errors, `children.len` structural asserts) continue to reject the DOM transaction as today.
   - Layout `\assert` checking is **explicitly optional** on live DOM edits: `off` by default in release builds, and optionally `geometric` (Level 1 only, never multi-point shaping) in dev builds, logging violations as **non-fatal warnings** in the Dev Console / Inspector—never crashing or stalling a running UI—while runtime clamping (`width.max(0.0)`) and word-breaking keep rendering clean.
3. **Why Dynamic Lists & Grids Stay Verified:**
   - Vertical lists (`VStackStretch`, `List`, `ScrollView`) push the same `width` formula regardless of child count $N$, so static proofs hold for all $N \ge 0$.
   - Multi-column grids computing `cols = max(1, floor(width / min_col_width))` guarantee `cell.width >= min_col_width` algebraically for any runtime item count.

---

## 5. Complementary Pieces

### 5.1 Automatic Hyphenation & Emergency Word-Breaking (Runtime Content Safety Net)
[`src/compiler/text.rs`](../../src/compiler/text.rs) supports **manual** discretionary soft hyphens (`\-` / `U+00AD`), **automatic** Liang/Knuth hyphenation via the `hypher` crate, and last-resort grapheme-cluster breaking across both `LineBreak.Greedy` and `LineBreak.Optimal` (Knuth–Plass):

- In [`components/lang/ParagraphStyle.dt`](../../components/lang/ParagraphStyle.dt):
  - `hyphens: Hyphens = Hyphens.Auto` (`None | Manual | Auto`): `None` suppresses manual soft hyphens too; `Manual` uses only explicit `\-`; `Auto` (default) injects `hypher` syllable break points for every alphabetic word that does not contain a manual `\-` (manual `\-` overrides and removes all auto-hyphenation candidates for that word, giving designers full per-word control).
  - `overflow_wrap: OverflowWrap = OverflowWrap.BreakWord` (`AllowOverflow | BreakWord`): if a single token (like a URL or hash) still exceeds `Text.width` after hyphenation, `BreakWord` splits at grapheme-cluster boundaries so dynamic content never bleeds outside a geometrically valid column. Under `LineBreak.Greedy`, Parley pushes the overlong token to a fresh line before splitting; under `LineBreak.Optimal`, Knuth–Plass weighs emergency cluster breaks against line badness and can start an unavoidably multi-line token on the current line when that avoids an extra split or stub line.
- In [`components/lang/Text.dt`](../../components/lang/Text.dt):
  - `env lang: String = "en-US"`: document/subtree locale inherited through `\env lang` (never queried from OS/browser context).

### 5.2 Optional Static Content-Width Lint (for Books & Fixed Copy — *Deferred*)
For static documents where text is known at compile time, offer an optional `--check-text-overflow` lint (analogous to TeX's overfull `\hbox` warning): compute Parley's `layout.calculate_content_widths().min` (widest unbreakable word) and warn if `widest_word > Text.width.lo` when `hyphens == Manual` and `overflow_wrap == AllowOverflow`.

### 5.3 Font `em` Units, DPI, & Viewer Zoom
- `em`-based `min_width` (e.g., `12em`) resolves lexically against the `\env font` in scope at the `\ParagraphStyle` declaration site (`12.0 * font.size`) and `window.dpi` during verification.
- Viewer zoom (`self.zoom`) scales rendered pixels rather than shrinking `window.width` below `min_width`, preserving all compile-time geometric guarantees while enabling panning/scrolling.

### 5.4 Print / PDF Integration (`dt2pdf`)
`dt2pdf` evaluates `window.is_print = true` with a point domain `[page_w, page_w] × [page_h, page_h]`, unifying screen UIs and paginated books under the same `\Enum` + `match` + `\match` + `\assert` model.

### 5.5 Inspector & DevTools Integration
- Display active structural `\match` branches and clamped `window.width` / `min_width` in the Inspector header.
- Allow scrubbing viewport width or toggling finite `\state` enums in the Inspector to preview modes without resizing the OS window.
- Surface non-fatal runtime DOM layout `\assert` warnings in the Dev Console viewport.

---

## 6. Phased Implementation Roadmap

1. **Phase 1 — Window Floors, Forced Scrolling, & OS Min-Size Hinting *(Completed)*:**
   - Added `min_width` / `min_height` to [`Window.dt`](../../components/lang/Window.dt), [`WINDOW_SPEC`](../../src/compiler/expand/builtins/window.rs), [`graph.rs`](../../src/compiler/graph.rs), [`eval.rs`](../../src/compiler/eval.rs), [`compiled.rs`](../../src/compiler/compiled.rs), and [`viewer.rs`](../../src/render/viewer.rs) with full unit tests in [`tests/window_tests.rs`](../../tests/window_tests.rs).
2. **Phase 2 — Automatic Hyphenation (`hypher`), `env lang`, & `OverflowWrap` *(Completed)* (`Text.dt`, `ParagraphStyle.dt`, `knuth_plass.rs`, `text.rs`):**
   - Added `Hyphens` (`None | Manual | Auto`) and `OverflowWrap` (`AllowOverflow | BreakWord`) on `ParagraphStyle`, plus `env lang: String = "en-US"` on `Text` (with `min_width` living solely on `ParagraphStyle`).
   - Implemented `hypher`-backed dictionary hyphenation (`Hyphens.Auto`, with per-word manual `\-` override) and emergency grapheme-cluster breaking (`OverflowWrap.BreakWord`) across both `LineBreak.Greedy` and `LineBreak.Optimal` (Knuth–Plass).
3. **Phase 3 — Structural `\match` & Multi-Variant Compilation (`ast.rs`, `parser/`, `expand/`, `dom/`, `compiled.rs`, `viewer.rs`):**
   - Add `window.is_print: Boolean` to `WINDOW_SPEC` and `components/Media.dt` preset enums.
   - Parse and expand structural `\match` (both `\Enum`/`Boolean` scrutinee and guard `\match { ... }`) with automatic domain extraction from defining `match { ... }` expressions.
   - Compile into `ResponsiveCompiledDocument` with $O(1)$ breakpoint switching and `ComponentKey`-based `\state`/companion/focus preservation.
4. **Phase 4 — Cone-Scoped Universal Layout `\assert` Verification *(Completed)* (`src/compiler/verify.rs`):**
   - Distinguish expansion-time structural `\assert`s from DAG layout `\assert`s (including `\Text`'s `width >= min_width` and universal `width >= 0px` / `height >= 0px`).
   - Implement `--assert-level` (`off`, default fast `geometric`, opt-in `critical`, opt-in `sample`): upstream symmetric DAG cone discovery, finite `Boolean`/`\Enum` `\state` enumeration, and 1D piecewise-affine range propagation over `window.width` (then 2D `(W, H)` polygons) with zero extra text shaping in Level 1 (`geometric`).
   - Add opt-in Level 2 (`critical`) and Level 3 (`sample`) concrete DAG evaluation at extracted critical points / viewports for non-geometric assertions like `Text.width > Text.height`.
   - Emit rich counterexample diagnostics with concrete witness traces, and wire optional non-fatal runtime DOM warnings into the Dev Console / Inspector.
