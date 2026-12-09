# Values, Types, Expressions & Scoping

- [Comments](#comments)
- [Primitive Types & Literals](#primitive-types--literals)
  - [Colors](#colors)
- [Units & Dimensional Analysis](#units--dimensional-analysis)
  - [Distance Units](#distance-units)
  - [Duration Units](#duration-units)
  - [Dimensional Arithmetic Rules](#dimensional-arithmetic-rules)
- [Property Declarations and Strict Typing](#property-declarations-and-strict-typing)
- [Operators & Value Expressions](#operators--value-expressions)
  - [Ternary Expressions & Sibling Existence Checks](#ternary-expressions--sibling-existence-checks)
- [Enumerations (\Enum) & Value match Expressions](#enumerations-enum--value-match-expressions)
  - [Boolean Guard match](#boolean-guard-match)
- [Built-in Functions & Formatting](#built-in-functions--formatting)
  - [Math Functions](#math-functions)
  - [Number Formatting & String Concatenation](#number-formatting--string-concatenation)
  - [Child Collection Aggregates](#child-collection-aggregates)
  - [Font & Text Measurement Functions](#font--text-measurement-functions)
- [Scoping & Spatial Aliases](#scoping--spatial-aliases)
  - [The Four Scopes](#the-four-scopes)
  - [Un-prefixed Names](#un-prefixed-names)
  - [parent](#parent)
  - [self](#self)
  - [Automatic Spatial Boundary Aliases](#automatic-spatial-boundary-aliases)
- [Compile-Time Assertions (\assert)](#compile-time-assertions-assert)

In the [Introduction](intro.html), we saw how DirectedType models a document as a tree of components whose properties are wired together into a single-pass DAG. Every edge in that DAG is an expression.

This chapter covers the building blocks of those expressions: DirectedType's static type system, units and dimensional analysis, operators, enums, value `match` expressions, built-in functions, scoping rules, and compile-time assertions.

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

DirectedType also includes higher-level types that are covered in later chapters: `Path` (file paths for assets), `\Enum` types (introduced below), `Expr` (reusable expressions passed as properties), `Handler` (event callbacks), `Timer` / `IndefiniteTimer` (animation clocks), `ViewPort`, and references to instantiated component nodes (`Font`, `Clip`, or any custom `\Component`).

To convert explicitly between scalar numbers (`Integer` and `Float`), use `.to_float()` (alias `.to_number()`) or `.to_integer()`—both can also be called as standalone functions (`to_float(n)`, `to_integer(x)`).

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

Distance literals come in two kinds: **absolute** units (`px`, `pt`, `pc`, `in`, `mm`, `cm`) and **font-relative** units (`em`):

| Unit | Kind | Definition |
| :--- | :--- | :--- |
| `px` | Absolute (logical) | 1 device-independent pixel (scaled by the display's scale factor at render time) |
| `pt` | Absolute | 1/72 of an inch (PostScript point) |
| `pc` | Absolute | 1 pica = `12pt` = 1/6 of an inch |
| `in` | Absolute | 1 inch = `72pt` (`96px` at the default `96` DPI) |
| `mm` | Absolute | 1 millimeter = `72 / 25.4 pt` |
| `cm` | Absolute | 1 centimeter = `10mm` = `72 / 2.54 pt` |
| `em` | Font-relative | Equal to the current ambient `font.size` (requires an `env font` in scope) |

Any of these units can be used for either screen or print output—a DPI conversion (`window.dpi`, defaulting to `96`) is always available to convert between physical units (`pt`, `pc`, `in`, `mm`, `cm`) and logical pixels (`px`). On high-DPI screens, logical pixels are then scaled automatically by the display's scale factor (for example, `2.0` on a Retina display) at render time.

Under the hood, all `Distance` values are stored in a single 64-bit floating-point representation (in logical pixels), so units can be mixed freely in the same expression—such as `1in - 16px` or `12pt + 0.5em`.

To extract the numeric `Float` value of a `Distance` in a specific unit—for example, to format a label or pass a unitless value to a math function—use the built-in conversion methods (or their standalone function equivalents `to_px(d)`, `to_pt(d)`, etc.):

* `.to_px()`, `.to_pt()`, `.to_in()`, `.to_pc()`, `.to_mm()`, `.to_cm()`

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

### Duration Units

Time intervals have their own `Duration` type with two units:

* `s` — seconds (up to 6 decimal places, exact microsecond precision)
* `ms` — milliseconds (up to 3 decimal places, exact microsecond precision)

Duration literals reject scientific notation and extra fractional digits beyond microsecond resolution so timing math stays deterministic across platforms.

To extract the numeric `Float` value of a `Duration`, use `.to_seconds()` or `.to_ms()`.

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

## Property Declarations and Strict Typing

Every property in DirectedType's DAG has a single static type verified at compile time. Properties that form an external interface—`\Component` parameters and `\state` properties—always require an explicit type annotation so callers and external application code have a fixed contract. Internal declarations (`\let`, `\alias`, and `\env`) can omit the type annotation and let the compiler infer it from the assigned expression.

| Declaration | Allowable Syntax | Type Annotation |
| :--- | :--- | :--- |
| `\Component` parameter | `name: Type`<br>`name: Type = expr` | **Required** |
| `\Component` env parameter | `env name: Type`<br>`env name: Type = expr` | **Required** |
| `\state` | `\state name: Type = expr;` | **Required** (type and initial value) |
| `\let` | `\let name: Type = expr;`<br>`\let name = expr;` | Optional (inferred from `expr`) |
| `\alias` | `\alias name: Type = expr;`<br>`\alias name = expr;` | Optional (inferred from `expr`) |
| `\env` | `\env name: Type = expr;`<br>`\env name = expr;` | Optional (inferred from `expr`) |

When instantiating a component or configuring `\Children`, you pass values into its ports using `port: expr` (checked against the target port's declared type). If a variable or parameter in scope already has the same name as the port, you can use **property shorthand**: `\Rect(x, y, width, height, color)` is equivalent to `\Rect(x: x, y: y, width: width, height: height, color: color)`.

Notice the uniform punctuation rule across both declarations and instantiations: `:` introduces a type annotation or binds a port argument, while `=` assigns a value or default expression.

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

### Ternary Expressions & Sibling Existence Checks

For ordinary ternary expressions `cond ? a : b`, both `a` and `b` remain in the dependency graph and are evaluated according to `cond` at runtime.

The one special case is **existence checks** on optional siblings (`prev` and `next`). Because the compiler knows during expansion whether a child has a previous or next sibling, `prev ? prev.bottom + gap : top` resolves statically for each child: child `0` takes `top` and drops `prev.bottom + gap` so it never tries to read from a nonexistent node.

## Enumerations (`\Enum`) & Value `match` Expressions

Rather than passing raw strings or magic integers for discrete options (like alignment, severity levels, or button sizes), you can declare a strongly-typed enumeration with `\Enum`:

```dt
\Enum <Name> {
    VariantA,
    VariantB,
    VariantC,
}
```

Enum variants are referenced with dot syntax, such as `BadgeTone.Info`.

To branch on an enum (or any value) and produce a computed result, DirectedType provides a **value `match`** expression—an expression that evaluates its matching arm and returns a value or expression. Inside a `match` on an enum, you can write either bare variant names (`Info`) or qualified names (`BadgeTone.Info`), combine multiple variants with `|`, and use `_` as a catch-all wildcard:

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

> **Note:** Value `match` (no backslash) returns a value or expression, whereas structural `\match` (with a leading backslash) provides DOM elements—covered in the Structural Switches chapter.

## Built-in Functions & Formatting

DirectedType includes a set of built-in functions available everywhere without any `\use` import.

### Math Functions

Math functions fall into two groups based on how they interact with units and dimensions:

1. **Unit-invariant functions** work on dimensional types (`Distance`, `Area`, `Duration`) as well as `Float`/`Integer`, because their mathematical result does not depend on which unit you measure in:

| Function | Accepted Types | Return Type | Description |
| :--- | :--- | :--- | :--- |
| `min(a, b, ...)` | Matching `Distance`, `Area`, `Duration`, `Float`, or `Integer` | Same as inputs | Smallest argument |
| `max(a, b, ...)` | Matching numeric/dimensional type | Same as inputs | Largest argument |
| `sum(a, b, ...)` | Matching numeric/dimensional type | Same as inputs | Sum of all arguments |
| `clamp(val, lo, hi)` | Matching numeric/dimensional type | Same as inputs | Clamps `val` into `[lo, hi]` |
| `abs(val)` | Any numeric/dimensional type | Same as input | Absolute value |
| `hypot(a, b)` | `Distance` or `Float`/`Integer` | `Distance` (for `Distance`) / `Float` | Euclidean hypotenuse `√(a² + b²)` |
| `sqrt(val)` | `Area` or `Float`/`Integer` | `Distance` (for `Area`) / `Float` | Square root (`sqrt(Area)` yields `Distance`) |

2. **Unitless `Float` functions** accept only unitless `Float` (or `Integer`) scalars and reject `Distance`, `Area`, and `Duration` at compile time. Because rounding a physical length depends on which unit you want to round to, `round`, `floor`, and `ceil` belong here as well:

| Function | Return Type | Description |
| :--- | :--- | :--- |
| `round(val)` | `Integer` | Rounds to the nearest integer |
| `floor(val)` | `Integer` | Rounds down toward −∞ |
| `ceil(val)` | `Integer` | Rounds up toward +∞ |
| `pow(base, exp)`, `exp(x)` | `Float` | Exponentiation (`base^exp`) and `e^x` |
| `sin(r)`, `cos(r)`, `tan(r)`, `atan2(y, x)` | `Float` | Trigonometry in radians |
| `cubic_bezier(x1, y1, x2, y2, t)` | `Float` | Evaluates a CSS-style cubic Bézier easing curve at `t` |

To round a `Distance` in a specific unit—such as centimeters—extract its numeric value in that unit, round the `Float`, and multiply by `1cm` to turn it back into a `Distance`:

```dt
\let width = 2in; // Distance (5.08cm)
\let width_to_cm_rounded = round(width.to_cm()) * 1cm; // Distance (5cm)
```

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

As mentioned in the [Introduction](intro.html), `children.<port>` can be passed into `sum(...)`, `max(...)`, `min(...)`, and `only(...)`, and `children.len` gives the compile-time `Integer` count of direct children.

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

## Scoping & Spatial Aliases

### The Four Scopes

Where an expression appears determines what names and implicit variables are in scope. DirectedType has four scopes:

1. **Top-Level Document Scope** — outside any `\Component`, directly at the root of a `.dt` file.
2. **Component Body Scope** — inside `\Component Name(...) { ... }`, covering parameter defaults, `\let`, `\alias`, `\env`, `\assert`, and elements written inside the definition.
3. **Ambient `\Children` Scope** — inside the port list of a `\Children(...)` directive.
4. **Element Instance Scope** — inside the port arguments or `{ ... }` block where a component is instantiated.

Here is a single snippet showing all four scopes in context:

```dt
// 1. Top-Level Document Scope
\let page_width = 240px;

\Component Card(width: Distance = parent.width, pad: Distance = 12px) {
    // 2. Component Body Scope
    \alias height = sum(children.height) + 2 * pad;
    \Rect(x: 0, y: 0, width: width, height: height, color: #f8fafc)

    // 3. Ambient \Children Scope
    \Children(
        x: pad,
        y: prev ? prev.bottom + 8px : pad,
        width: width - 2 * pad
    )
}

// 4. Element Instance Scope
\Card(width: page_width) {
    \Rect(height: 24px, color: #cbd5e1)
    \Rect(height: 24px, color: #94a3b8)
}
```

### Un-prefixed Names

Inside a `\Component` definition, the component's own parameters, `\let` bindings, `\alias` properties, `\state` properties, and synthesized boundary aliases (`left`, `top`, `right`, `bottom`) are all referenced directly by their bare names — no prefix is needed.

```dt
\Component Banner(width: Distance, pad: Distance = 16px) {
    \let inner_width = width - 2 * pad; // `width` and `pad` are bare component parameters
    \alias height = 40px;

    \Rect(x: 0, y: 0, width: width, height: height, color: #e2e8f0)
    \Rect(x: pad, y: 8px, width: inner_width, height: 24px, color: #3b82f6)
}

\Banner(width: window.width) // `window.width` must be qualified explicitly
```

Bare names **never** silently fall back to values on the public or private properties on the parent.
Bare names **do** fall back to top-level `\let` (and `\use`-imported) definitions, which lets you share constants, style tokens, and `\Expr` helpers across components:

```dt
\let default_width = 40px;

\Component Foo() {
    \let internal_width = default_width;  // reads top-level `default_width` (40px)
    \Rect(x: 0, y: 0, width: internal_width, height: 20px, color: #3b82f6)
}

\Component Outer() {
    \let default_width = 999px;  // local to Outer; does NOT affect Foo
    \Foo                         // Foo.internal_width reads top-level `default_width` (40px)
}

\Outer
```

### `parent`

The `parent` prefix is used to refer to a public property on the parent component in the DOM. 

```dt
\Component Frame(width: Distance = 100px, text: String = "Hello world.") { \Children }
\Component Icon(width: Distance) { 
    \Rect(x: 0, y: 0, width, height: 42px, color: #ececec, border_color: #0284c7, border_width: 1px)
    \Children 
}
\env font = \Font(family: "Arial", size: 12pt, color: #0f172a);

\Frame{
    \Icon(width: parent.width) { // from \Frame's width
       \let text = parent.text; // from \Frame's text
       \Text(x: 4px, y: 4px, text)  
       \Text(x: 4px, y: 24px, text: parent.parent.text) // also from \Frame's text
    }
}
```

<img src="images/values_and_expressions/example_5.png" alt="Example 5" width="136" height="78">

The line `\let text = parent.text;` is evaluated in `\Icon`'s context, so `parent` refers to `\Frame`. Likewise, the
`parent.parent.text` expression is inside of `\Text`, so the first `parent` there refers to `\Icon` and `parent.parent` is again the `\Frame`.

In a `\Component` definition's top-level and parameter list, `parent` refers to the containing component
wherever that component is instantiated.

```dt
\Component TextContainer(text: String) { \Children }
\Component TextFromParent(x: Distance, y: Distance) {
    \let text = parent.text; // reads from the component containing \TextFromParent
    \env font = \Font(family: "Arial", size: 12pt, color: #0f172a);
    \Text(x: x, y: y, text)
}

\TextContainer(text: "Hello world!") {
    \TextFromParent(x: 0, y: 0)
}
\TextContainer(text: "Goodbye cruel world!") {
    \TextFromParent(x: 0, y: 20px)
}
```

<img src="images/values_and_expressions/example_6.png" alt="Example 6" width="188" height="68">
In the example above we could have replaced `\Text(x: x, y: y, text)` with `\Text(x: x, y: y, text: parent.parent.text)` because the `parent.parent.text` expression is in the context of the `\Text` literal. So, its parent's parent is the parent of `\TextFromParent`.

Also, we could move the local `text` property in `\TextFromParent` to the signature in the following way and with the same effect:

```dt
\Component TextFromParent(x: Distance, y: Distance, text: String = parent.text) { ... }
```

Because `parent.<port>` always reads the parent node's **public** port, a child or value node inside a component can also read the component's original parameter even when a local `\let` or `\env` shadows that name.

On the `font: parent.font` line of the next example, `parent` refers to the parent of the `\Font` component,
which is the `\Italic` component (span) that's being defined. So `parent.font` is `\Italic`'s public font parameter and not the
local `env` property being defined (which would be self-referential).

```dt
\Span Italic(env font: Font) {
    \env font = \Font(
        font: parent.font,
        italic: true
    );
    \Children
}
```

### `self`

The `self` prefix is used to refer to a public property on the current component.

When `self` appears in the parameters of a component literal, it refers to the component being instantiated.

```dt
\let width = 70px
\Rect(x: 0, y: 0, 
    width: 30px,
    height: self.width, 
    color: #3e4f9b
)
\Rect(x: 40px, y: 0, 
    width: 30px,
    height: width, 
    color: #9b3e3e
)
\let r = \Rect(x: 80px, y: 0, 
    width: 30px,
    height: r.width, 
    color: #3e9b52
)
```

<img src="images/values_and_expressions/example_7.png" alt="Example 7" width="146" height="106">
The code for the green rectangle in the example above shows how we can capture a reference to a component and use it somewhere else in the same scope.

When `self` appears in the body of a component literal, again it refers to that same component. 

```dt
\Component Foo(width: Distance) { \Children }

\Foo(width: 50px) {
    \let width = self.width; // self refers to this instance of \Foo
    \let inner_width = self.width - 20px; 
    \Rect(x: 0, y: 0, width: width, height: width, color: #f8fafc, border_width: 1px, border_color: #cbd5e1)
    \Rect(x: 10px, y: 10px, width: inner_width, height: inner_width, color: #0c1f9e)
}
```

<img src="images/values_and_expressions/example_8.png" alt="Example 8" width="86" height="86">

In the body of a component definition, `self` isn't needed to refer to properties of the component being defined because
we can use bare property names. If a parameter in the component definition is shadowed by another variable,
we do need to use the `self` prefix to access the original value.

```dt
\Component Foo(width: Distance) {
    \let width = 30px;
    \let height = self.width;
    \Rect(x: 0, y: 0, width, height, color: #0c1f9e) 
}

// Draws rectangle with width: 30px, height: 60px
\Foo(width: 60px)
```

<img src="images/values_and_expressions/example_9.png" alt="Example 9" width="66" height="96">

In fact, if you use `self.<prop>` in the parameters or at the top of the body of a component definition
and property `<prop>` is not shadowing a parameter (or a synthesized property), you'll get a compiler error.

```dt
\Component Foo(width: Distance, height: Distance = self.width) {}
```

```text
Compile error: Cannot use 'self.width' because property 'width' is not shadowed by a local '\let' or '\env' binding; use 'width' directly (1:52)
```

The `self` prefix can also be used inside the properties of `\Children` to refer to the specific child being added to the DOM. In the next example, we use `self.width` to center differently sized children in a column:

```dt
\Component CenteredColumn(width: Distance) {
    \alias height = max(children.bottom) + 12px;

    \Rect(x: 0, y: 0, width: width, height: height, color: #f8fafc, border_color: #cbd5e1, border_width: 1px)
    \Children(
        x: (width - self.width) / 2,
        y: prev ? prev.bottom + 8px : 12px
    )
}

\CenteredColumn(width: 180px) {
    \Rect(width: 60px, height: 18px, color: #3b82f6, radius: 4px)
    \Rect(width: 140px, height: 18px, color: #6366f1, radius: 4px)
    \Rect(width: 96px, height: 18px, color: #8b5cf6, radius: 4px)
}
```

<img src="images/values_and_expressions/example_10.png" alt="Example 10" width="216" height="130">

### Automatic Spatial Boundary Aliases

All built-in spatial primitives (`\Rect`, `\Text`, `\Image`, `\Line`, `\Clip`) expose `x`, `y`, `width`, `height` along with four boundary aliases:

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
