# DirectedType (DTML) Design Document: SCC-Decomposed Cycle Analysis & Factored Scheduling for Structural `\match`

- **Status:** Proposed Architecture (Refines Phase 3 of [`responsive_layouts_and_geometric_validation.md`](./responsive_layouts_and_geometric_validation.md))
- **Topic:** Exact Match Orthogonality via Tagged Union Graph + Tarjan's SCC, Recursive SCC-Splitting Cycle Verification, & Unified Gated Graph Execution
- **Target Areas:** Expansion (`src/compiler/expand/`), Dependency Graph (`src/compiler/graph.rs`), Topological Scheduling (`src/compiler/topo.rs`), Evaluation (`src/compiler/eval.rs`), Layout Verification (`src/compiler/verify.rs`), Compiled Document (`src/compiler/compiled.rs`), Rendering & Hit-Testing (`src/render/`, `src/pdf/`)
- **Related Docs:** [`responsive_layouts_and_geometric_validation.md`](./responsive_layouts_and_geometric_validation.md), [`overloading.md`](./overloading.md), [`state_and_logic.md`](./state_and_logic.md), [`lexical-scoping.md`](./lexical-scoping.md), [`dom.md`](./dom.md)

---

## 1. Executive Summary & Problem Statement

Phase 3 of [`responsive_layouts_and_geometric_validation.md`](./responsive_layouts_and_geometric_validation.md#L201-L209) originally proposed compiling structural `\match` by enumerating all reachable branch combinations $\mathcal{M} = \{M_1, \dots, M_k\}$ and pre-compiling an independent `CompiledDocument` for each combination, bounded by a global sanity cap (e.g., 32 variants).

While that works when a document has a single top-level viewport breakpoint (`Compact | Medium | Expanded`), it breaks down immediately once authors use structural `\match` for local UI state—such as buttons swapping DOM subtrees on `pressed: Boolean`, icons/badges toggling on enum state, or collapsible panels:

- 1 responsive `screen` enum (3 arms) + 20 stateful buttons (2 arms each) = $3 \times 2^{20} = 3{,}145{,}728$ reachable combinations.
- Even **6 buttons** ($3 \times 2^6 = 192$) blows past any reasonable global cap, causing combinatorial explosion in **both** compile-time cycle verification **and** runtime pre-compiled document storage.

### Why Simple DOM-Locality Heuristics Are Unsound
A core feature of DirectedType is that equations can wire properties across arbitrary nodes in the same **lexical scope**, even when intermediate components place hundreds of DOM nodes between them. Two `\match`es that appear far apart in the DOM tree can still form a real cross-match cycle via lexical-scope bindings, while two adjacent `\match`es may be completely independent. Any analysis based purely on DOM proximity would either miss real cycles (unsound) or reject valid programs (imprecise).

### Core Insight & Solution
**Cycle orthogonality is a property of the dependency graph, not the DOM tree.**

Instead of expanding and checking the Cartesian product $\prod_i |B_i|$ of match arms, we:
1. **Expand each match arm once** ($O(\sum_i |B_i|)$) into a single **Tagged Union Graph** $G_\cup$ using lightweight **Slot Proxy** and **Sibling Relay** boundary nodes.
2. **Run Tarjan's Strongly Connected Components (SCC) algorithm** on $G_\cup$ in **linear time** $O(|V_\cup| + |E_\cup|)$.
3. **Exploit Exact SCC Orthogonality:**
   - Every directed cycle in *any* reachable combination must lie wholly within a single non-trivial SCC of $G_\cup$.
   - Any `\match` outside every non-trivial SCC is **globally cycle-free and orthogonal**—eliminated in linear time with **zero** combination enumeration (covering virtually all button-state, icon, badge, and same-direction DOM swaps).
   - Matches in *different* non-trivial SCCs are **provably orthogonal** for cycle existence, even if one-way lexical-scope edges connect them across hundreds of DOM nodes.
   - Distant lexical-scope edges that *do* have a return path are **automatically placed in the same SCC** by Tarjan and checked together via **scrutinee grouping, boundary dominance pruning, and recursive SCC-splitting**.
4. **Reuse the Exact Same SCC Decomposition at Runtime (Unified Gated Graph + SCC-Factored Schedule):**
   - All orthogonal matches share **one** global topological schedule with active-arm gating and incremental invalidation—eliminating $2^N$ pre-compiled `CompiledDocument`s.
   - Even multiple independent direction-flipping matches (e.g., `VStack` vs `HStack`) in distinct SCCs do not multiply at runtime: the outer schedule walks the condensation DAG $\text{Cond}(G_\cup)$, and each non-trivial SCC executes its own tiny pre-computed local mini-schedule.

### Complexity Profile (Guarantees vs. Worst Case)

The worst-case runtime has the exact form:
$$O\Big(|V_\cup| + |E_\cup| \;+\; \sum_{r=1}^{m} \text{solve}(K_r)\Big)$$
where $K_1, \dots, K_m$ are the non-trivial SCCs of $G_\cup$:

- **Deterministic linear guarantee ($O(|V_\cup| + |E_\cup|)$):** Any number of same-direction DOM swaps (e.g., 500 stateful buttons with 500 independent `pressed` booleans) produce **zero** non-trivial SCCs ($m = 0$). Recursive checking runs **0 times**—purely deterministic, not probabilistic.
- **Additive across independent regions:** 10 independent widgets swapping `\VStack` $\leftrightarrow$ `\HStack` on 10 distinct scrutinees—alongside 500 stateful buttons ($2^{510}$ global combinations)—land in **10 isolated 1-scrutinee SCCs** plus 500 trivial SCCs, taking $O(|V_\cup| + |E_\cup|) + 10 \times 2$ work instead of $2^{510}$.
- **Polynomial on vertical chains of nested flips (with sub-SCC memoization):** A chain of $n$ nested direction-flipping widgets with distinct scrutinees collapses into one SCC in $G_\cup$, but projecting constraints onto surviving sub-SCCs and memoizing solved sub-SCCs reduces both verification and runtime schedule size from $O(2^n)$ down to $O(n)$ splits (Section 3.2 & Section 4.1).
- **True worst case is co-NP-complete (exponential inside one tangled SCC):** Deciding whether *no* branch assignment produces a cycle inside a **single** non-trivial SCC $K_r$ containing $k$ distinct, mutually-entangled independent scrutinees is **co-NP-complete** (reducible from 3-SAT; Section 3.4). Inside such an SCC, recursive SCC-splitting acts as a DPLL/SAT-style backtracking solver bounded by a **per-SCC** split budget—not a worst-case polynomial guarantee. Likewise, deeply nested `\Children`-duplicating matches with distinct scrutinees are bounded by an expansion-node budget (Section 2.3).

---

## 2. Linear-Size Expansion: The Tagged Union Graph $G_\cup$

To avoid exponential AST expansion before cycle checking even begins, we expand each arm $b \in B_i$ of each structural `\match` site $S_i$ **once**, wiring its boundary to the ambient skeleton graph $G_0$ through fixed-size interface nodes.

### 2.1 Scrutinees & Conjunctive Path Guards

Every node and edge inside a structural `\match` arm is tagged with its **path guard** (the conjunction of arm selections along its enclosing `\match` chain):

```rust
/// Unique identifier for a structural `\match` expression in the expanded tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MatchSiteId(pub u32);

/// Arm index within a `MatchSiteId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MatchArmId(pub u16);

/// Canonical independent decision variable driving one or more match sites.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ScrutineeKey {
    /// A root finite `\state` variable (`Boolean` or `\Enum`) or a pure derived
    /// expression traced back to a single root `\state`.
    StateVar(VarId),
    /// The continuous viewport + print domain `(window.width, window.height, window.is_print)`
    /// (shared across all viewport guard `\match`es and viewport-derived `\Enum`s like `screen`).
    ViewportDomain,
    /// A derived expression depending on multiple independent roots (tracked symbolically).
    Derived(VarId),
}

/// An atomic branch assumption: "match site `site` took arm `arm`".
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArmChoice {
    pub site: MatchSiteId,
    pub arm: MatchArmId,
}

/// Conjunctive guard on a node or edge in `G_union` (empty = unconditional skeleton `G_0`).
/// Interned into a compact `GuardId(u32)` table on `VariableGraph`.
pub type MatchGuard = SmallVec<[ArmChoice; 4]>;
```

- Nodes and edges outside any `\match` (the skeleton $G_0$) have the empty guard `⊤` (`GuardId::UNCONDITIONAL`).
- A nested `\match` $S_{\text{inner}}$ inside arm $a$ of $S_{\text{outer}}$ tags its arm $b$ with `[ (S_outer, a), (S_inner, b) ]`.
- Two match sites $S_1, S_2$ matching on the same derived enum `screen` (or on viewport predicates over `window.width` / `window.height`) share `ScrutineeKey::ViewportDomain`, so their arms carry exact geometric domains $D(S_i, b) \subseteq [W_{\min}, \infty) \times [H_{\min}, \infty)$ extracted as in [`responsive_layouts_and_geometric_validation.md`](./responsive_layouts_and_geometric_validation.md#L113-L117).

---

### 2.2 Boundary Wiring Patterns (Keeping $G_\cup$ Strictly Linear)

What edges can cross the boundary of a structural `\match` site $S_i$? Exactly four mechanisms exist in DirectedType:

#### 1. Single-Child & `\let`-Bound Matches → **Slot Proxy Variables**
When every arm of $S_i$ expands to a single root element (the common case for button states, icons, `\let x = \match ...`, and top-level layout regions):
- Allocate one synthetic **Slot Node** `slot_i` representing $S_i$'s external interface.
- **Inbound parent/container ports** (pushed down by `\Children(...)`, e.g., `x`, `y`, `width`): the enclosing container writes `slot_i.width`, and each arm $b$'s root node reads `slot_i.width` (unless arm $b$ overrides it explicitly) via a tagged edge `(slot_i.width -> arm_b_root.width, guard = (S_i, b))`.
- **Outbound ports** (read by enclosing `children.*` aggregations, next sibling `prev.*`, or external lexical references `x.port`): each arm $b$'s root node writes into `slot_i.port` via a **Slot Mux** equation:
  ```text
  slot_i.port = mux(S_i) {
      arm_0 => arm_0_root.port,
      arm_1 => arm_1_root.port,
      ...
  }
  ```
  In $G_\cup$, this adds one tagged edge `(arm_b_root.port -> slot_i.port, guard = (S_i, b))` per arm—never multiplying across sibling matches.

#### 2. Variable-Arity & Empty-Arm (`{}`) Siblings → **$O(N)$ Sibling Relay Chains**
Consider $N$ consecutive optional siblings inside a `\VStack`:

```dt
\VStack {
    \Header
    \match show_banner { true => \Banner, false => {} }
    \match show_alert  { true => \Alert,  false => {} }
    \Body
}
```

Naively expanding `prev` pointers for `\Body` across $N$ consecutive optional siblings would create $2^N$ possible predecessors. Instead, insert a single **Chain Relay Node** `after_Si` after each variable-arity match site $S_i$:

```mermaid
flowchart LR
    H["Header.bottom"]
    B["Banner.y → Banner.bottom"]
    R1["after_S1.bottom (mux)"]
    A["Alert.y → Alert.bottom"]
    R2["after_S2.bottom (mux)"]
    Body["Body.y"]

    H -->|"show_banner == true"| B
    B -->|"show_banner == true"| R1
    H -->|"show_banner == false (bypass)"| R1
    R1 -->|"show_alert == true"| A
    A -->|"show_alert == true"| R2
    R1 -->|"show_alert == false (bypass)"| R2
    R2 --> Body
```

- **Size:** Strictly **$O(N)$ nodes and $O(N)$ edges** for $N$ consecutive optional siblings (symmetrically for `next.*` chains running right-to-left).
- **First-child fallback (`prev ? prev.bottom + gap : y`):** Each relay node tracks a boolean presence flag `has_prev`: if `prev` is absent (e.g., all preceding siblings took `{}`), the mux falls back to the container's `y` edge (`VStack.y -> child.y`).
- **Parent aggregations (`sum(children.height)`, `max(children.width)`, `children.len`):** Each arm $b$ of $S_i$ computes its local contribution (e.g., `0px` for `{}`, `arm_root.height` for 1 child, `sum(arm_children.height)` for $m$ children) into `slot_i.agg_height` via a Slot Mux, and the parent aggregates linearly across its direct children and match slots.

#### 3. Arbitrary Lexical-Scope References → **Direct Tagged Edges**
If an expression inside arm $b$ of $S_i$ reads `sidebar.right` or `header.height` from an enclosing lexical scope—even 10 component layers away—rewriting simply resolves `sidebar.right` to its existing `VarId` in $G_0$ (or to `slot_sidebar.right` if `sidebar` is itself a `\let`-bound `\match`) and emits the tagged edge `(sidebar.right -> inner_var, guard = (S_i, b))`.

#### 4. Expansion-Time Structural Checks (Local & Polynomial)
Before building $G_\cup$, two local structural checks run without enumerating global combinations:
- **Per-arm local cycle check:** Verify each arm subgraph $V_{\text{int}}(b)$ contains no purely internal cycle.
- **Sibling `prev.*` / `next.*` port-existence check:** A single left-to-right linear scan over a container's child list tracks the set of "possibly immediately preceding elements" (`last_possible`, size $\le N$) and verifies any port accessed via `prev.foo` exists with a compatible type on every element in `last_possible`.
- **Container `children.len` structural `\assert`s:** For a container asserting e.g. `\assert children.len == 1` (like `\Center`), compute the feasible child-count set from the container's *direct* variable-arity children only (checking min/max bounds or the small local count sum for that container). Fixed-arity matches (where every arm yields the same child count) contribute a constant and add zero branching.

---

### 2.3 The One Genuine Expansion-Time Coupling: `\Children`-Wrapping Matches

There is one DirectedType construct where a `\match` arm genuinely affects expansion of a subtree passed into it: a `\Component` body whose `\match` places `\Children(...)` inside containers that push **different port sets**, changing **component overload selection** inside the caller's children:

```dt
\Component AdaptiveShell(width: Distance, height: Distance) {
    \match screen {
        Compact  => \VStackStretch(width: width) { \Children }
        Expanded => \HStackStretch(height: height) { \Children }
    }
}
```

Here, a child `\Card` inside `\AdaptiveShell { \Card }` receives `width` in `Compact` (selecting overload `Card(width)`) and `height` in `Expanded` (selecting overload `Card(height)`). Therefore, `\Children` must be expanded once per arm of `AdaptiveShell`.

This remains well-behaved in practice for three reasons:
1. **Same-scrutinee collapse:** If an inner `AdaptiveShell` also matches on `screen` inside `Compact`, the expander already knows `screen == Compact` from the active path guard and specializes directly—**no re-branching**.
2. **Sibling matches never multiply:** 50 stateful buttons inside `\AdaptiveShell { ... }` expand once inside `Compact` and once inside `Expanded` ($2 \times 50 = 100$ arm expansions), **never** $2 \times 2^{50}$.
3. **Uniform integration into $G_\cup$:** Both expanded copies of `\Children` receive distinct `NodeId`s tagged with `(AdaptiveShell, Compact)` and `(AdaptiveShell, Expanded)` respectively, wiring any shared lexical-scope references to the same external `VarId`s in $G_\cup$.

*(If an author nests deeply many `\Children`-duplicating matches over distinct independent scrutinees, enforce a generous expansion-node budget diagnostic rather than hanging.)*

---

## 3. Exact Orthogonality & Cycle Detection via Tarjan's SCC

### 3.1 Formal Model & Orthogonality Theorem

Let:
- $G_0 = (V_0, E_0)$ be the unconditional skeleton graph (nodes and edges outside all `\match` arms).
- For each match site $S_i$ and arm $b \in B_i$, let $G_{i,b} = (V_{i,b}, E_{i,b})$ be its locally expanded subgraph plus its boundary edges (slot/relay/lexical edges), each tagged with its conjunctive `MatchGuard`.
- Define the **Tagged Union Graph**:
  $$G_\cup = \Big(V_0 \cup \bigcup_{i,b} V_{i,b},\;\; E_0 \cup \bigcup_{i,b} E_{i,b}\Big)$$
- For any globally feasible assignment $M$ (an assignment to all independent finite `\state` variables and a concrete viewport $(W, H, \text{is\_print}) \in [W_{\min}, \infty) \times [H_{\min}, \infty) \times \{\text{false}, \text{true}\}$), let $G(M) \subseteq G_\cup$ be the active subgraph containing only edges whose `MatchGuard` is satisfied by $M$.

#### Theorem 1 (SCC Localization & Exact Match Orthogonality)
Let $\mathcal{K} = \{K_1, \dots, K_m\}$ be the **non-trivial Strongly Connected Components** of $G_\cup$ (i.e., SCCs with $|K_r| > 1$ or a self-loop), computed by Tarjan's algorithm in $O(|V_\cup| + |E_\cup|)$ time.

1. **Cycle Localization:** Every directed cycle $C$ in $G(M)$, for *every* feasible global assignment $M$, lies **wholly inside a single non-trivial SCC** $K_r \in \mathcal{K}$.
   - *Proof:* $G(M)$ is a subgraph of $G_\cup$, so every vertex and edge of $C$ belongs to $G_\cup$. All vertices on a directed cycle are mutually reachable in $G_\cup$, hence belong to the same SCC $K_r$. Since $C$ has at least one edge, $K_r$ is non-trivial. $\square$
2. **Global Linear-Time Acyclicity Certificate:** If $\mathcal{K} = \emptyset$ ($G_\cup$ is a DAG), then **all $\prod_i |B_i|$ reachable combinations are provably cycle-free** in $O(|V_\cup| + |E_\cup|)$ time—zero combinations are ever enumerated.
3. **Exact Orthogonality Between Matches:** Let $\mathcal{S}(K_r)$ be the set of match sites with at least one edge inside $K_r$.
   - Any match site $S_i \notin \bigcup_r \mathcal{S}(K_r)$ is **globally orthogonal** and cannot participate in any cycle under any combination.
   - Two match sites $S_i, S_j$ that never appear together in the same $K_r$ are **provably orthogonal for cycle existence**: checking each $K_r$ independently over $\mathcal{S}(K_r)$ is both **sound** (no real cycle can be missed) and **exact** (any consistent cycle found inside $K_r$ extends to a globally reachable assignment).

---

### 3.2 Worked Examples

#### Example A: 10 Independent `VStack`/`HStack` Widgets + 500 Stateful Buttons ($2^{510}$ Combinations)
Suppose an app contains:
- **500 stateful buttons**, each switching DOM subtrees on its own independent `pressed: Boolean` scrutinee, where both arms keep top-down `width` and bottom-up `height`.
- **10 independent responsive/toggleable widgets** scattered across the page, each switching between a `\VStack`-like arm (`width -> height`) and an `\HStack`-like arm (`height -> width`) on its own independent scrutinee `flip_1, ..., flip_10`.

Tracing Pass 1 (Tarjan on $G_\cup$):
- **Standard containers do not merge sibling SCCs:** In `\VStackStretch`, `width` fans *out* to every child and `height` sums *in* from every child; in `\VStack`, `child_1.bottom -> child_2.y` is strictly one-way, and `VStack.width -> child.x` only affects position `x`, never `width` or `height`. None of these create a return path from widget $j$ back into widget $i$'s dimensions.
- **All 500 buttons** land in trivial size-1 SCCs $\implies$ **0 recursive calls**.
- **The 10 direction-flipping widgets** land in **10 disjoint non-trivial SCCs** $K_1, \dots, K_{10}$, each containing **just 1 scrutinee (`flip_r`)**.
- Total verification work: $O(|V_\cup| + |E_\cup|) + 10 \times 2$—strictly additive across regions, never $2^{510}$.

#### Example B: Vertical Chain of $n$ Nested Direction-Flipping Widgets (With & Without a Top-to-Bottom Edge)
Consider a vertical chain of vertices $1, 2, \dots, n$ where each independent match $S_i$ ($i = 1, \dots, n-1$) provides:
- edge $i \to i+1$ in branch $b_1$, and
- edge $i+1 \to i$ in branch $b_2$,

optionally accompanied by an unconditional top-to-bottom edge $1 \to n$ (modeling $n$ nested `VStack`/`HStack` flips plus a lexical-scope edge from top to bottom):

```text
  1 <==(S_1)==> 2 <==(S_2)==> 3 <== ... ==> n
  └──────────────── (optional 1 → n) ────────┘
```

1. **Yes—all $n$ vertices collapse into ONE single SCC in $G_\cup$** (both *with* and *without* the $1 \to n$ edge!), because in $G_\cup$ you can walk forward $1 \to 2 \to \dots \to n$ via $b_1$ edges and backward $n \to \dots \to 2 \to 1$ via $b_2$ edges.
2. **Why naive recursive SCC-splitting without memoization blows up to $O(2^{n-1})$:**
   - Look at the cycle-free chain (without $1 \to n$). Splitting on $S_1 = b_1$ (`1 -> 2` only) peels vertex `1` off and leaves the remaining SCC `{2, ..., n}`. Splitting on $S_1 = b_2$ (`2 -> 1` only) *also* peels vertex `1` off and leaves the **exact same** remaining SCC `{2, ..., n}`!
   - Without caching solved sub-SCCs, naive recursion solves `{2, ..., n}` twice, `{3, ..., n}` four times, ..., doing $2^{n-1}$ redundant calls even though $S_1$ no longer appears anywhere in `{2, ..., n}`!
3. **How sub-SCC memoization collapses BOTH cases to $O(n)$ splits:**
   - Before recursing on a surviving sub-SCC `sub_scc`, **project `ctx` onto only the scrutinees that actually appear on edges inside `sub_scc`**, and memoize on `(sub_scc, projected_ctx)`:
   - **Without $1 \to n$:** Branch $S_1 = b_1$ solves `({2..n}, {})` once; branch $S_1 = b_2$ produces the identical key `({2..n}, {})` and hits the cache immediately $\implies$ **$O(n)$ splits total**.
   - **With $1 \to n$ (genuine cycle when every $S_i = b_2$):**
     - Branch $S_1 = b_1$ deletes `2 -> 1`, giving vertex `1` in-degree 0—which immediately kicks both vertex `1` *and* the `1 -> n` edge out of the SCC! The remaining SCC is just `{2..n}` (no `1 -> n` edge), solved in $O(n)$ splits via memoization.
     - Branch $S_1 = b_2$ keeps `1 -> n` alive and walks $S_2 = b_2, \dots, S_{n-1} = b_2$ (each $S_k = b_1$ branch similarly kills `1 -> n` and hits the memoized `{k+1..n}` chain!), immediately discovering the genuine cycle $1 \to n \to n-1 \to \dots \to 2 \to 1$ in $O(n)$ splits!

#### Example C: Distant Lexical-Scope Coupling Across Intermediate Components
Consider 50 stateful buttons alongside two components in the same lexical scope separated by 4 layers of wrapper components (`DeepWrapper1..4`, ~200 intermediate DOM nodes):

```dt
\let panel_a = \DeepWrapper1 {
    \DeepWrapper2 {
        \match state_a {
            Mode1 => \Comp1(width: 200px, height: panel_b.width)  // lexical edge from panel_b
            Mode2 => \Comp2(width: 200px, height: 100px)
        }
    }
}
\let panel_b = \DeepWrapper3 {
    \DeepWrapper4 {
        \match state_b {
            Mode1 => \Comp3(width: panel_a.height, height: 100px) // lexical edge from panel_a
            Mode2 => \Comp4(width: 150px, height: 100px)
        }
    }
}
```

Tracing all $2^{52} \approx 4.5 \times 10^{15}$ combinations:
1. **Tarjan on $G_\cup$ (1 linear pass):**
   - All 50 buttons land in trivial size-1 SCCs and drop out immediately.
   - `panel_a` and `panel_b` form **one non-trivial SCC $K_1$** traversing `panel_b.width -> DeepWrapper1/2 -> Comp1.height -> panel_a.height -> DeepWrapper3/4 -> Comp3.width -> panel_b.width`.
2. **Per-SCC Resolution on $K_1$:**
   - Only `state_a` and `state_b` appear in $K_1$. Branching immediately finds the concrete cycle witness under `(state_a == Mode1, state_b == Mode1)`.
   - Conversely, if `panel_a` and `panel_b` both matched on `screen` (with `panel_a` reading `panel_b.width` only in `Compact`, and `panel_b` reading `panel_a.height` only in `Expanded`), `(screen == Compact) ∧ (screen == Expanded)` is **unsatisfiable**, proving the cycle in $G_\cup$ is a **phantom cycle** and certifying the entire document cycle-free.

---

### 3.3 Resolving Each Non-Trivial SCC $K_r$

A non-trivial SCC $K_r$ in $G_\cup$ usually exists for a completely benign reason: a responsive `\match screen` flipping `VStack` (`width -> height`) against `HStack` (`height -> width`), creating a phantom cycle in $G_\cup$ whose opposing edges are mutually exclusive.

To check whether $K_r$ contains any **consistent** cycle—and to avoid combinatorial blowup even inside $K_r$—we combine three techniques:

#### 1. Scrutinee & Viewport Domain Grouping
We branch on **independent `ScrutineeKey`s** appearing on edges of $K_r$, not on individual `MatchSiteId`s:
- 15 widgets in $K_r$ all matching `screen` share one `ScrutineeKey::ViewportDomain` (3 feasible partitions, not $3^{15}$).
- Maintain the active **Constraint Context** $\Phi = (D, \sigma)$:
  - $D \subseteq [W_{\min}, \infty) \times [H_{\min}, \infty) \times \{\text{false}, \text{true}\}$: the intersected viewport/print domain polygon of all active viewport guards (reusing the exact domain arithmetic from [`src/compiler/verify.rs`](../../src/compiler/verify.rs)).
  - $\sigma$: partial assignment mapping finite `ScrutineeKey::StateVar`s to concrete enum/boolean values.
- An edge's `MatchGuard` is **compatible** with $\Phi$ iff every `ArmChoice` in the guard is consistent with $\sigma$ and has non-empty intersection with $D$; it is **forced** (unconditionally active under $\Phi$) iff $\Phi$ implies every `ArmChoice` in the guard.

#### 2. Per-Scrutinee Boundary Dominance Pruning
Before branching on an independent finite `ScrutineeKey::StateVar` $X$ inside $K_r$, compute $X$'s **joint** boundary reachability signature over $K_r$'s external/boundary ports $P(K_r)$ across **all** match sites in $K_r$ controlled by $X$:

$$\Sigma_{X, K_r}(v) = \Big\{(u, w) \in P(K_r) \times P(K_r) \;\Big|\; u \leadsto w \text{ through } X\text{-guarded edges active when } X = v\Big\}$$

- **Soundness requirement:** $\Sigma_{X, K_r}(v)$ **must** be computed jointly across all sites in $K_r$ driven by $X$ (never independently per site when $X$ drives multiple sites in $K_r$, since $X = v_1$ might disable edges at site 1 while enabling a cycle-closing edge at site 2).
- **Dominance rule:** If $X$ is an independent `\state` variable and $\Sigma_{X, K_r}(v_1) \subseteq \Sigma_{X, K_r}(v_2)$, then any cycle achievable with $X = v_1$ is also achievable with $X = v_2$. We skip $v_1$ during cycle checking (for example, an optional panel's empty arm `{}` is typically dominated by its non-empty arm, collapsing 2 branches to 1).
- **Note:** Dominance pruning applies to *cycle checking* only; for runtime mini-schedule generation (Section 4), we still emit a local topological order for each distinct active assignment in $K_r$ (or share one topological order across any values whose edge sets are subsets of a common acyclic union!).

#### 3. Recursive SCC-Splitting with Sub-SCC Memoization

Rather than blindly enumerating all combinations of scrutinees in $K_r$, we recursively split on one scrutinee, re-run Tarjan on the filtered subgraph, and **memoize solved `(sub_scc, projected_ctx)` pairs** (retaining only constraints on scrutinees that still appear inside `sub_scc`):

```rust
fn check_and_schedule_scc(
    graph: &TaggedUnionGraph,
    scc_nodes: &[VarIndex],
    ctx: &ConstraintCtx,
    memo: &mut HashMap<(SccKey, ProjectedCtx), SccRegionId>,
    regions: &mut Vec<SccRegionSchedule>,
    budget: &mut usize,
) -> Result<SccRegionId, CompileError> {
    // 0. Project `ctx` onto only the scrutinees present in `scc_nodes` and check cache.
    let cache_key = (SccKey::from_nodes(scc_nodes), ctx.project_to(graph, scc_nodes));
    if let Some(&cached_id) = memo.get(&cache_key) {
        return Ok(cached_id);
    }

    // 1. Check if ALREADY-FORCED edges inside `scc_nodes` under `ctx` contain a cycle.
    if let Some(cycle) = find_cycle_in_forced_edges(graph, scc_nodes, ctx) {
        return Err(CompileError::ConditionalCyclicDependency {
            cycle,
            witness: ctx.clone(),
        });
    }

    // 2. Recompute condensation DAG of `scc_nodes` using all compatible edges under `ctx`.
    let cond = condensation_dag(graph, scc_nodes, |edge| ctx.is_compatible(edge.guard));
    if cond.nontrivial_sccs.is_empty() {
        // Shattered! All compatible edges form a single DAG -> emit a Leaf schedule.
        let leaf_id = regions.len() as u32;
        regions.push(SccRegionSchedule::Leaf(cond.topo_order_vars()));
        memo.insert(cache_key, SccRegionId(leaf_id));
        return Ok(SccRegionId(leaf_id));
    }

    // 3. Pick an unassigned ScrutineeKey appearing on compatible non-forced edges
    //    (heuristic: pick a scrutinee that splits the SCC or appears in the shortest cycle).
    let scrutinee = select_branching_scrutinee(graph, &cond.nontrivial_sccs[0], ctx);
    let mut arms = Vec::new();

    // 4. Branch on each feasible value/domain-partition of `scrutinee`.
    for (val, next_ctx) in ctx.split_on(scrutinee, graph, scc_nodes) {
        if *budget == 0 {
            return Err(CompileError::MatchCycleAnalysisBudgetExceeded {
                scc_span: span_of(scc_nodes),
            });
        }
        *budget -= 1;

        let branch_cond = condensation_dag(graph, scc_nodes, |e| next_ctx.is_compatible(e.guard));
        let mut steps = Vec::with_capacity(branch_cond.topo_steps.len());
        for step in branch_cond.topo_steps {
            match step {
                CondStep::Single(v) => steps.push(ScheduleStep::Single(v)),
                CondStep::SubScc(sub_nodes) => {
                    let child_id = check_and_schedule_scc(
                        graph, &sub_nodes, &next_ctx, memo, regions, budget,
                    )?;
                    steps.push(ScheduleStep::SccRegion(child_id));
                }
            }
        }
        arms.push((val, steps));
    }

    let id = SccRegionId(regions.len() as u32);
    regions.push(SccRegionSchedule::Branch { scrutinee, arms });
    memo.insert(cache_key, id);
    Ok(id)
}
```

### 3.4 Worst-Case Complexity: Why the Single-SCC Core Is co-NP-Complete

It is important to be precise about what is guaranteed polynomial versus what is inherently worst-case exponential:

- **Proof of co-NP-Completeness inside a single tangled SCC:** Deciding whether a colored directed graph contains *any* consistent cycle is **NP-complete** (and certifying that *no* branch selection creates a cycle is **co-NP-complete**). Given any 3-SAT instance with $m$ clauses $C_0, \dots, C_{m-1}$ over $n$ variables, construct a ring of $m$ vertices $v_0, \dots, v_{m-1}$ with 3 parallel edges $v_j \to v_{(j+1) \bmod m}$ colored by the 3 literals of clause $C_j$. Every cycle must traverse the entire ring, picking one literal per clause; hence a consistent cycle exists **if and only if** the 3-SAT formula is satisfiable.
- **What this means for `check_and_schedule_scc`:**
  - The **linear guarantee** ($O(|V_\cup| + |E_\cup|)$) comes from **Pass 1 (Tarjan on $G_\cup$)** eliminating all fixed-direction swaps and separating independent regions into disjoint SCCs—plus **sub-SCC memoization** collapsing separable chains (Example B) to $O(n)$ splits.
  - Inside a single **inseparable** SCC where $k$ distinct independent scrutinees remain mutually entangled across every split, `check_and_schedule_scc` is a DPLL/SAT-style backtracking search whose early stopping (`cond.nontrivial_sccs.is_empty()` and forced-cycle detection) is a practical heuristic rather than a polynomial worst-case bound.
  - Placing the split budget (`budget`, e.g., 1,024 splits) **per non-trivial SCC** guarantees compilation always terminates quickly while never penalizing orthogonal `\match`es elsewhere in the document.

---

## 4. Runtime Architecture: Unified Gated Graph & SCC-Factored Schedule

Solving compile-time cycle checking alone is only half the story: if runtime still pre-compiled $2^N$ separate `CompiledDocument`s in `ResponsiveCompiledDocument`, 20 stateful buttons would still OOM at compile time.

Fortunately, **the exact same Tarjan SCC decomposition of $G_\cup$ solves runtime scheduling with zero Cartesian product.**

### 4.1 Theorem 2: Condensation DAG + Per-SCC Local Mini-Schedules

Let $\text{Cond}(G_\cup)$ be the **condensation DAG** obtained by contracting each SCC of $G_\cup$ into a single supernode:
- Every trivial (size-1) SCC is a single `VarIndex`.
- Every non-trivial SCC $K_r \in \mathcal{K}$ is a supernode `SccRegion(r)`.

Since $\text{Cond}(G_\cup)$ is guaranteed acyclic, Kahn's algorithm produces a single deterministic outer topological order:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SccRegionId(pub u32);

pub enum ScheduleStep {
    /// A single variable outside every non-trivial SCC (either unconditional skeleton
    /// or inside an orthogonal structural `\match` arm).
    Single(VarIndex),
    /// A non-trivial SCC (or shared sub-SCC) whose internal evaluation order depends
    /// on the active assignment to its local scrutinees.
    SccRegion(SccRegionId),
}

/// Recursive, memoized schedule DAG mirroring `check_and_schedule_scc`.
/// Storing a shared DAG rather than a flat assignment table keeps vertical chains
/// of `n` nested independent direction-flipping widgets `O(n)` instead of `O(2^n)`.
pub enum SccRegionSchedule {
    /// Base case: filtered subgraph is acyclic and has a single static topological order.
    Leaf(Vec<VarIndex>),
    /// Decision node: pick the active arm of `scrutinee` and run its condensation steps
    /// (which may reference shared child `SccRegionId`s).
    Branch {
        scrutinee: ScrutineeKey,
        arms: Vec<(ScrutineeValue, Vec<ScheduleStep>)>,
    },
}

pub struct FactoredSchedule {
    pub steps: Vec<ScheduleStep>,
    pub scc_regions: Vec<SccRegionSchedule>,
}
```

#### Proof of Global Validity for Every Assignment $M$
Consider any active edge $u \to v$ in $G(M)$:
1. **Inter-SCC edge ($u \in C_1, v \in C_2, C_1 \neq C_2$):** Because $u \to v \in E_\cup$, there is an edge $C_1 \to C_2$ in $\text{Cond}(G_\cup)$. Thus $C_1$ completes entirely before $C_2$ begins in `FactoredSchedule::steps`.
2. **Intra-SCC edge ($u, v \in K_r$):** By induction on the recursive decision DAG `SccRegionSchedule`, at every `Branch` on `scrutinee`, following $M(\text{scrutinee})$ orders distinct sub-SCCs according to their filtered condensation DAG and orders edges within each `Leaf` according to its valid topological sort. $\square$

#### Concrete Scaling Impact
| Scenario | Naive Phase 3 (`ResponsiveCompiledDocument`) | Unified Gated Graph + `FactoredSchedule` |
| :--- | :--- | :--- |
| 10 independent `VStack`/`HStack` widgets + 500 buttons | $2^{510}$ full documents (impossible) | **1** outer schedule + **10** tiny 2-arm SCC regions |
| Vertical chain of $n$ nested independent `VStack`/`HStack` swaps | $2^n$ full documents | **1** outer schedule + **$O(n)$** shared `Branch` nodes |
| Document with no structural `\match`es | 1 `CompiledDocument` | 1 flat `ScheduleStep::Single` list (zero overhead) |

---

### 4.2 Active-Arm Gating, Slot Muxing, & Incremental Invalidation

Inside a single unified `CompiledDocument`:

1. **Active Guard Bitmap (`active_guards: Vec<bool>`):**
   - Each interned `GuardId` evaluates to `true` or `false` given the current clamped `(window.width, window.height, window.is_print)` and current `\state` values.
   - Every `VariableNode` and `ExpandedNode` stores its `GuardId` (defaulting to `GuardId::UNCONDITIONAL`).
2. **Evaluation (`src/compiler/eval.rs`):**
   - During initial evaluation and incremental re-evaluation, variables whose `guard` is currently inactive are **skipped**—inactive arms incur **zero** arithmetic evaluation and **zero** HarfBuzz/Parley text shaping.
   - A **Slot Mux** variable evaluates only the branch whose arm is currently active (just like a `match` expression, but wired statically in `VariableGraph`).
3. **Runtime Switching (Button Click or Window Resize):**
   - When a `\state` mutation or `resize_window` flips a match site $S_i$ from arm $a$ to arm $b$:
     1. Update `active_guards` (arm $a$ becomes inactive; arm $b$ becomes active).
     2. Seed the existing incremental invalidation queue (`invalidate_and_reevaluate`) with arm $b$'s root/input variables and $S_i$'s boundary Slot/Relay variables.
     3. Re-evaluate only dirty active variables in `FactoredSchedule` order.
   - **Result:** Hovering or clicking a button that swaps DOM via `\match` is an $O(\text{button size})$ microsecond incremental DAG update—zero re-expansion, zero re-sorting.
4. **Rendering, Hit-Testing, & Pagination (`src/render/`, `src/pdf/`):**
   - Scene building, hit-testing, focus traversal, and pagination simply skip any `ExpandedNode` whose `guard` is inactive.
   - Empty arms `{}` emit zero rendered nodes, zero hit targets, and zero spacing gaps.
5. **Keyed `\state`, Companion, & Focus Preservation (`ComponentKey`):**
   - For each `ComponentKey` shared across mutually exclusive `\match` arms, allocate one canonical **App-State Host** node (e.g., `app_feed`) in the DAG that owns its `\state` variables and companion struct instance. Each branch's layout node reads its state ports from the host (`branch.scroll_y = app_feed.scroll_y`), with inactive branches skipped automatically via `active_guards`.
   - **Default policy (persist-while-hidden):** Consistent with keeping all branch nodes and properties in the unified DAG, `app_feed`'s state and companion persist even while no arm referencing it is currently active. (Configurable per-component persistence/reset-on-unmount policies are tracked in [`roadmap.md`](../../roadmap.md).)

---

## 5. Integration with Phase 4 (Universal Layout `\assert` Verification)

This architecture composes directly with [`src/compiler/verify.rs`](../../src/compiler/verify.rs) without multiplying assertions by unrelated matches:

1. **Per-Assertion Initial Path Constraint:** Each `LayoutAssert` emitted inside a `\match` arm stores its enclosing `GuardId`. When verifying that assertion, `verify_layout_assertions` initializes its viewport domain $D$ and finite state constraints $\sigma$ from that guard (e.g., an assertion inside `Compact => { ... }` is automatically verified *only* over $D_{\text{Compact}} = [W_{\min}, 600\text{px})$ and never falsely tested at desktop widths).
2. **Cone-of-Influence Match Pruning:** Walking upstream edges from `assert_expr` in $G_\cup$ automatically discovers **only** the Slot Muxes and `ScrutineeKey`s that actually lie in the assertion's upstream cone:
   - Unrelated button `\match`es are never in the upstream cone of a body `\Text`'s `min_width` assertion and are completely ignored.
   - Only `\match` scrutinees *upstream* of the assertion are branched alongside finite `\state` variables (consistent with the assertion's initial path constraint).
   - Within each branch assignment, Slot Muxes resolve cleanly to their selected arm's affine `GeomRange` expression, so Phase 4's Level 1 (`geometric`), Level 2 (`critical`), and Level 3 (`sample`) verifiers work unchanged.

---

## 6. Compiler Integration Map

| Module | Changes Required |
| :--- | :--- |
| `src/ast.rs`, `src/parser/`, `src/dom/node.rs` | Add `StructuralMatchNode` / `StructuralMatchArm` to `Item`, `ContentItem`, and `DomNode` (preserving unexpanded arms in Component DOM). |
| `src/compiler/expand/` | Add `MatchSiteId` / `MatchArmId` / `GuardId` tracking on `ExpandedDocument` and `ExpandedNode`; expand each arm once into slot proxies and sibling relay chains; specialize `\Children`-wrapping matches; run local `prev.*` and `children.len` checks. |
| `src/compiler/graph.rs` | Store `guard: GuardId` per `VariableNode` and per edge (or on Slot Mux inputs), plus `MatchSiteInfo` (scrutinee key, arm guard domains/values) on `VariableGraph`. |
| `src/compiler/topo.rs` | Add Tarjan's SCC decomposition on `VariableGraph`, `check_and_schedule_scc` (scrutinee grouping + joint boundary dominance + memoized recursive SCC-splitting), and condensation-DAG `FactoredSchedule` builder. Keep the fast zero-overhead Kahn path when `graph.match_sites.is_empty()`. |
| `src/compiler/eval.rs` | Evaluate `SlotMux` expressions, skip inactive guards during full and incremental evaluation, and follow `FactoredSchedule` (selecting the active local mini-schedule at each `ScheduleStep::SccRegion`). |
| `src/compiler/compiled.rs` | Maintain `active_guards` bitmap; update `resize_window` and state mutation commits to detect flipped match sites, migrate/sync `ComponentKey` state/focus, and incrementally invalidate newly active arms and their slot boundaries. |
| `src/compiler/verify.rs` | Seed each `LayoutAssert` with its `GuardId`'s viewport/state constraints; traverse `SlotMux` upstream edges in cone discovery and branch only on upstream `ScrutineeKey`s. |
| `src/render/scene.rs`, `src/render/viewer.rs`, `src/pdf/lower.rs` | Skip `ExpandedNode`s whose `GuardId` is inactive during rendering, hit-testing, focus traversal, and PDF lowering; display active match branches in the Inspector. |

---

## 7. Diagnostics

When `check_and_schedule_scc` discovers a genuinely satisfiable cycle inside a non-trivial SCC $K_r$, it reports both the cycle chain and the exact minimal witness assignment that triggers it:

```text
Error[E0301]: Cyclic layout dependency in structural \match combination
  --> examples/dashboard.dt:14:9
   |
   = cycle:
       panel_b.width  -> Comp1.height    [dashboard.dt:14:42]  (when state_a == Mode1)
       Comp1.height   -> panel_a.height  [DeepWrapper2.dt:8:5]
       panel_a.height -> Comp3.width     [dashboard.dt:23:31]  (when state_b == Mode1)
       Comp3.width    -> panel_b.width   [DeepWrapper4.dt:8:5]
   = active match conditions:
       state_a = PanelMode.Mode1
       state_b = PanelMode.Mode1
   = note: Other structural \match sites in this document are orthogonal to this cycle.
```

Additional diagnostics:
- `MatchCycleAnalysisBudgetExceeded`: Emitted only if a single tightly-coupled non-trivial SCC exceeds the per-SCC recursive split budget (e.g., 1,024 splits).
- `IncompatibleMatchPortInterface`: Emitted if a `\let`-bound `\match` or sibling `prev.*` access references a port that does not exist (or has mismatched static types) across all arms.
- `UnreachableStructuralMatchArm`: Emitted when an arm's viewport guard intersects to $\emptyset$ with `\Window(min_width, min_height)` and earlier arms (the dead arm is skipped before building $G_\cup$).

---

## 8. Design Decisions

1. **Pure Unified Gated Graph *(Decided)*:**
   - Every structural `\match`—both viewport/page-driven breakpoints and stateful UI toggles—uses the single Unified Gated Graph + `FactoredSchedule`. One code path, zero Cartesian document duplication, and seamless composition when viewport and state matches nest.
2. **Keyed State & Companion Identity (`ComponentKey`) *(Decided: DAG App-State Host Indirection, Persist-While-Hidden)*:**
   - Allocate one canonical **App-State Host** node (e.g., `app_feed`) in the DAG for each `ComponentKey` shared across mutually exclusive `\match` arms, owning that key's `\state` variables and companion struct instance. Each branch's layout node (`ScrollView` in `Compact`, `ScrollView` in `Expanded`) reads its state ports directly from the host (`branch.scroll_y = app_feed.scroll_y`), with inactive branches skipped automatically via `active_guards`.
   - Enforce at compile time that no two *simultaneously active* (guard-compatible) nodes map to the same state host.
   - Default to **persist-while-hidden** (matching the unified-graph model where all branch nodes and app-logic state coexist persistently); optional component-level persistence/reset-on-unmount configuration is tracked in [`roadmap.md`](../../roadmap.md).
3. **Incremental Invalidation Across `ScheduleStep::SccRegion` *(Decided: Recursive `dirty_mask` Walk)*:**
   - Extend `invalidate_and_reevaluate` with a simple recursive walk over `FactoredSchedule` using the existing `dirty_mask: Vec<bool>` and `active_guards` bitmap (no dynamic rank bookkeeping).
   - Priority-queue / `(outer_step_idx, local_rank)` invalidation is recorded in [`roadmap.md`](../../roadmap.md) as a future optimization if profiling on very large graphs ever warrants it.
4. **Structural `\match` Arm Commas *(Decided: Optional for Now)*:**
   - Allow optional commas between `\match` arms for ergonomics with multi-line components and `{ ... }` blocks, with care around the one guard-`\match` edge case where a bare `\Element` (no `(...)` and no `{ ... }`) is followed by a parenthesized guard `(...) => ...` (require `,` or `{}` in that disambiguation, or revisit uniform comma/semicolon rules later).
