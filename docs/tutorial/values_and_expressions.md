# Values, Types, Expressions & Scoping

- [Comments](#comments)
- [Primitive Types & Literals](#primitive-types--literals)
  - [Colors](#colors)
- [Units & Dimensional Analysis](#units--dimensional-analysis)
  - [Distance Units](#distance-units)
  - [Duration Units](#duration-units)
  - [Dimensional Arithmetic Rules](#dimensional-arithmetic-rules)
  - [Converting Units & Types](#converting-units--types)
- [Strict Compile-Time Typing & : vs. =](#strict-compile-time-typing---vs-)
- [Operators & Value Expressions](#operators--value-expressions)
  - [Compile-Time Ternary Specialization](#compile-time-ternary-specialization)
- [Enumerations (\Enum) & Value match Expressions](#enumerations-enum--value-match-expressions)
  - [Boolean Guard match](#boolean-guard-match)
- [Built-in Functions & Formatting](#built-in-functions--formatting)
  - [Scalar Math Functions](#scalar-math-functions)
  - [Number Formatting & String Concatenation](#number-formatting--string-concatenation)
  - [Child Collection Aggregates](#child-collection-aggregates)
  - [Font & Text Measurement Functions](#font--text-measurement-functions)
- [Scoping, Implicit Variables & Spatial Aliases](#scoping-implicit-variables--spatial-aliases)
  - [The Four Scopes](#the-four-scopes)
  - [Identifier Resolution Order](#identifier-resolution-order)
  - [When to Use self](#when-to-use-self)
  - [Automatic Spatial Boundary Aliases](#automatic-spatial-boundary-aliases)
- [Compile-Time Assertions (\assert)](#compile-time-assertions-assert)

In the [Introduction](intro.html), we saw how DirectedType models a document as a tree of components whose properties are wired together into a single-pass DAG. Every edge in that DAG is an expression.

This chapter covers the building blocks of those expressions: DirectedType's static type system, physical and screen units, dimensional analysis, operators, enums, value `match` expressions, built-in functions, scoping rules, and compile-time assertions.

## Comments

DirectedType supports both single-line (`//`) and multi-line (`/* ... */`) comments anywhere whitespace is allowed:

```dt
// Single-line comment
/* Multi-line
   block comment */
```

## Primitive Types & Literals

Every parameter, `\let` binding, `\alias`, `\env`, and `\state` property in DirectedType has a single static type known at compile time. There are no implicit conversions between incompatible dimensions or unrelated types.

| Type | Description | Literal / Expression Examples |
| :--- | :--- | :--- |
| `Distance` | Spatial length or coordinate with a unit, or unitless `0` | `0`, `16px`, `12pt`, `1.5em`, `0.5in`, `10mm`, `-8px` |
| `Area` | Two-dimensional spatial area (`Distance * Distance`, or `0`) | `100px * 40px`, `0` |
| `Float` | 64-bit floating-point unitless scalar (`Integer` widens to `Float`) | `0.0`, `3.14159`, `-0.5` |
| `Integer` | 64-bit signed integer scalar (counts, `z` index, font `weight`) | `0`, `42`, `700`, `-1` |
| `Duration` | Exact time interval in seconds or milliseconds, or `0` | `250ms`, `0.5s`, `1.25s`, `0` |
| `String` | UTF-8 text string | `"Hello"`, `"Arial"` |
| `Boolean` | Logical truth value | `true`, `false` |
| `Color` | Hex literal (`#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`) or color function | `#1e293b`, `#3b82f680`, `rgba(59, 130, 246, 0.5)` |

DirectedType also includes higher-level types that are covered in later chapters: `Path` (file paths for assets), `\Enum` types (introduced below), `Expr` (reusable expressions passed as properties), `Handler` (event callbacks), `Timer` / `IndefiniteTimer` (animation clocks), `ViewPort`, and references to instantiated component nodes (`Font`, `Clip`, `Box`, or any custom `\Component`).

### Colors

Colors can be written as 3-, 4-, 6-, or 8-digit hex literals (where the 4th digit or last two digits specify alpha transparency), or constructed dynamically with `rgb`, `rgba`, `hsl`, and `hsla`:

| Function | Parameter Ranges | Description |
| :--- | :--- | :--- |
| `rgb(r, g, b)` | `r, g, b`: `0`–`255` | Opaque RGB color |
| `rgba(r, g, b, a)` | `r, g, b`: `0`–`255`, `a`: `0.0`–`1.0` | RGB color with alpha transparency |
| `hsl(h, s, l)` | `h`: `0`–`360`, `s, l`: `0`–`100` (or `0.0`–`1.0`) | Opaque HSL color |
| `hsla(h, s, l, a)` | `h`: `0`–`360`, `s, l`: `0`–`100`, `a`: `0.0`–`1.0` | HSL color with alpha transparency |

Because `rgb` and `hsl` are ordinary expressions, color palettes can be computed directly in the DAG—for example, stepping hue across siblings:

```dt
\Component Swatch(x: Distance, idx: Integer) {
    \Rect(
        x: x,
        y: 0,
        width: 36px,
        height: 36px,
        radius: 6px,
        color: hsl(idx * 48, 78, 56)
    )
}

\Component SwatchRow {
    \Children(
        x: prev ? prev.x + 44px : 0,
        idx: prev ? prev.idx + 1 : 0
    )
}

\SwatchRow {
    \Swatch
    \Swatch
    \Swatch
    \Swatch
    \Swatch
    \Swatch
}
```

<img src="images/values_and_expressions/example_1.png" alt="Example 1" width="292" height="72">

## Units & Dimensional Analysis

### Distance Units

DirectedType distinguishes between logical screen pixels, font-relative units, and physical print units:

| Unit | Category | Definition |
| :--- | :--- | :--- |
| `px` | Screen / Logical | 1 device-independent pixel (scaled by display DPI/scale factor at render time) |
| `em` | Font-relative | Equal to the current ambient `font.size` (requires an `env font` in scope) |
| `pt` | Print / Physical | 1/72 of an inch (PostScript point), scaled via `window.dpi` |
| `pc` | Print / Physical | 1 pica = `12pt` = 1/6 of an inch |
| `in` | Print / Physical | 1 inch = `72pt` (`96px` at the default `96` DPI) |
| `mm` | Print / Physical | 1 millimeter = `72 / 25.4 pt` |
| `cm` | Print / Physical | 1 centimeter = `10mm` = `72 / 2.54 pt` |

All distance units normalize to the same `Distance` type, so you can freely mix `1in - 16px` or `12pt + 0.5em` in a single expression.

### Duration Units

Time intervals have their own `Duration` type with two units:

* `s` — seconds (up to 6 decimal places, exact microsecond precision)
* `ms` — milliseconds (up to 3 decimal places, exact microsecond precision)

Duration literals reject scientific notation and extra fractional digits beyond microsecond resolution so timing math stays deterministic across platforms.

### Dimensional Arithmetic Rules

The compiler checks physical dimensions at compile time, catching unit mistakes before layout ever runs:

| Expression | Result Type | Notes |
| :--- | :--- | :--- |
| `Distance ± Distance` | `Distance` | Lengths add and subtract |
| `Distance * Float` or `Float * Distance` | `Distance` | Scaling a length (`Integer` widens to `Float`) |
| `Distance / Float` | `Distance` | Dividing a length into equal parts |
| `Distance / Distance` | `Float` | Ratio of two lengths is a unitless scalar |
| `Distance * Distance` | `Area` | Product of two lengths produces an `Area` |
| `Area / Distance` | `Distance` | Dividing an area by a length recovers a `Distance` |
| `Area / Area` | `Float` | Ratio of two areas is unitless |
| `sqrt(Area)` | `Distance` | Square root of an area is a `Distance` |
| `Duration ± Duration` | `Duration` | Time intervals add and subtract |
| `Duration * Float`, `Duration / Float` | `Duration` | Scaling a duration |
| `Duration / Duration` | `Float` | Progress ratio (e.g., `elapsed / total`) |

The integer literal `0` is polymorphic with `Distance`, `Area`, and `Duration`, so writing `x: 0` or `max(width, 0)` always works without requiring `0px`. Any other unitless number cannot be added to or subtracted from a `Distance`:

```dt
\let bad = 16px + 4;
```

```text
Compile error: Type mismatch: expected 'Distance', found 'Integer' (1:19)
```

Multiplying two distances gives an `Area`, which can be divided back into a `Distance` or passed to `sqrt()` to preserve exact dimensions:

```dt
\let box_area: Area = 120px * 30px;
\let side: Distance = sqrt(box_area);          // 60px
\let height: Distance = box_area / 80px;       // 45px
\let aspect: Float = 120px / 30px;             // 4.0
```

### Converting Units & Types

When you need the raw numeric `Float` value of a `Distance` or `Duration` in a specific unit—for instance, to format a label or pass a number to a math function—use the built-in conversion methods (which can also be called as standalone functions):

* **Distance to `Float`:** `.to_px()`, `.to_pt()`, `.to_in()`, `.to_pc()`, `.to_mm()`, `.to_cm()` (or `to_px(d)`, `to_pt(d)`, etc.)
* **Duration to `Float`:** `.to_seconds()`, `.to_ms()`
* **Scalar casts:** `.to_float()` (alias `.to_number()`), `.to_integer()`

```dt
\env font = \Font(family: "Arial", size: 12pt, color: #0f172a);
\let bar_w = 2in;

\Rect(x: 0, y: 0, width: bar_w, height: 28px, color: #e0f2fe, border_color: #0284c7, border_width: 1px, radius: 4px)
\let lbl = \Text(
    x: (bar_w - lbl.width) / 2,
    y: (28px - lbl.height) / 2,
    text: bar_w.to_in().to_fixed(0) + "in = " + bar_w.to_px().to_fixed(0) + "px = " + bar_w.to_pt().to_fixed(0) + "pt"
)
```

<img src="images/values_and_expressions/example_2.png" alt="Example 2" width="228" height="64">

## Strict Compile-Time Typing & `:` vs. `=`

DirectedType uses a consistent punctuation convention to separate **types and port bindings** from **assignments and defaults**:

* **`:` (colon)** is used for **type annotations** (`name: Type`) and **binding ports** when instantiating a component or configuring `\Children` (`\Rect(x: 0, y: 0)`).
* **`=` (equals)** is used for **default values and assignments** (`= expr`).

| Construct | Syntax | Type Annotation |
| :--- | :--- | :--- |
| `\Component` parameter | `name: Type` or `name: Type = expr` | **Required** |
| `\Component` env parameter | `env name: Type` or `env name: Type = expr` | **Required** |
| `\state` declaration | `\state name: Type = expr;` | **Required** (both type and initial value) |
| `\let` declaration | `\let name: Type = expr;` or `\let name = expr;` | Optional (inferred from `expr`) |
| `\alias` declaration | `\alias name: Type = expr;` or `\alias name = expr;` | Optional (inferred from `expr`) |
| `\env` declaration | `\env name: Type = expr;` or `\env name = expr;` | Optional (inferred from `expr`) |
| Port argument | `port: expr` or shorthand `port` | Checked against target port's type |

When a local variable or parameter has the same name as a port you are passing it to, you can use **property shorthand**: `\Rect(x, y, width, height, color)` is equivalent to `\Rect(x: x, y: y, width: width, height: height, color: color)`.

## Operators & Value Expressions

Operators follow standard mathematical precedence, from highest (`1`) to lowest (`10`):

| Precedence | Operator(s) | Description | Associativity |
| :---: | :--- | :--- | :---: |
| 1 | `( expr )` | Grouping parentheses | — |
| 2 | `target.port`, `target.method(...)` | Port access, enum variant access, method call | Left-to-right |
| 3 | `-expr`, `!expr` | Unary negation (`Distance`, `Area`, `Float`, `Integer`, `Duration`), logical NOT (`Boolean`) | Right-to-left |
| 4 | `*`, `/`, `%` | Multiplication, division, remainder | Left-to-right |
| 5 | `+`, `-` | Addition (or `String` concatenation if either operand is `String`), subtraction | Left-to-right |
| 6 | `<`, `<=`, `>`, `>=` | Relational comparisons (yields `Boolean`) | Left-to-right |
| 7 | `==`, `!=` | Equality and inequality across matching types | Left-to-right |
| 8 | `&&` | Logical AND | Left-to-right |
| 9 | `\|\|` | Logical OR | Left-to-right |
| 10 | `cond ? then_expr : else_expr` | Conditional ternary expression | Right-to-left |

### Compile-Time Ternary Specialization

When the condition of a ternary expression `cond ? a : b` can be decided during expansion—such as checking whether `prev` or `next` exists, checking `children.len > 0`, or comparing a compile-time enum parameter—the compiler evaluates the condition statically and **prunes the untaken branch** before constructing the DAG.

This is why sibling recurrence expressions like `prev ? prev.bottom + gap : top` work safely on the first child: for child `0`, `prev` does not exist, so the compiler drops `prev.bottom + gap` entirely instead of failing on a missing node or introducing a spurious dependency edge.

## Enumerations (`\Enum`) & Value `match` Expressions

Rather than passing raw strings or magic integers for discrete options (like alignment, severity levels, or button sizes), you can declare a strongly-typed enumeration with `\Enum`:

```dt
\Enum <Name> {
    VariantA,
    VariantB,
    VariantC,
}
```

Enum variants are referenced with dot syntax (`BadgeTone.Info`), and matched using a value `match` expression. Inside a `match` on an enum value, you can write either bare variant names (`Info`) or qualified names (`BadgeTone.Info`), combine multiple variants with `|`, and use `_` as a catch-all wildcard:

```dt
\Enum BadgeTone {
    Info,
    Success,
    Warning,
    Danger,
}

\Component Badge(x: Distance, y: Distance, label: String, tone: BadgeTone) {
    \env font = \Font(family: "Arial", size: 11pt, weight: 600, color: #ffffff);

    \let bg = match tone {
        Info => #2563eb,
        Success => #16a34a,
        Warning | Danger => #dc2626,
    };

    \alias width = t.width + 20px;
    \alias height = 26px;

    \Rect(x, y, width, height, color: bg, radius: 13px)
    \let t = \Text(
        x: x + 10px,
        y: y + (height - t.height) / 2,
        text: label
    )
}

\Component Row {
    \Children(
        x: prev ? prev.right + 8px : 0,
        y: 0
    )
}

\Row {
    \Badge(label: "Info", tone: BadgeTone.Info)
    \Badge(label: "Saved", tone: BadgeTone.Success)
    \Badge(label: "Warning", tone: BadgeTone.Warning)
    \Badge(label: "Error", tone: BadgeTone.Danger)
}
```

<img src="images/values_and_expressions/example_3.png" alt="Example 3" width="305" height="62">

### Boolean Guard `match`

You can also omit the scrutinee and write `match { ... }` as a clean multi-way alternative to nested ternary expressions. Each arm holds a `Boolean` condition evaluated top to bottom, ending with a `_` fallback arm:

```dt
\Component ScoreBar(score: Integer) {
    \let label = match {
        score >= 90 => "Excellent",
        score >= 70 => "Good",
        score >= 50 => "Fair",
        _ => "Needs Work",
    };
}
```

> **Note:** Value `match` selects a *property value* (like a `Color`, `Distance`, or `String`). DirectedType also has a *structural* `\match` (with a leading backslash) for swapping entire DOM subtrees—covered in the Structural Switches chapter.

## Built-in Functions & Formatting

DirectedType includes a set of built-in functions available everywhere without any `\use` import.

### Scalar Math Functions

| Function | Return Type | Description |
| :--- | :--- | :--- |
| `min(a, b, ...)` | Matching type | Smallest of one or more `Distance`, `Area`, `Duration`, `Float`, or `Integer` values |
| `max(a, b, ...)` | Matching type | Largest of one or more matching values |
| `sum(a, b, ...)` | Matching type | Sum of all arguments |
| `clamp(val, lo, hi)` | Matching type | Clamps `val` into the inclusive range `[lo, hi]` |
| `abs(val)` | Matching type | Absolute value |
| `round(val)` | `Distance` / `Area` / `Integer` | Rounds to nearest whole unit or integer |
| `floor(val)` | `Distance` / `Area` / `Integer` | Rounds down toward negative infinity |
| `ceil(val)` | `Distance` / `Area` / `Integer` | Rounds up toward positive infinity |
| `sqrt(val)` | `Distance` (for `Area`) / `Float` | Square root (`sqrt(Area)` returns a `Distance`) |
| `hypot(a, b)` | `Distance` (if either is `Distance`) / `Float` | Euclidean hypotenuse `√(a² + b²)` |
| `pow(base, exp)`, `exp(x)` | `Float` | Exponentiation (`base^exp`) and `e^x` |
| `sin(r)`, `cos(r)`, `tan(r)`, `atan2(y, x)` | `Float` | Trigonometry in radians |
| `cubic_bezier(x1, y1, x2, y2, t)` | `Float` | Evaluates a CSS-style cubic Bézier easing curve at `t` |

### Number Formatting & String Concatenation

Adding a `String` to another `String` with `+` concatenates them. To include numbers in dynamic labels, format them with `to_fixed(val, decimals)` or `to_precision(val, sig_figs)` (either as standalone functions or as methods on any numeric value):

```dt
\env font = \Font(family: "Arial", size: 11pt, color: #0f172a);

\Component Meter(y: Distance, value: Float, env font: Font) {
    \let clamped = clamp(value, 0.0, 1.0);
    \let pct = (clamped * 100.0).to_fixed(0) + "%";
    \let track_w = 180px;

    \Rect(x: 0, y: y, width: track_w, height: 18px, color: #e2e8f0, radius: 4px)
    \Rect(x: 0, y: y, width: track_w * clamped, height: 18px, color: #3b82f6, radius: 4px)
    \let lbl = \Text(
        x: track_w + 10px,
        y: y + (18px - lbl.height) / 2,
        text: pct
    )
}

\Meter(y: 0, value: 0.25)
\Meter(y: 26px, value: 0.72)
\Meter(y: 52px, value: 1.4)
```

<img src="images/values_and_expressions/example_4.png" alt="Example 4" width="264" height="106">

Notice how `value: 1.4` on the third bar is safely clamped to `100%` by `clamp(value, 0.0, 1.0)`.

### Child Collection Aggregates

As introduced in the [Introduction](intro.html), `children.<port>` can be passed into `sum(...)`, `max(...)`, `min(...)`, and `only(...)`, and `children.len` gives the compile-time `Integer` count of direct children.

`sum`, `max`, and `min` also accept a mix of scalar values and `children.<port>` expressions—handy for enforcing minimum container sizes:

```dt
\Component Card(min_width: Distance = 120px, padding: Distance = 16px) {
    \alias width = max(min_width, max(children.width) + 2 * padding);
    \alias height = sum(children.height) + 2 * padding;
    \Children
}
```

When a component has `0` children, `sum(children.x)`, `max(children.x)`, and `min(children.x)` evaluate to `0`, whereas `only(children.x)` produces a compile-time error because it requires `children.len == 1`.

### Font & Text Measurement Functions

DirectedType also exposes low-level measurement helpers—`text_width`, `text_height`, `text_baseline_offset`, `font_cap_height`, `font_x_height`, `font_ascent`, `font_descent`, and `font_line_height`—which power `\Text` and `\Font` under the hood. You'll rarely need to call these manually, since `\Text` and `\Font` expose their metrics as ports; we'll explore them in detail in the Text & Fonts chapter.

## Scoping, Implicit Variables & Spatial Aliases

### The Four Scopes

Where an expression appears determines which implicit variables are available:

1. **Top-Level Document Scope** — outside any `\Component`, directly in a `.dt` file.
2. **Component Body Scope** — inside `\Component Name(...) { ... }` (parameter defaults, `\let`, `\alias`, `\env`, `\assert`, and internal child elements).
3. **Ambient `\Children` Scope** — inside `\Children(...)` within a `\Component`.
4. **Element Instance Scope** — inside the port arguments or child block of a component literal (`\Foo(...) { ... }`).

| Identifier | Top-Level | `\Component` Body & Directives | `\Children(...)` | Element Instance `\Foo(...)` | Meaning |
| :--- | :---: | :---: | :---: | :---: | :--- |
| `window` | Yes | Yes | Yes | Yes | Root viewport node (`window.width`, `window.height`, `window.dpi`, `window.is_print`, ...) |
| `parent` | `window` | Caller's enclosing parent | Immediate parent of `\Children` | Immediate enclosing container | Parent node in the expanded DOM; chainable (`parent.parent.x`) |
| `child` | — | — | Each child being configured | — | The specific external child receiving the `\Children(...)` default (e.g., `x: (width - child.width) / 2`) |
| `prev` / `next` | Sibling | Sibling in component body | Previous / next external child | Sibling in same block | Immediately adjacent sibling node, or absent at the ends (check with `? :`) |
| `children` | — | Caller's external children | Caller's external children | Direct children in `{ ... }` | Collection pseudo-variable for `sum`/`max`/`min`/`only` and `children.len` |
| `<param>` | — | Own port/parameter | Own port/parameter | — | Direct unqualified access to the enclosing `\Component`'s parameters and synthesized ports |
| `self.<port>` | — | Shadowed port or `on_*` | Shadowed port or `on_*` | `on_*` method only | Uncovers a shadowed component port, or binds an element's own companion method |
| `env.<name>` | Top-level `\env` | Bound `\env` | Bound `\env` | Bound `\env` | Reads an environmental value in scope |

### Identifier Resolution Order

When you write a bare identifier `foo`, DirectedType resolves it in strict order—it **never** silently falls back to `parent.foo` or `window.foo`:

1. **Reserved keywords:** `window`, `parent`, `self`, `child`, `prev`, `next`, `children`, `env`, `true`, `false`, `unset`.
2. **Local lexical bindings:** `\let`, `\alias`, `\state`, and `\env` in the current block or component (inner scopes shadow outer scopes and component parameters).
3. **Enclosing `\Component` ports & synthesized boundaries:** declared parameters and synthesized `left`, `top`, `right`, `bottom`, `clip` ports on the current component.
4. **Companion event methods (in `on_*` ports only):** resolves to a method on the enclosing component's companion struct.

### When to Use `self`

Inside a `\Component`, your own parameters and ports are already in scope as bare names (`x`, `width`, `color`). Because of this, DirectedType **disallows** redundant `self.` prefixes unless you are actually resolving an ambiguity:

1. **Uncovering a shadowed port:** If you declare a local `\let` or `\env` with the same name as one of the component's own parameters, `self.<name>` reaches through the shadow to the public parameter:

```dt
\Component TintedBox(color: Color, x: Distance = 0, y: Distance = 0) {
    \env color = self.color;   // reads the public parameter `color`
    \Rect(x, y, width: 40px, height: 40px, color: self.color)
    \Children
}
```

2. **Binding a child element's own event handler:** Inside an `on_*` port on a child element, bare `act` refers to the enclosing component's method, while `self.act` refers to the child element's own method.

Writing `self.x` when `x` is **not** shadowed is a compile-time error:

```dt
\Component Box(x: Distance = 0, y: Distance = 0) {
    \Rect(x: self.x, y: y, width: 40px, height: 40px, color: #3b82f6)
}
\Box
```

```text
Compile error: Cannot use 'self.x' because property 'x' is not shadowed by a local '\let' or '\env' binding; use 'x' directly (2:14)
```

### Automatic Spatial Boundary Aliases

All built-in spatial primitives (`\Rect`, `\Text`, `\Image`, `\Line`, `\Box`, `\Clip`) expose `x`, `y`, `width`, `height` along with four boundary aliases:

* `left` = `x`
* `top` = `y`
* `right` = `x + width`
* `bottom` = `y + height`

Custom `\Component` definitions do **not** get spatial ports automatically—that way pure data/style components like `\CardStyle` stay clean and non-spatial. Whenever a `\Component` *does* declare `x`/`y`/`width`/`height` (as parameters or `\alias` properties) without manually defining the corresponding boundary names, the compiler synthesizes `left`, `top`, `right`, and `bottom` automatically:

```dt
\Component Panel(x: Distance = 0, y: Distance = 0, width: Distance = 200px, height: Distance = 80px) {
    \Rect(x: left, y: top, width: width, height: height, color: #f1f5f9)
}

\let p = \Panel
\let next_x = p.right + 16px;   // `right` was synthesized as x + width (200px)
\let next_y = p.bottom + 12px;  // `bottom` was synthesized as y + height (80px)
```

## Compile-Time Assertions (`\assert`)

You can encode structural and geometric invariants directly inside a component using `\assert`:

```dt
\assert <boolean_expression> as "<error message>";
```

Both `as "<error message>"` and the trailing semicolon are optional, though providing a clear message makes component misuse immediately obvious to callers.

Assertions are commonly used to enforce child-count contracts (`\assert children.len == 1`) or minimum layout constraints:

```dt
\Component SingleChildFrame(width: Distance) {
    \assert children.len == 1 as "SingleChildFrame requires exactly one child.";
    \assert width >= 50px as "SingleChildFrame width must be at least 50px.";
    \Children
}

\SingleChildFrame(width: 20px) {
    \Rect(x: 0, y: 0, width: 20px, height: 20px, color: #ef4444)
}
```

```text
Compile error: Assertion failed: SingleChildFrame width must be at least 50px. (3:5)
```

When an assertion fails, compilation stops with your message and the exact source location of the offending component instance.

---

With types, units, expressions, enums, scoping, and assertions in place, you have the complete expression language used throughout DirectedType. Next, we'll look at organizing larger documents with `\use` modules, component overloading, styling objects, and the standard layout library.
