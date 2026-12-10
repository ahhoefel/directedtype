# DirectedType Language Reference (`.dt`)

DirectedType (`.dt`) is a declarative UI and typography layout language. Rather than executing complicated multi-pass layout algorithms (such as CSS Flexbox or Grid), a DirectedType document compiles into a **Directed Acyclic Graph (DAG)** of mathematical equations that is solved in a single pass.

---

## Table of Contents

1. [Core Concepts & Execution Model](#1-core-concepts--execution-model)
2. [Syntax, Types & Operators](#2-syntax-types--operators)
3. [Scopes & Implicit Variables Reference](#3-scopes--implicit-variables-reference)
4. [Implicit & Built-in Functions Reference](#4-implicit--built-in-functions-reference)
5. [Native Primitives Reference](#5-native-primitives-reference)
   - [`\Window` & Ambient `window`](#51-window--ambient-window)
   - [`\Text` (Typography & Inline Spans)](#52-text-typography--inline-spans)
   - [`\Font` (First-Class Font & Metric Node)](#53-font-first-class-font--metric-node)
   - [`\Rect` (Painted Rectangle)](#54-rect-painted-rectangle)
   - [`\Clip` & `\Box` (Hardware Clipping & Scroll Layers)](#55-clip--box-hardware-clipping--scroll-layers)
   - [`\Anchor` & `\AnchorScope` (Internal Navigation)](#56-anchor--anchorscope-internal-navigation)
6. [Components, Overloading & Directives](#6-components-overloading--directives)
   - [Module Imports (`\use`)](#61-module-imports-use)
   - [Enumerations (`\Enum`)](#62-enumerations-enum)
   - [Component Declarations (`\Component`)](#63-component-declarations-component)
   - [Constructor Overloading](#64-constructor-overloading)
   - [Lexical Bindings (`\let`) vs. Exported Aliases (`\alias`)](#65-lexical-bindings-let-vs-exported-aliases-alias)
   - [Ambient Child Defaults (`\Children`)](#66-ambient-child-defaults-children)
   - [Environmental Scoping (`\env`)](#67-environmental-scoping-env)
   - [Assertions (`\assert`)](#68-assertions-assert)
   - [Reactive State (`\state`), Keys & Events](#69-reactive-state-state-keys--events)

---

## 1. Core Concepts & Execution Model

### Every Property an Equation
Every element in a DirectedType file (`.dt`) is a node in the document tree, and every property on a node (`x`, `y`, `width`, `height`, `color`, custom parameters, etc.) is a symbolic expression in terms of other properties and values.

```dt
\let header = \Text(x: 24px, y: 20px, size: 28px) { "Chapter 1" };
\Text(x: header.left, y: header.bottom + 12px, size: 16px) {
    "Layout is expressed directly as relationships between properties."
}
```

### Single-Pass Evaluation
1. **Expansion**: Component macros (`\Component`) are expanded into a hierarchy of nodes, and lexical/environmental references (`parent`, `prev`, `self`, `children`, `env`) are rewritten into canonical node-property identifiers (`VarId(NodeId, "property")`).
2. **Dependency Graph & Cycle Detection**: The compiler builds a directed dependency graph across all node ports. If any circular dependency exists (e.g., a parent's `width` depends on `children.width` while a child's `width` simultaneously reads `parent.width`), compilation fails immediately with a cycle diagnostic.
3. **Topological Sort**: All port equations are evaluated in topological order in a single linear pass. When reactive state (`\state`) or `window` dimensions change at runtime, only downstream dependent ports are re-evaluated.

### Coordinate System & Painter's Order
* **Origin**: Top-left `(x: 0, y: 0)`, with `x` increasing to the right and `y` increasing downward, measured in logical pixels.
* **Spatial Box Ports**: Every spatial node exposes `x`, `y`, `width`, and `height`, along with four spatial edge aliases:
  * `left = x`
  * `top = y`
  * `right = x + width`
  * `bottom = y + height`
* **Rendering Order**: Paint primitives (`\Rect`, `\Text`) are rendered using the **Painter's Algorithm**, sorted primarily by their `z` port (ascending, default `0`) and secondarily by their declaration order in the document.

---

## 2. Syntax, Types & Operators

### Comments
```dt
// Single-line comment
/* Multi-line
   block comment */
```

### Data Types & Literals

Every property, parameter, and local binding in DirectedType has a single static type known at compile time:

| Type | Description | Literal / Expression Examples |
| :--- | :--- | :--- |
| `Distance` | Spatial length or coordinate with unit (`px`, `pt`, `em`), or unitless `0` | `0`, `24px`, `12pt`, `1.5em`, `-8px` |
| `Float` | 64-bit IEEE 754 unitless floating-point scalar (`Integer` coerces to `Float`) | `0.0`, `3.14159`, `-0.5`, `42` |
| `Integer` | Signed integer scalar (e.g. counts, `z` index, font `weight`) | `0`, `42`, `400`, `-1` |
| `String` | UTF-8 text string | `"Hello"`, `"Inter"` |
| `Boolean` (or `Bool`) | Logical truth value | `true`, `false` |
| `Color` | Hex color literal (`#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`) or color function | `#1e293b`, `#3b82f680`, `rgba(59, 130, 246, 0.5)` |
| `Enum` | Strongly-typed variant of a declared `\Enum` | `Align.Center`, `TextStart.Capital`, `TextEnd.Baseline` |
| `Handler` | Event handler callback reference (or `unset`) | `act`, `self.pointer_down`, `unset` |
| `ViewPort` | Reference to a scrollable viewport container (`window` or `\ScrollView`) | `window`, `scroll_view` |
| `Node` (or Component type) | Reference to an instantiated DOM node (e.g. `Font`, `Clip`, `Box`, `CardStyle`) | `header`, `parent`, `prev`, `self`, `window` |

#### Dimensional Analysis for `Distance`, `Float`, and `Integer`
* **Addition & Subtraction (`+`, `-`)**: `Distance ± Distance -> Distance`. Adding or subtracting a `Distance` and a unitless `Float`/`Integer` is a compile-time type error (except literal `0`, which is polymorphic with `Distance`).
* **Scaling & Ratios (`*`, `/`)**:
  * `Distance * Float -> Distance` and `Float * Distance -> Distance` (with `Integer` coercing to `Float`).
  * `Distance / Float -> Distance`.
  * `Distance / Distance -> Float` (ratio of two lengths produces a unitless `Float`).
  * `Distance * Distance` is rejected as a compile-time dimensional error.

### Strict Compile-Time Typing & `:` vs. `=` Syntax

DirectedType enforces a uniform convention across the language:
* **`:` (Colon)** is used strictly for **type annotations** (`name: Type`) and **passing port arguments** at element instantiation sites (`\Rect(x: 10px, y: 20px)` or `\Children(x: left)`).
* **`=` (Equals)** is used strictly for **default values and value assignments** (`= expr`).

| Construct | Syntax | Type Annotation Rule |
| :--- | :--- | :--- |
| `\Component` parameter | `name: Type` or `name: Type = expr` | **Required** (`: Type` must always be written) |
| `\Component` env parameter | `env name: Type` or `env name: Type = expr` | **Required** (written with bare `env`, no backslash) |
| `\state` declaration | `\state name: Type = expr;` | **Required** (`: Type` and `= expr` are both required) |
| `\let` declaration | `\let name: Type = expr;` or `\let name = expr;` | **Optional** (if omitted, statically inferred from `expr`) |
| `\alias` declaration | `\alias name: Type = expr;` or `\alias name = expr;` | **Optional** (if omitted, statically inferred from `expr`) |
| `\env` statement | `\env name: Type = expr;` or `\env name = expr;` | **Optional** (if omitted, statically inferred from `expr`) |
| Element / `\Children` port | `port: expr` | Checked against the target component or primitive port's static type |

### Operators (Highest to Lowest Precedence)

| Precedence | Operator(s) | Description | Associativity |
| :---: | :--- | :--- | :---: |
| 1 | `( expr )` | Grouping parentheses | — |
| 2 | `target.port`, `target.method(...)` | Port member access, enum variant access, method call | Left-to-right |
| 3 | `-expr`, `!expr` | Unary negation (`Distance`, `Float`, `Integer`), logical NOT (`Boolean`) | Right-to-left |
| 4 | `*`, `/`, `%` | Multiplication, division, remainder (`0.0` on divide-by-zero) | Left-to-right |
| 5 | `+`, `-` | Addition (or string concatenation if either operand is `String`), subtraction | Left-to-right |
| 6 | `<`, `<=`, `>`, `>=` | Numeric/distance relational comparisons (yields `Boolean`) | Left-to-right |
| 7 | `==`, `!=` | Equality and inequality across matching types | Left-to-right |
| 8 | `&&` | Logical AND | Left-to-right |
| 9 | `\|\|` | Logical OR | Left-to-right |
| 10 | `cond ? then_expr : else_expr` | Conditional ternary expression | Right-to-left |

> [!TIP]
> **Compile-Time Ternary Specialization**: When a ternary condition `cond` can be statically resolved during expansion (for example, `prev ? prev.bottom + gap : y`, or checking a component parameter like `align == Align.Center`), the compiler prunes the dead branch before building the dependency graph. This prevents unused branches from introducing false dependency cycles.

---

## 3. Scopes & Implicit Variables Reference

Understanding which implicit variables are in scope at each point in a `.dt` file is essential. DirectedType has **four distinct scopes**:

1. **Top-Level Document Scope**: Outside any `\Component`, at the root of a `.dt` file.
2. **Component Body Scope**: Inside `\Component Name(...) { ... }`.
3. **Ambient `\Children` Scope**: Inside a `\Children(...)` directive within a `\Component`.
4. **Element Instance Scope**: Inside the port list `\Elem(port: expr, ...)` or body of an instantiated element.

### 3.1 Summary of Implicit Variables by Scope

| Variable / Keyword | Top-Level Document | `\Component` Signature & Directives (`\let`, `\alias`, `\env`, `\assert`) | `\Children(...)` Directive | Internal Elements in `\Component` | Caller Element Instance `\Elem(...)` | Description |
| :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| `window` | Yes | Yes | Yes | Yes | Yes | The root viewport container node (`NodeId::WINDOW`). |
| `parent` | Resolves to `window` | Enclosing caller parent | Immediate parent of `\Children` (the component or nested `\Bar` wrapping `\Children`) | Immediate parent of the element (the component, nested `\Bar`, or enclosing element whose port holds an inline value node) | Immediate parent container (in both `\Elem(...)` ports and direct directives inside `\Elem { ... }`) | The enclosing parent container in the expanded hierarchy. Supports chaining (`parent.parent.x`). |
| `self.<port>` | **Error** | Shadowed port only | **Each child** receiving the default (ports like `self.width`, or `on_*` methods like `self.act`) | The element itself (ports like `self.x`, `self.width`, or `on_*` methods like `self.act`) | The element itself (in both `\Elem(...)` ports and direct directives inside `\Elem { ... }`) | Refers to the current node. In element literals and `\Children(...)`, always accesses the target node's own ports/methods; in `\Component` directives, only permitted to uncover a port shadowed by `\let` or `\env`. |
| `prev` | Previous top-level sibling | — | **Previous sibling** of each child | Previous sibling in component body | Previous sibling in the same block | Refers to the immediately preceding sibling node (or `None` for the first child). |
| `children` | — | Direct children passed by caller | Direct children passed by caller | — | Direct children inside `{ ... }` | Collection pseudo-variable used in aggregates (`sum(children.height)`) and `children.len`. |
| `children.len` | `0` | Number of caller children | Number of caller children | Number of element's children | Number of direct children | Compile-time `Integer` literal equal to the count of direct children. |
| `<param_name>` | — | Component parameter / port | Component parameter / port | Component parameter / port | — | Unqualified parameter and port names (`x`, `y`, `width`, `height`, `left`, `top`, `right`, `bottom`, `clip`, etc.) resolve directly on the enclosing `\Component`. |
| `<let_name>` | Top-level `\let` / `\state` | Component `\let` / `\alias` / `\state`, then top-level `\let` / `\state` | Component `\let` / `\alias` / `\state`, then top-level `\let` / `\state` | Component `\let` / `\alias` / `\state`, then top-level `\let` / `\state` | Enclosing lexical `\let` / `\state` bindings | Lexical variable, reactive state, or named node in scope. Component bodies never inherit a caller component's private locals. |
| `env.<name>` | Top-level `\env` | Bound `\env` in scope | Bound `\env` in scope | Bound `\env` in scope | Bound `\env` in scope | Accesses an environmental variable down the call tree. |

### 3.2 Identifier Resolution & `self` Rules

When you write an unqualified identifier `foo` in an expression, the compiler resolves it in the following strict lexical order without ever implicitly falling back to `parent.foo`, `window.foo`, or a caller component's private locals:

1. **Reserved Keywords**: `window`, `parent`, `self`, `prev`, `children`, `env` (and `true` / `false` / `unset`).
2. **Local Scope (`\let`, `\alias`, `\state`, `\env`)**: Any local binding declared in the current component or block (shadowing component parameters and top-level bindings).
3. **Enclosing Component Ports & Synthesized Boundaries**: Inside a `\Component` (including signature defaults, `\let`, `\alias`, `\env`, `\assert`, `\Children`, and internal elements), any declared parameter or synthesized port (`left`, `top`, `right`, `bottom`, `clip`) of that component.
4. **Top-Level Document / Module Scope (`\let`, `\state`)**: Top-level definitions declared at document root or imported via `\use` (shared constants, style tokens, `\Expr` helpers). Component bodies are hermetically isolated from caller-component locals: instantiating `\Inner` inside `\Outer` never exposes `\Outer`'s private `\let`s or parameters to `\Inner`'s body or parameter defaults (though `\Outer`'s locals remain in scope for `\Inner(...)`'s call-site arguments and `{ ... }` children).
5. **Enclosing Component Method (in `on_*` event ports only)**: In an `on_*` callback port (such as `on_click: act`), an unqualified identifier that does not match a local variable, port, or top-level binding resolves to the enclosing component's companion method (`Outer.act`).

#### Unified `self` and `parent` Rules
For **any node `X`** — whether a `\Component X(...) { ... }` definition or an element/value literal `\X(...) { ... }` (including `\Font`, `\Clip`, `\Box`, `\Rect`, `\Text`, or any custom component):
* In `X`'s port list and direct body directives (`\let`, `\alias`, `\env`, `\assert`, `\match`), **`self`** refers to `X` and **`parent`** refers to `X`'s parent (with `parent` resolving to `window` at top level).
* In any nested literal `\Y(...)` — whether inside `X`'s `{ ... }` body or inside `X`'s port list (such as `\Text(font: \Font(...))`) — the exact same rule applies to `Y`: **`self`** is `\Y` and **`parent`** is `X`. (Element ports never pollute lexical scope, so bare identifiers inside `\Y(...)` still resolve in the enclosing lexical scope.)

Because component parameters and companion methods already resolve as bare identifiers at `\Component` directive/signature level, `self.<member>` follows two clean rules:
1. **Inside any element/value literal `\X(...)` (port list or direct `{ ... }` directives) or inside `\Children(...)`**: the target node's own ports are not in bare lexical scope, so `self.<member>` is **always allowed** — for ports (`\Bar(x: 50px, y: self.x)`, `\Text(x: (parent.width - self.width) / 2)`, `\Children(x: (width - self.width) / 2)`), for direct body directives (`\Foo(x: 10px) { \let a = parent.x; \let b = self.x; ... }`), and for companion methods (`\Bar(on_click: self.act)` binds to `Bar.act`, whereas bare `on_click: act` binds to the enclosing component's `act`).
2. **At `\Component` signature or directive level (`\let`, `\alias`, `\env`, `\assert`)**: `self.<member>` is **only allowed when `<member>` is shadowed** by a local `\let` or `\env` (e.g., `\env color = self.color;` or `\let on_click: Handler = disabled ? click : self.on_click;`). Using `self.<member>` when `<member>` is not shadowed (including in signature defaults like `on_click: Handler = self.click`) is a compile error; write `<member>` directly instead. Outside any component or element literal, `self.<member>` is always a compile error.

### 3.3 The `prev` Sibling Recurrence Pattern

Because layout is a static DAG rather than an imperative loop, sequential flow layouts (like vertical or horizontal stacks) use the `prev` keyword inside a ternary expression:

```dt
\Children(
    x: left,
    y: prev ? prev.bottom + gap : top
)
```
* For the **first child** (`index == 0`), `prev` does not exist, so `prev ? ... : ...` statically expands to the `else` branch (`top`).
* For **subsequent children** (`index > 0`), `prev` resolves to the `NodeId` of child `index - 1`, so the expression expands to `child_{i-1}.bottom + gap`.

### 3.4 Spatial Ports & Automatic Boundary Aliases

Native spatial primitives (`\Rect`, `\Text`, `\Circle`, `\Box`, `\Clip`, `\Anchor`, `\AnchorScope`) expose `x`, `y`, `width`, `height`, `z`, `clip`, and the boundary aliases `left`, `top`, `right`, and `bottom` (whereas `\Font` is a non-spatial typographic resource node).

Custom `\Component` definitions do **not** automatically receive `x`, `y`, `width`, `height`, or `z` ports unless declared as parameters or `\alias` bindings—allowing pure data/style structs (such as `\CardStyle` or `\ButtonStyle`) to remain free of spatial ports. When a component **does** declare spatial input ports (and does not already define a matching `\alias`), the compiler automatically synthesizes the corresponding boundary alias ports:

| Synthesized Port | Type | Default Equation | Condition for Synthesis on `\Component` |
| :--- | :--- | :--- | :--- |
| `left` | `Distance` | `x` | `x` is present and `left` is not already defined. |
| `top` | `Distance` | `y` | `y` is present and `top` is not already defined. |
| `right` | `Distance` | `x + width` (or `left + width`) | (`x` or `left`) and `width` are present, and `right` is not already defined. |
| `bottom` | `Distance` | `y + height` (or `top + height`) | (`y` or `top`) and `height` are present, and `bottom` is not already defined. |
| `clip` | `Node` (`\Clip`) | `env.clip` or `parent.clip` or `window.clip` | Present on all spatial primitives and components for hardware clip propagation. |

---

## 4. Implicit & Built-in Functions Reference

DirectedType provides built-in functions and methods that can be called inside any port equation or `\let` / `\alias` expression without importing any module.

### 4.1 Child Collection Aggregate Functions & `children.len`

Inside a container or `\Component`, `children.<port>` expands to the list of `<port>` values across all direct child nodes, and `children.len` evaluates to the integer count of direct children.

| Expression / Function | Return Type | Empty Children (`0` children) | Description |
| :--- | :--- | :--- | :--- |
| `children.len` | `Integer` | `0` | Compile-time count of direct children passed to the component or element. |
| `sum(children.<port>)` | `Distance` / `Float` / `Integer` | `0` | Sums the specified numeric/distance port across all direct children. |
| `max(children.<port>)` | `Distance` / `Float` / `Integer` | `0` | Returns the maximum value of `<port>` across all direct children. |
| `min(children.<port>)` | `Distance` / `Float` / `Integer` | `0` | Returns the minimum value of `<port>` across all direct children. |
| `only(children.<port>)` | Same as `<port>` | **Compile/Eval Error** | Asserts that the node has **exactly 1 child** and returns that single child's `<port>`. Fails if `children.len != 1`. |

> [!NOTE]
> `sum(...)`, `max(...)`, and `min(...)` can also be called with arbitrary comma-separated scalar arguments—or a mix of scalars and `children.<port>`:
> ```dt
> \alias width = max(min_width, max(children.width) + 2 * padding);
> ```

### 4.2 Scalar Math Functions

| Function Signature | Return Type | Description |
| :--- | :--- | :--- |
| `min(a, b, ...)` | `Distance` / `Float` / `Integer` | Returns the smallest of one or more matching numeric/distance arguments. |
| `max(a, b, ...)` | `Distance` / `Float` / `Integer` | Returns the largest of one or more matching numeric/distance arguments. |
| `sum(a, b, ...)` | `Distance` / `Float` / `Integer` | Returns the sum of all matching numeric/distance arguments. |
| `clamp(val, min_val, max_val)` | `Distance` / `Float` / `Integer` | Clamps `val` to the inclusive range `[min_val, max_val]`. |
| `round(val)` | `Integer` | Rounds a unitless `Float`/`Integer` to the nearest integer (`f64::round`). |
| `floor(val)` | `Integer` | Rounds a unitless `Float`/`Integer` down toward $-\infty$ (`f64::floor`). |
| `ceil(val)` | `Integer` | Rounds a unitless `Float`/`Integer` up toward $+\infty$ (`f64::ceil`). |
| `abs(val)` | `Distance` / `Float` / `Integer` | Returns the absolute value $\|val\|$ (`f64::abs`). |

### 4.3 Number Formatting Functions & Methods

Formatting helpers convert numbers (`Float`, `Integer`, or `Distance`) into formatted `String` values for dynamic labels (e.g., slider readouts or metrics) and can be invoked either as **methods** or as **standalone functions**:

| Method Call | Function Call | Return Type | Description |
| :--- | :--- | :--- | :--- |
| `val.to_fixed(decimals)` | `to_fixed(val, decimals)` | `String` | Formats `val` with fixed decimal places (`0`–`20`), e.g. `(3.14159).to_fixed(2)` $\rightarrow$ `"3.14"`. |
| `val.to_precision(sig_figs)` | `to_precision(val, sig_figs)` | `String` | Formats `val` to `sig_figs` (`1`–`21`) significant digits, e.g. `(123.456).to_precision(4)` $\rightarrow$ `"123.5"`. |

### 4.4 Color Constructor Functions

| Function Signature | Return Type | Parameter Ranges | Description |
| :--- | :--- | :--- | :--- |
| `rgb(r, g, b)` | `Color` | `r, g, b`: `0`–`255` | Constructs an opaque RGB color. |
| `rgba(r, g, b, a)` | `Color` | `r, g, b`: `0`–`255`, `a`: `0.0`–`1.0` | Constructs an RGBA color with alpha transparency. |
| `hsl(h, s, l)` | `Color` | `h`: `0`–`360`, `s, l`: `0`–`100` (or `0.0`–`1.0`) | Constructs an opaque HSL color. |
| `hsla(h, s, l, a)` | `Color` | `h`: `0`–`360`, `s, l`: `0`–`100` (or `0.0`–`1.0`), `a`: `0.0`–`1.0` | Constructs an HSLA color with alpha transparency. |

### 4.5 Typography & Font Measurement Functions

While `\Text` and `\Font` nodes automatically wire these functions into their default port equations, you can also call them directly in custom layout calculations:

| Function Signature | Return Type | Description |
| :--- | :--- | :--- |
| `text_width(text, size, weight, family)` | `Distance` | Measures the single-line unwrapped advance width of `text` shaped with Parley. |
| `text_height(text, size, weight, family, max_width, ends_at, start_at, line_height)` | `Distance` | Measures the multi-line wrapped height of `text` constrained to `max_width`, cropped at `start_at` (`TextStart`) and `ends_at` (`TextEnd`). Pass `0` for `line_height` to use the font's natural line height. |
| `text_baseline_offset(size, weight, family, start_at)` | `Distance` | Distance from the top of the text box (`y`, determined by `start_at`) to the first typographic baseline. |
| `font_cap_height(size, weight, family)` | `Distance` | Exact height of capital flat-topped letters (e.g. `'H'`) for the font. |
| `font_x_height(size, weight, family)` | `Distance` | Exact height of lowercase `'x'` for the font. |
| `font_ascent(size, weight, family)` | `Distance` | Font ascender metric above the baseline. |
| `font_descent(size, weight, family)` | `Distance` | Font descender metric below the baseline (positive distance). |
| `font_line_height(size, weight, family)` | `Distance` | Default single-line height (`ascent + descent + leading`). |

### 4.6 Scope Path Methods

| Method Signature | Return Type | Description |
| :--- | :--- | :--- |
| `path.append(segment)` | `String` | Appends a relative anchor scope path segment to an existing scope path string (joining with `"/"`). |

---

## 5. Native Primitives Reference

Native primitives are built directly into the DirectedType compiler and renderer. Unlike user components defined with `\Component`, primitives are the leaf building blocks of the scene graph.

---

### 5.1 `\Window` & Ambient `window`

Every `.dt` document has an implicit root viewport node named `window`. You can optionally configure window-level metadata and scrollbars at the top level of a document using `\Window(...)`:

```dt
\Window(
    title: "Typography Specimen",
    vscroll: true,
    hscroll: false
)
```

#### Ports on `window`

| Port | Kind | Type | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `window.x` / `window.left` | Output | `Distance` | `0` | Always `0`. |
| `window.y` / `window.top` | Output | `Distance` | `0` | Always `0`. |
| `window.width` | Output | `Distance` | Viewport width | Current logical width of the document viewport (updates live on window or inspector resize). |
| `window.height` | Output | `Distance` | Viewport height | Current logical height of the document viewport. |
| `window.right` | Output | `Distance` | `window.width` | Right edge of the viewport. |
| `window.bottom` | Output | `Distance` | `window.height` | Bottom edge of the viewport. |
| `window.title` | Input (`\Window`) | `String` | `""` | Native OS window title. |
| `window.vscroll` | Input (`\Window`) | `Boolean` | `true` | Enables or disables root vertical scrolling and scrollbar. |
| `window.hscroll` | Input (`\Window`) | `Boolean` | `true` | Enables or disables root horizontal scrolling and scrollbar. |
| `window.clip` | Output | `Node` | `NodeId::WINDOW` | Root unclipped viewport clip reference. |

---

### 5.2 `\Text` (Typography & Inline Spans)

`\Text` shapes, wraps, and renders OpenType text using Parley and Vello. It provides first-class typographic box trimming (`start_at` and `ends_at`) and baseline-grid alignment (`baseline`).

```dt
\let body_font = \Font(family: "Georgia", size: 18px, weight: 400, line_height: 27px, color: #1e293b);

\Text(
    x: 40px,
    y: 60px,
    width: 480px,
    font: body_font,
    text_bounds: \TextBounds(start_at: TextStart.Capital, end_at: TextEnd.Baseline)
) {
    "Typography is the craft of endowing human language with a durable visual form."
}
```

#### Input & Output Ports on `\Text`

| Port | Kind | Type | Default Equation / Value | Description |
| :--- | :--- | :--- | :--- | :--- |
| `x` | Required Input | `Distance` | `parent.left` (if provided via `\Children`) | Left coordinate of the text box. |
| `y` | Input / Computed | `Distance` | `baseline - text_baseline_offset(...)` (if `baseline` is set) | Top coordinate of the text box. Either `y` or `baseline` must be provided. |
| `baseline` | Input / Computed | `Distance` | `y + text_baseline_offset(font.size, font.weight, font.family, ...)` | Y-coordinate of the **first line's typographic baseline**. Supplying `baseline` instead of `y` positions the text by its baseline! |
| `font` | Required Input (or via `\env font`) | `Font` | Ambient `\env font` (or parent `\Text.font` for inline spans) | Reference to a `\Font` node specifying `size`, `weight`, `family`, `line_height`, `italic`, `letter_spacing`, and `color`. |
| `width` | Optional Input / Computed | `Distance` | `text_width(text, font.size, font.weight, font.family)` | If omitted, shrink-wraps to single-line advance width. If provided, wraps lines to `width`. |
| `height` | Optional Input / Computed | `Distance` | `text_height(text, font.size, font.weight, font.family, width, ...)` | Automatically computed from wrapped line count and vertical trim settings (`text_bounds`). |
| `underline` | Optional Input | `Boolean` | `false` | Draws an underline across the text run. |
| `paragraph_style` | `env` Input | `ParagraphStyle` | `\ParagraphStyle()` | Controls paragraph alignment (`align`) and first-line indentation (`indent`); resolved via lexical `\env paragraph_style` or explicit port. |
| `text_bounds` | `env` Input | `TextBounds` | `\TextBounds(start_at: TextStart.Capital, end_at: TextEnd.Baseline)` | Controls vertical metric trimming (`start_at` and `end_at`) of the text bounding box; resolved via lexical `\env text_bounds` or explicit port. |

#### Vertical Metric Trimming (`\TextBounds`, `TextStart`, and `TextEnd`)

By default, `\Text` boxes in DirectedType are tightly trimmed to the **cap height** at the top and the **baseline** at the bottom (`\TextBounds(start_at: TextStart.Capital, end_at: TextEnd.Baseline)`), eliminating the arbitrary half-leading whitespace that plagues CSS typography.

You can override vertical metric trimming for an entire subtree using `\env text_bounds = \TextBounds(...)`, or per-node via `text_bounds: \TextBounds(...)`:

* **`TextStart` Enum** (controls where `y` / `top` sits on the first line via `start_at`):
  * `TextStart.Capital` *(default)*: `top` aligns with the flat top of capital letters (`cap_height`).
  * `TextStart.Ascender`: `top` aligns with the font's ascender line (`ascent`).
  * `TextStart.EmTop`: `top` aligns with the top of the em-square.
  * `TextStart.GapTop`: `top` includes the upper half of the line gap.
* **`TextEnd` Enum** (controls where `bottom` sits on the last line via `end_at`):
  * `TextEnd.Baseline` *(default)*: `bottom` aligns with the last line's typographic baseline.
  * `TextEnd.Descender`: `bottom` includes the last line's descender depth (`descent`).
  * `TextEnd.EmBottom`: `bottom` aligns with the bottom of the em-square.
  * `TextEnd.GapBottom`: `bottom` includes the lower half of the line gap.

#### Inline Rich Text Spans & Expression Interpolation (`\( ... )`)
A `\Text` block mixes prose, inline `\Span` / `\InlineBox` elements (such as `\Bold`, `\Italic`, `\Link`), and dynamic expression interpolations `\( expr )` inside its `{ ... }` content slot:

```dt
\Text(x: 20px, y: 20px, width: 400px, font: \Font(size: 16px)) {
    Read the \Link(url: "#/guide/intro") { Introduction } on page \Bold { \(target.page) }
    for Section \(parent.section.number): \(parent.section.title).
}
```

Inline interpolations `\( expr )`:
* Are supported inside `{ ... }` content slots (not inside `"..."` string literals).
* Accept printable scalar types (`String`, `Integer`, `Float`, `Boolean`) and reject dimensional or non-scalar types (`Distance`, `Area`, `Duration`, `Color`, `Enum`, `Path`, `Node`, etc.) at compile time—convert dimensional values first with `.to_px()`, `.to_pt()`, `.to_seconds()`, or `.to_fixed(...)`.
* Evaluate in the enclosing `{ ... }` body's scope (matching `\let` inside `{ ... }`: `self` is the enclosing element and `parent` is its parent).
* Stay fully reactive in the layout DAG (updating `text_width`, `text_height`, inline span ranges, and `\PagedFlow` forward `.page` references automatically).

Inline `\Span` children inherit `font` from their parent `\Text` node and are shaped as continuous inline glyph runs by Parley. Nested `\Text` inside `\Text` is not permitted; use `\Span` for inline styling and `\( ... )` for dynamic values.

---

### 5.3 `\Font` (First-Class Font & Metric Node)

`\Font` is a non-rendering node that encapsulates font selection and exposes exact OpenType typographic metrics as reactive ports in the DAG.

```dt
\let heading_font = \Font(
    family: "Helvetica",
    size: 32px,
    weight: 700,
    line_height: 40px
);

// Use font metrics directly in layout equations!
\Rect(
    x: 20px,
    y: 20px,
    width: 6px,
    height: heading_font.cap_height,
    color: #3b82f6
)
\Text(x: 34px, y: 20px, font: heading_font) { "Aligned to Cap Height" }
```

#### Ports on `\Font`

| Port | Kind | Type | Default Equation / Value | Description |
| :--- | :--- | :--- | :--- | :--- |
| `size` | **Required Input** | `Distance` | — | Font size in logical pixels (`px`, `pt`, or `em`). |
| `weight` | Optional Input | `Integer` | `400` | Font weight (`100`–`900`). |
| `family` | Optional Input | `String` | `""` | Font family name. |
| `color` | Optional Input | `Color` | `#000000` | Fill color of the rendered glyphs. |
| `italic` | Optional Input | `Boolean` | `false` | Enables italic posture when `true`. |
| `small_caps` | Optional Input | `Boolean` | `false` | Enables small capitals (OpenType `smcp` when supported by the resolved font, or automatic uppercase+scaled synthesis otherwise while preserving lowercase PDF text extraction). |
| `line_height` | Optional Input / Output | `Distance` | `font_line_height(size, weight, family)` | Explicit line height if authored, or natural font line height. |
| `cap_height` | Output | `Distance` | `font_cap_height(size, weight, family)` | Capital letter height above baseline. |
| `x_height` | Output | `Distance` | `font_x_height(size, weight, family)` | Lowercase `'x'` height above baseline. |
| `ascent` | Output | `Distance` | `font_ascent(size, weight, family)` | Ascender metric above baseline. |
| `descent` | Output | `Distance` | `font_descent(size, weight, family)` | Descender metric below baseline. |

#### Paragraph Styling (`\ParagraphStyle`)

`\ParagraphStyle` configures paragraph-level alignment and first-line indentation for `\Text` (both explicit `\Text { ... }` elements and bare-text paragraphs synthesized inside block containers). Pass it directly via `paragraph_style:` on `\Text` or scope it lexically via `\env paragraph_style`:

```dt
\use "components/Align.dt"
\env paragraph_style = \ParagraphStyle(indent: 1em, align: Align.Justify);
```

| Port | Kind | Type | Default Value | Description |
| :--- | :--- | :--- | :--- | :--- |
| `paragraph_style` | Optional Input | `ParagraphStyle` | — | Optional base `ParagraphStyle` node from which omitted `align` and `indent` ports inherit. |
| `align` | Optional Input | `Align` | `Align.Left` | Paragraph horizontal alignment (`Left`, `Center`, `Right`, `Justify`, `JustifyAll`). |
| `indent` | Optional Input | `Distance` | `0px` | First-line indentation applied to line 0 of the paragraph. |

---

### 5.4 `\Rect` (Painted Rectangle)

`\Rect` renders a filled and/or stroked rectangle (with optional rounded corners).

```dt
\Rect(
    x: 20px,
    y: 20px,
    width: 240px,
    height: 120px,
    color: #f8fafc,
    radius: 8px,
    border_width: 1px,
    border_color: #cbd5e1
)
```

#### Ports on `\Rect`

| Port | Kind | Type | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `x` | **Required Input** | `Distance` | — | Left coordinate. |
| `y` | **Required Input** | `Distance` | — | Top coordinate. |
| `width` | **Required Input** | `Distance` | — | Width of the rectangle. |
| `height` | **Required Input** | `Distance` | — | Height of the rectangle. |
| `color` | **Required Input** | `Color` | — | Fill color (use `#00000000` for transparent fill). |
| `radius` | Optional Input | `Distance` | `0` | Corner rounding radius in logical pixels. |
| `border_width` | Optional Input | `Distance` | `0` | Border stroke thickness in logical pixels. |
| `border_color` | Optional Input | `Color` | `#000000` | Border stroke color. |
| `z` | Optional Input | `Integer` | `0` | Stacking order. |
| `clip` | Optional Input | `Node` | Inherited `clip` | Clipping node reference. |

---

### 5.5 `\Clip` & `\Box` (Hardware Clipping & Scroll Layers)

`\Clip` defines a GPU clipping layer (rectangular or rounded-rectangle) and an optional hardware scroll translation `(scroll_x, scroll_y)`.

> [!IMPORTANT]
> Because `scroll_x` and `scroll_y` live on the `\Clip` node rather than in the `x`/`y` equations of child nodes, scrolling a `\ScrollView` translates the cached Vello sub-scene directly on the GPU without re-evaluating child layout equations or re-shaping text!

```dt
\let viewport_clip = \Clip(
    up: parent.clip,
    box: \Box(x: x, y: y, width: width, height: height, radius: 8px),
    scroll_x: 0,
    scroll_y: scroll_y
);
```

#### Ports on `\Clip`

| Port | Kind | Type | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `box` | **Required Input** | `Node` (e.g. `\Box`) | — | Node whose `x`, `y`, `width`, `height`, and optional `radius` define the clip boundary. |
| `up` | Optional Input | `Node` (`\Clip`) | `env.clip` or `parent.clip` or `window.clip` | Parent clip layer in the clip hierarchy, enabling nested scroll views and clips. |
| `scroll_x` | Optional Input | `Distance` | `0` | Horizontal scroll offset applied to all nodes referencing this clip. |
| `scroll_y` | Optional Input | `Distance` | `0` | Vertical scroll offset applied to all nodes referencing this clip. |
| `x`, `y`, `width`, `height` | Output | `Distance` | Delegated to `box.<port>` | Bounding box of the clip region. |

#### `\Box` (Geometric Helper Node)
Any non-painting element name (conventionally `\Box(x: ..., y: ..., width: ..., height: ...)`) acts as a pure geometric node in the DAG without emitting paint commands.

---

### 5.6 `\Anchor` & `\AnchorScope` (Internal Navigation)

`\Anchor` marks a named scroll destination in the document, and `\AnchorScope` creates a hierarchical namespace for anchors (similar to filesystem directories), enabling reusable components to define local anchors without global name collisions.

```dt
\AnchorScope(name: "chapter1") {
    \VStack(width: 600px, gap: 16px) {
        \Anchor(name: "intro") {
            \Text(font: \Font(size: 24px)) { "1.1 Introduction" }
        }
        // Navigate via relative ("intro") or absolute ("#/chapter1/intro") URL:
        \Link(url: "#/chapter1/intro") { "Permalink to 1.1" }
    }
}
```

#### Ports on `\Anchor` & `\AnchorScope`

| Port | Kind | Type | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `name` | **Required Input** | `String` | — | Local identifier for the anchor or scope segment. |
| `path` | Output (`\AnchorScope` only) | `String` | Canonical `/`-joined scope path | Full resolved path of the scope in the document's `ScopeTree`. |
| `x`, `y` | Optional Input / Forwarded | `Distance` | Forwarded to child | Child's `(x, y)` defaults to the anchor's `(x, y)`. |
| `width`, `height` | Optional Input / Computed | `Distance` | Wrapped child's `width`, `height` | Inherited from the wrapped child if not explicitly set. |

---

## 6. Components, Overloading & Directives

### 6.1 Module Imports (`\use`)

Files can import components, enums, and top-level bindings from other `.dt` files using relative paths from the workspace root:

```dt
// 1. Wildcard import (brings all public symbols into scope)
\use "components/layout/VStack.dt"

// 2. Namespaced wildcard import (access as Layout.VStack)
\use "components/layout/VStack.dt" as Layout

// 3. Selective named import with optional aliasing
\use { VStack, VStackStretch as StretchStack } from "components/layout/VStack.dt";
```

---

### 6.2 Enumerations (`\Enum`)

Declare strongly-typed enumerations at the top level of a `.dt` file:

```dt
\Enum Align {
    Left,
    Center,
    Right
}
```
Variants are accessed with dot syntax (`Align.Center`) and compared using `==` and `!=`.

---

### 6.3 Component Declarations (`\Component`)

Components encapsulate reusable layout topologies, state, and subtrees. Every component parameter must have an explicit `: Type` annotation, and optional default values use `= expr`:

```dt
\Component CardHeader(
    width: Distance,                // Required parameter (no default)
    x: Distance = parent.left,      // Optional parameter (with '= default')
    y: Distance = parent.top,       // ':' is strictly for type, '=' is strictly for default
    padding: Distance = 16px,
    bg: Color = #ffffff
) {
    \let inner_width = width - 2 * padding;

    \Rect(x: x, y: y, width: width, height: height, color: bg, radius: 8px)

    \Children(
        x: x + padding,
        y: y + padding,
        width: inner_width
    )

    \alias height = only(children.height) + 2 * padding;
    \alias right = x + width;
    \alias bottom = y + height;
}
```

* **Required Parameters**: Parameters without a default expression (e.g., `width: Distance`) must be supplied by the caller (or inherited via `\Children` from the caller's parent).
* **Optional Parameters**: Parameters with a default expression (`name: Type = expr`) use that default if omitted by the caller.

---

### 6.4 Constructor Overloading

In a single-pass DAG layout engine, a component whose `width` flows **top-down** from its parent (`width: Distance`) has the opposite dependency direction from one whose `width` flows **bottom-up** from its children (`\alias width = max(children.width)`).

DirectedType solves this cleanly through **compile-time constructor overloading**. You can define multiple `\Component` declarations with the same name as long as their sets of **required parameters** are distinct:

```dt
// Overload 1: Fixed-width & Fixed-height VStack -> \VStack(width, height)
\Component VStack(
    width: Distance,
    height: Distance,
    x: Distance = parent.left,
    y: Distance = parent.top,
    gap: Distance = 0
) { ... }

// Overload 2: Fixed-width, intrinsic bottom-up height -> \VStack(width)
\Component VStack(
    width: Distance,
    x: Distance = parent.left,
    y: Distance = parent.top,
    gap: Distance = 0
) {
    \alias height = sum(children.height) + max(0, children.len - 1) * gap;
    ...
}

// Overload 3: Intrinsic shrink-wrapped width & height -> \VStack(shrink)
\Component VStack(
    shrink: Boolean,
    x: Distance = parent.left,
    y: Distance = parent.top,
    gap: Distance = 0
) {
    \alias width = max(children.width);
    \alias height = sum(children.height) + max(0, children.len - 1) * gap;
    ...
}
```

When a caller instantiates `\VStack(...)`, the compiler inspects the provided ports (plus any ambient ports supplied by the parent's `\Children` block and active `\env` bindings) and selects the unique matching overload. The selected overload signature (e.g. `\VStack(width)`) is displayed at the top of the Component Details panel in the DOM Inspector.

---

### 6.5 Lexical Bindings (`\let`) vs. Exported Aliases (`\alias`)

Inside a `\Component`, there is a strict distinction between private internal variables and public output ports. Both directives accept an optional `: Type` annotation (`\let name: Type = expr;`); when omitted, the compiler infers and checks the binding's static type from `expr` at compile time:

| Directive | Visibility outside Component | Can Bind | Purpose |
| :--- | :--- | :--- | :--- |
| `\let name = expr;` (or `\let name: Type = expr;`) | **Private** (internal to lexical scope) | Scalar expression **or** a DOM node (`\let bg = \Rect(...)`) | Intermediate helper formulas or named internal child nodes. |
| `\alias name = expr;` (or `\alias name: Type = expr;`) | **Public Output Port** (accessible as `comp.name` and `parent.name`) | Scalar or node reference expression | Exposes a computed property (such as intrinsic `width`, `height`, `right`, `bottom`) as a public port on the component instance. |

---

### 6.6 Ambient Child Defaults (`\Children`)

A component places caller-provided children into its hierarchy using `\Children`. If `\Children` includes a `(port: expr, ...)` argument list, those port equations are injected as **default ports** onto every direct child node that does not explicitly override them:

```dt
\Children(
    x: left,
    y: prev ? prev.bottom + gap : top
)
```

Inside a `\Children(...)` directive:
* The enclosing component's parameters, `\let`s, `\alias`es, `\state`s, and synthesized ports (`left`, `top`, `right`, `bottom`, `clip`) can be referenced directly as **bare identifiers**.
* `parent` refers to the immediate parent node around `\Children(...)`—for example, in `\Component MyComp() { \Children(x: parent.x) }`, `parent` refers to `\MyComp` (and `parent.parent` refers to the parent of `\MyComp`), while in `\Component MyComp() { \Bar { \Children(x: parent.x) } }`, `parent` refers to `\Bar` (and `parent.parent` refers to `\MyComp`). Similarly, on internal elements such as `\Component MyComp() { \Bar { \Foo(x: parent.x) } }`, `parent` on `\Foo` refers to `\Bar`.
* `self` refers to the individual child receiving the port (allowing alignment formulas like `left + (width - self.width) / 2`), matching how `self` works inside any element literal's port list.
* `prev` refers to the child's immediately preceding sibling.

---

### 6.7 Environmental Scoping (`\env`)

Environmental variables (`\env`) pass contextual styling or configuration (such as `\Font`, `ButtonStyle`, `CardStyle`, or `LinkStyle`) down the component tree without manual prop-drilling through intermediate layout containers.

1. **Providing an `\env` binding** (at top level or inside a component, with optional `: Type` annotation):
   ```dt
   \env font = \Font(family: "Inter", size: 16px, weight: 400);
   \env card_style: CardStyle = \CardStyle();
   ```
2. **Consuming an `env` binding in a component signature** (note the bare `env` keyword without a leading backslash inside parameter lists):
   ```dt
   \Component Label(
       env font: Font,
       x: Distance = parent.left,
       y: Distance = parent.top
   ) {
       \Text(x: x, y: y, font: font) { \Children }
   }
   ```
   A caller can still override an `env` parameter explicitly at the call site: `\Label(font: custom_font) { "Custom" }`.
3. **Blocking/Unsetting an `\env` binding**:
   ```dt
   \env font = unset; // Prevents descendants from implicitly inheriting `font`
   ```

---

### 6.8 Assertions (`\assert`)

Components can enforce layout invariants and cardinality constraints using `\assert`:

```dt
// Function-style syntax:
\assert(children.len == 1, "PadIn requires exactly one child element.");

// Statement-style syntax:
\assert padding >= 0 as "Padding must be non-negative.";
```
If the boolean condition evaluates to `false` during expansion or DAG evaluation, compilation halts with an `AssertionFailed` diagnostic pointing to the assertion's source span.

---

### 6.9 Reactive State (`\state`), Keys & Events

#### Declaring Reactive State (`\state`)
Components can declare mutable reactive state variables with `\state` (both `: Type` and `= initial_expr` are required):

```dt
\state hovered: Boolean = false;
\state value: Float = 0.5;
```
State variables act as source nodes in the DAG. When mutated by an event handler at runtime, the engine re-evaluates only the downstream ports connected to that state variable.

#### Component Identity Keys (`key;`)
To preserve state across dynamic re-compilations or list reordering, an element instantiation can specify an identity key before a semicolon `;` at the start of its port list:

```dt
\Button("save-btn"; x: 20px, y: 40px) { "Save" }
```
> [!WARNING]
> Identity key expressions must be pure identity values (literals, non-spatial parameters, or `\state` variables) and **cannot** depend on spatial layout ports (`x`, `y`, `width`, `height`, `left`, `top`, `right`, `bottom`, `z`, `clip`) or `\let` layout formulas.

#### Event Handler Ports & Companion Rust Structs (`#[component]`)
Interactive behavior is implemented in a companion Rust struct annotated with `#[component]` (e.g., `examples/components/Button.rs` alongside `examples/components/Button.dt`). In `.dt`, event ports (`on_click`, `on_scroll`, `on_pointer_down`, `on_pointer_move`, `on_pointer_up`, `on_pointer_enter`, `on_pointer_leave`, `on_focus`, `on_blur`) have type `Handler` and bind DOM events to companion methods:
* **Unqualified method name (`on_click: act`)**: Binds to the `act` method on the **enclosing `\Component`** being defined.
* **Qualified `self.<method>` (`on_click: self.act`)**: Binds to the `act` method on the **target component instance** itself (for example, when `\Component Foo() { \Bar(on_click: self.act) }` invokes `Bar.act` instead of `Foo.act`).

```dt
\Component Slider(
    width: Distance,
    min: Float = 0.0,
    max: Float = 100.0,
    initial: Float = 50.0,
    on_change: Handler = unset,
    on_pointer_down: Handler = pointer_down,
    on_pointer_move: Handler = pointer_move,
    on_pointer_up: Handler = pointer_up
) {
    \state value: Float = initial;
    ...
}
```



