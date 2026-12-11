# DirectedType (DTML) Design Document: Overload-Intersection Static Type Checking & Explicit Overload Visibility

- **Status:** Proposed
- **Topic:** Definition-Time Port Type Checking on Component Overload Intersections, Concrete Constructor Overload Visibility, & Programmable-UI Port Contracts
- **Target Areas:** Type Checking (`src/compiler/expand/typecheck.rs`), Component Schema (`src/compiler/expand/schema.rs`), Expansion (`src/compiler/expand/`), Companion Macros / Guest API (`directedtype-macros/`, `directedtype-guest/`)
- **Related Docs:** [`overloading.md`](./overloading.md), [`lexical-scoping.md`](./lexical-scoping.md), [`ports.md`](./ports.md), [`state_and_logic.md`](./state_and_logic.md), [`structural_match_scc_cycle_analysis.md`](./structural_match_scc_cycle_analysis.md)

---

## 1. Executive Summary & Problem Statement

DirectedType supports **component constructor overloading** ([`overloading.md`](./overloading.md)): multiple `\Component` definitions may share the same name as long as their parameter sets satisfy the definition-time disjointness rule (`src/compiler/module.rs`), ensuring no call site can match more than one overload.

Because DirectedType compiles whole documents via monomorphizing expansion, component member accesses are currently only verified fully when a concrete component instance is wired into the DAG. Consider a style bundle with two overloads:

```dt
// Overload 1: uniform padding (forgets to alias `padding_x` / `padding_y`)
\Component NoteStyle(bg: Color, padding: Distance = 12px) {}

// Overload 2: asymmetric padding
\Component NoteStyle(bg: Color, padding_x: Distance, padding_y: Distance) {}

\Component NoteCard(width: Distance, env note_style: NoteStyle) {
    \let inner_w = width - 2 * note_style.padding_x;
    ...
}
```

### What Happens Today
1. **No definition-time error in `NoteCard`:** `infer_member_access_type` (`src/compiler/expand/typecheck.rs`) checks `StaticType::Node("NoteStyle")` by searching whether **any** overload of `NoteStyle` declares `padding_x` (a **union** check). Because Overload 2 declares `padding_x`, `NoteCard` passes typechecking.
2. **Late failure only on the broken combination:** If a document only instantiates Overload 2, it compiles cleanly. The error only surfaces during DOM/DAG expansion when someone happens to wire Overload 1 into `NoteCard`.

### Why This Matters
* **Reusable libraries:** Authoring `NoteStyle` and `NoteCard` in a library module without exercising every overload combination lets missing aliases ship silently until a downstream caller hits the broken overload.
* **Branching values & structural `\match`:** Expressions such as `compact ? \NoteStyle(padding: 8px) : \NoteStyle(padding_x: 16px, padding_y: 10px)` or structural `\match` arms returning different overloads require a single static port contract for the resulting `NoteStyle` value.
* **Programmable UI & Companions:** A single Rust/WASM companion (e.g., `Button.rs`, `Link.rs`) attaches to *all* overloads of a component, and dynamic DOM mutations or future generated Rust bindings need a sound, static set of ports guaranteed to exist on any instance of type `T`, regardless of which overload constructed it.

### Why Requiring *Identical* Public Interfaces Is Too Rigid
In DirectedType, **input parameters are public ports**. Overloads with different constructors necessarily differ in their input ports:

* `\Link(url: String, ...)` vs. `\Link(to: Anchor, ...)`
* `\PadIn(padding)` vs. `\PadIn(padding_x, padding_y)` vs. `\PadIn(padding_x)`
* `\NoteStyle(padding)` vs. `\NoteStyle(padding_x, padding_y)`
* `\Transition(easing, interrupt)` vs. `\Transition(bounce)`

Requiring all overloads of a component to expose identical public port sets would either forbid these idiomatic overloads or force nonsensical dummy aliases (e.g., faking `url` on an anchor `\Link`, or faking a single `padding` on an asymmetric `NoteStyle`).

### Core Proposal
Split static port type checking into two clean rules:

1. **Abstract Component Types (`T`) $\rightarrow$ Overload Intersection:** Any value whose static type is a component name `T` without a single statically known overload exposes the **intersection** of public ports shared (with compatible types) across all overloads of `T`.
2. **Explicit Constructor Overloads (`T#k`) $\rightarrow$ Concrete Overload Interface:** Whenever a node originates from a concrete constructor literal (`\let x = \T(...)` or `self` on `\T(...)`) whose single overload $O_k$ is uniquely determined at that site (accounting for explicit ports, active `\env` bindings, and enclosing `\Children(...)` ports), accessing ports unique to $O_k$ outside the intersection remains valid.

---

## 2. Core Type Model: Overload Intersection

### 2.1 Public Port Map of a Single Overload
For any component overload $O_i$ of component $T$, define its public port map $\text{Pub}(O_i) : \text{PortName} \rightharpoonup \text{StaticType}$ as the union of:

1. **Declared parameters** (`p: Type`, including `env` parameters), unless explicitly shadowed as private.
2. **Exported aliases** (`\alias name = expr;`), with their annotated or inferred `StaticType`.
3. **Reactive state ports** (`\state name: Type = expr;`).
4. **Synthesized spatial boundary ports** (`left`, `top`, `right`, `bottom` when `x`/`y`/`width`/`height` are present) and standard pagination ports (`page`, `end_page`).

Private `\let` bindings are excluded from $\text{Pub}(O_i)$.

### 2.2 Intersection Interface of a Component Type
For a component $T$ with overloads $\text{Overloads}(T) = \{O_1, \dots, O_n\}$, define its abstract interface as:

$$\text{Interface}(T) = \Big\{\, (p, \tau) \;\Big|\; \forall i \in \{1..n\},\; (p, \tau_i) \in \text{Pub}(O_i) \;\wedge\; \tau = \text{unify}(\tau_1, \dots, \tau_n) \,\Big\}$$

A port $p$ belongs to $\text{Interface}(T)$ if and only if **every** overload of $T$ exposes $p$ with a mutually compatible static type.

> **Existing Precedent:** `infer_deposit_elem_public_ports` in `src/compiler/expand/typecheck.rs` already computes this exact port intersection across matching component overloads for pagination deposit/collect schemas.

### 2.3 Fit with the Existing Standard Library
Every overloaded component in `components/` and `examples/components/` already places its consumer contract inside $\text{Interface}(T)$ while keeping constructor-only arguments outside it:

| Component | Overload-Specific Inputs (Excluded from Intersection) | Shared Consumer Interface $\text{Interface}(T)$ |
| :--- | :--- | :--- |
| **`NoteStyle` / `CardStyle`** | `padding` (Overload 1) | `bg`, `border`, `radius`, `padding_x`, `padding_y`, ... |
| **`Link`** | `url: String` vs. `to: Anchor` | `color`, `underline`, `bg`, `current_*`, `focused`, `hovered`, `x`, `y`, ... |
| **`PadIn` / `PadOut`** | `padding`, `padding_x`, `padding_y` | `x`, `y`, `width`, `height`, `left`, `top`, `right`, `bottom` |
| **`Spacer`** | — (each overload provides missing axis via `\alias`) | `x`, `y`, `width`, `height`, `left`, `top`, `right`, `bottom` |
| **`HDivider` / `VDivider`** | — (fluid overload exposes `width`/`height` via `\alias`) | `x`, `y`, `width`, `height`, `color`, `thickness`, `left`, `top`, `right`, `bottom` |
| **`VStackStretch` / `HStackStretch`** | — (intrinsic overload exposes main axis via `\alias`) | `x`, `y`, `width`, `height`, `gap`, `left`, `top`, `right`, `bottom` |

In the motivating `NoteCard` example:
* If `NoteStyle` Overload 1 includes `\alias padding_x = padding; \alias padding_y = padding;`, then `padding_x` and `padding_y` are in $\text{Interface}(\text{NoteStyle})$, so `NoteCard` checks cleanly at definition time—even without Overload 2 faking a `padding` alias.
* If `NoteStyle` Overload 1 omits `\alias padding_x`, then `padding_x` drops out of $\text{Interface}(\text{NoteStyle})$, and `NoteCard` immediately reports a compile-time error pointing to the missing overload(s).

---

## 3. Exception Rule: Visibility of Explicit Overloads

Restricting *every* node reference to $\text{Interface}(T)$ would unnecessarily reject valid local code such as:

```dt
\let compact = \NoteStyle(bg: #f8fafc, padding: 12px);
\let doubled = compact.padding * 2; // `padding` is only on Overload 1, not in Interface(NoteStyle)
```

To preserve this ergonomics without weakening soundness, the type system distinguishes between:
* **Abstract node type:** `Node(T)` — member access checks $\text{Interface}(T)$.
* **Concrete overload type:** `NodeOverload(T, k)` — a subtype of `Node(T)` (`NodeOverload(T, k) <: Node(T)`) whose member access checks $\text{Pub}(O_k)$.

### 3.1 When a Reference Has Concrete Overload Type `NodeOverload(T, k)`
A reference carries `NodeOverload(T, k)` when **both**:
1. It originates from a concrete constructor literal in scope (e.g., `\let x = \T(...)` without an explicit `: T` widening annotation, an unannotated `\let` alias of one, an imported top-level unannotated `\let` bound to a literal, or `self` inside `\T(...)`), **and**
2. Overload resolution at that literal site uniquely determines a single overload $O_k$ of `T`.

*(Inside an overload $O_k$'s own `\Component` body, its own bare and `self` ports obviously see all of $\text{Pub}(O_k)$.)*

### 3.2 Accounting for Enclosing Containers & `\Children(...)`
Because overload selection depends on ports injected by an enclosing container's `\Children(...)` directive as well as explicit arguments and `\env` bindings, determining $O_k$ must account for container visibility.

Crucially, **DirectedType's lexical hermeticity guarantees that the enclosing container chain is always visible wherever a constructor literal is in lexical scope**:

| Lexical Location of `\let x = \Foo(...)` | Port Sources for Overload Selection | Resolvable Statically? |
| :--- | :--- | :--- |
| **1. Top-level document scope** (direct child of `window`) | Explicit ports + top-level `\env` bindings (`window` injects no `\Children` ports) | **Yes** — unique overload $O_k$ |
| **2. Direct internal child of `\Component Def` body** | Explicit ports + `\env` bindings in `Def` (caller `\Children` never applies to internal body elements; `Def` itself is one fixed overload) | **Yes** — unique overload $O_k$ |
| **3. Inside an element literal's `{ ... }` block** (`\Outer(...) { \let x = \Foo(...); }`) | Explicit ports + active `\env` bindings + ports injected by `\Outer`'s `\Children(...)` | **Yes, via top-down resolution** (resolve `\Outer`'s overload first, then trace its `\Children` slot through any internal wrappers like `\VStackStretch { \Children }`) |
| **4. Inside an element's port list** (`\Card(style: \NoteStyle(...))`) | Explicit ports + active `\env` bindings (value nodes in ports receive no `\Children` ports) | **Yes** — unique overload $O_k$ |

Because overload selection depends only on which **port names** are present (never on runtime values), resolving element overloads **top-down** from the root (or `\Component` body root) determines every enclosing container's injected `\Children(...)` port set before resolving its children. By the definition-time disjointness rule, that port set selects at most one overload $O_k$.

#### Container `\Children` Inside a Structural `\match`
There is one case where an enclosing container does *not* inject a single fixed port set: when `\Outer` places `\Children` inside multiple arms of a structural `\match` that push different ports (for example, `Compact => \VStackStretch(width: w) { \Children }` vs. `Expanded => \HStackStretch(height: h) { \Children }`).

In that case, `\Foo(...)` inside `\Outer { ... }` can resolve to different overloads across arms ($O_{k_1}, O_{k_2}, \dots$). Rather than picking one arbitrarily, `x`'s static type automatically falls back to the **intersection of those reachable overloads** $\bigcap_{j} \text{Pub}(O_{k_j})$ (which is always at least as rich as $\text{Interface}(\text{Foo})$).

### 3.3 When a Reference Widens to Abstract `Node(T)` (Intersection Only)
Member access is strictly checked against $\text{Interface}(T)$ for:

1. **Component parameters and `env` parameters** (`style: NoteStyle`, `env note_style: NoteStyle`) — even if a caller passes a concrete `NodeOverload(NoteStyle, 1)`, the callee's body is checked hermetically against `Node(NoteStyle)`.
2. **Explicitly typed bindings** (`\let s: NoteStyle = \NoteStyle(padding: 12px);`) — writing `: NoteStyle` explicitly widens the binding to `Node(NoteStyle)`.
3. **`parent` and `children` references** inside a `\Component` definition.
4. **Branching / joined expressions** (`cond ? \NoteStyle(padding: 8px) : \NoteStyle(padding_x: 12px, padding_y: 8px)` or structural `\match` blocks whose arms produce different overloads of `T`). Joining `NodeOverload(T, a)` and `NodeOverload(T, b)` with $a \ne b$ produces `Node(T)` (or the subset intersection $\text{Pub}(O_a) \cap \text{Pub}(O_b)$); joining two expressions of the *same* overload `NodeOverload(T, a)` preserves `NodeOverload(T, a)`.
5. **Programmable UI / companion handles** typed as `T`.

---

## 4. Correlated Structural `\match` & Explicit Non-Goals

Consider a parent and child chosen by separate structural `\match`es on the same boolean or enum `flag`, where the two branches use mode-specific ports outside $\text{Interface}(T)$:

```dt
\let p = \match flag {
    true  => \Parent(mode_a_port: 10px)
    false => \Parent(mode_b_port: 20px)
};

\match flag {
    true  => \Child(a: p.mode_a_port)
    false => \Child(b: p.mode_b_port)
}
```

### Design Stance: No General Theorem Prover
1. **Nested `\Children` case already works via existing expansion rules:** When `Child`'s `\match flag` is nested inside `Parent`'s `\match flag` (via `\Children`), DirectedType's existing **same-scrutinee collapse** ([`structural_match_scc_cycle_analysis.md`](./structural_match_scc_cycle_analysis.md#L178-L181)) specializes the child's `\match` within each parent arm, so `parent` is already a single concrete overload in each arm without any extra proving.
2. **Sibling / split `\match`es are intentionally not correlated in v1:** Like Rust, TypeScript, and Swift ("boolean blindness"), DirectedType does not attempt to prove cross-statement branch correlations with a boolean/SMT prover. For spatial layout switches (`VStackStretch` vs. `HStackStretch`, `PadIn` vs. `PadOut`), all spatial ports already live in $\text{Interface}(T)$. When two overloads have disjoint domain ports that callers couple tightly, unifying them into a single `\match` or using two distinct component names produces clearer, less fragile code.
3. **Future optional escape hatch (if ever needed):** If real-world documents frequently hit the sibling `\let p = \match flag` pattern, a tiny syntactic refinement—recording `scrutinee_key -> [(arm, overload_idx)]` on `\let`-bound match nodes and narrowing `p` when the current `MatchGuard` pins the exact same `ScrutineeKey`—can be added backwards-compatibly in ~15–20 lines with zero solver machinery.

---

## 5. Programmable UI & Companion Contract

In the Rust/WASM companion model (`directedtype-guest`, `directedtype-macros`), one companion struct serves **all** overloads of a `.dt` component:

* **Current API (`ctx.get_port_*`):** Ports in $\text{Interface}(T)$ are guaranteed present on every instance of `T` (so `ctx.get_port_distance("width")` will never silently return `None` due to a forgotten alias on one overload).
* **Future typed bindings & dynamic DOM construction:** If typed Rust accessor structs or component handles are generated from `.dt` definitions, $\text{Interface}(T)$ defines the exact unconditional fields of `struct TPorts` / `Handle<T>`, while overload-specific ports (if exposed at all) naturally become `Option<...>` or per-overload enum variants.

---

## 6. Compiler Implementation Sketch

1. **Compute Component Interfaces (`src/compiler/expand/schema.rs`):**
   * Add a cached helper `compute_component_interface(name, registry, enums) -> HashMap<String, StaticType>` that computes $\text{Pub}(O_i)$ for each overload and retains only ports present with compatible `StaticType`s in all overloads (unifying the logic currently local to `infer_deposit_elem_public_ports` in `typecheck.rs`).
2. **Refine `StaticType::Node` (`src/compiler/expand/typecheck.rs`):**
   * Extend `StaticType::Node` to carry an optional concrete overload index (e.g., `StaticType::Node { name: String, overload: Option<usize> }`, or a dedicated `StaticType::NodeOverload(String, usize)`).
   * Update `StaticType::matches` so `Node { name: T, overload: Some(_) }` matches `Node { name: T, overload: None }` (subtyping), and update ternary/match join logic (`unify_types`) so joining different overloads of `T` widens to `overload: None`.
3. **Tighten `infer_member_access_type` (`src/compiler/expand/typecheck.rs`):**
   * For `overload: Some(k)`, resolve member `m` against $\text{Pub}(O_k)$.
   * For `overload: None`, resolve member `m` against $\text{Interface}(T)$.
   * When `m` is missing from $\text{Interface}(T)$ but present in a proper subset of overloads, emit a targeted diagnostic naming the overloads that *do* expose `m` and the overload(s) missing `m` (suggesting either adding an `\alias` to the missing overload(s) or narrowing the reference).
4. **Definition-Time Component Checking:**
   * Run a lightweight definition-time typecheck pass over every declared/imported `\Component` body (checking expressions against declared parameter types using `Node { name: T, overload: None }`), catching broken component contracts like `NoteCard` even when no document instantiates the failing overload.
5. **Top-Down Overload Resolution for Local `\let` Bindings:**
   * During expansion/typechecking, propagate the enclosing container's resolved `\Children(...)` port set downward so unannotated `\let x = \T(...)` bindings record `overload: Some(k)` when a single overload is selected, and `overload: None` (or subset intersection) when the enclosing container's `\Children` spans heterogeneous `\match` arms.
