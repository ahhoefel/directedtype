# Text, Fonts & Paragraph Layout

- [\Font as a First-Class Node](#font-as-a-first-class-node)
  - [Deriving Modified Fonts from env font](#deriving-modified-fonts-from-env-font)
  - [Reading Live Font Metrics in the DAG](#reading-live-font-metrics-in-the-dag)
- [\Text Fundamentals](#text-fundamentals)
  - [Positioning by baseline](#positioning-by-baseline)
  - [Unconstrained vs. Width-Constrained Wrapping](#unconstrained-vs-width-constrained-wrapping)
  - [Content Blocks, Interpolation (\( ... )) & Escapes](#content-blocks-interpolation-----escapes)
  - [Whitespace & Paragraph Coalescing Rules](#whitespace--paragraph-coalescing-rules)
- [Optical Vertical Metrics (\TextBounds)](#optical-vertical-metrics-textbounds)
- [\ParagraphStyle & Line Breaking](#paragraphstyle--line-breaking)
  - [Alignment & First-Line Indentation](#alignment--first-line-indentation)
  - [Greedy vs. Knuth–Plass Optimal Line Breaking (LineBreak)](#greedy-vs-knuthplass-optimal-line-breaking-linebreak)
  - [Hyphenation, Language & Overflow Wrap](#hyphenation-language--overflow-wrap)
  - [Line Height, Letter Spacing & Fine Typographic Tuning](#line-height-letter-spacing--fine-typographic-tuning)

DirectedType aims to make writing text ergonomic while providing exact typographic control. 

The key typographic primitive is `\Text` which displays a paragraph of text. Crucially, it takes an `env font` parameter describing the font to be used. As an environmental variable, it does not need to be passed explicitly to every `\Text` component.


```dt
\env font = \Font(family: "Georgia", size: 12pt, color: #1e293b);
\Text(x:0, y: 0px) { Hello world! }
\Text(x:0, y: 18px, width: 5em) { Good-bye cruel world! }
```

<img src="images/text_fonts_and_paragraphs/example_1.png" alt="Example 1" width="125" height="102">

When we pass `\Text` a width, text is wrapped using a line breaking algorithm like Knuth–Plass.

Custom components naturally accept text in their block. This text is broken into separate `\Text` at TeX-style paragraph breaks (i.e. text separate by two newlines).

```dt
\env font = \Font(family: "Georgia", size: 12pt, color: #1e293b);
\Component SimpleComponent() {
    \Children(
        x: 0,
        y: prev ? prev.y + 18px : 0
    )
}
\SimpleComponent{
    Hello world!

    Good-bye cruel world! 
}
```

<img src="images/text_fonts_and_paragraphs/example_2.png" alt="Example 2" width="194" height="66">


DirectedType splits typographic control across four cooperating built-in primitives:

* **`\Font`** — selects the typeface, size, weight, posture, small caps, color, `line_height`, and `letter_spacing`, and exposes live OpenType metrics (`cap_height`, `x_height`, `ascent`, `descent`, `em_top`, `line_gap`, `gap_bottom`).
* **`\Text`** — shapes and renders a text run or paragraph, positioned by either its top edge (`y`) or its first typographic `baseline`.
* **`\TextBounds`** — controls which optical landmarks define a `\Text` node's `top` and `bottom` edges (`TextStart` and `TextEnd`).
* **`\ParagraphStyle`** — controls alignment, first-line indent, word spacing, hyphenation, overflow wrapping, and greedy vs. Knuth–Plass optimal line breaking.

All four primitives—plus the enums `TextStart`, `TextEnd`, `LineBreak`, `Hyphens`, and `OverflowWrap`—are built in without `\use`. Paragraph alignment uses `Align`, imported from `std:Align`.

## `\Font` as a First-Class Node

`\Font` is a non-spatial value node. Rather than passing raw font strings and numeric sizes into every `\Text`, you instantiate `\Font(...)` nodes, share them via `\let` or `\env font`, and derive modified variants from them.

`\Font` has two overloads:

1. **Base font:** `\Font(size: ..., ...)` — requires `size` when no base font is provided or inherited.
2. **Derived font:** `\Font(...)` (or `\Font(font: base, ...)`) — inherits every omitted property from ambient `env font` or the explicit `font:` base node, overriding only the ports you name.

| Port | Type | Base Default | Description |
| :--- | :--- | :--- | :--- |
| `size` | `Distance` | *(required on base)* | Em size of the font (e.g., `12pt`, `16px`, `1.25em`). |
| `family` | `String` | `""` *(system default)* | Installed font family name (verified at compile time). |
| `weight` | `Integer` | `400` | Numeric weight (`100`–`900`; `400` = regular, `700` = bold). |
| `italic` | `Boolean` | `false` | Enables italic posture when `true`. |
| `small_caps` | `Boolean` | `false` | Enables small capitals (OpenType `smcp` when available, or scaled uppercase synthesis while preserving lowercase PDF text extraction). |
| `color` | `Color` | `#000000` | Glyph fill color. |
| `line_height` | `Distance` | Natural font metric | Explicit baseline-to-baseline line height. |
| `letter_spacing` | `Distance` | `0px` | Additional tracking inserted between glyphs (can be negative for tighter display headings). |

> **Derivation rule for `line_height`:** When you derive a font from `env font` and only change non-size properties (like `color`, `weight`, or `italic`), any explicit `line_height` on the base font is preserved. If you override `size` without specifying a new `line_height`, DirectedType intentionally recomputes the natural `line_height` for the new size so a larger heading doesn't inherit a cramped body line height.

The compiler checks that every literal `family` name resolves to an installed font, catching typos at compile time instead of silently substituting an unexpected typeface:

```dt
\let bad = \Font(family: "NonExistentFontXYZ", size: 12pt);
\Text(x: 0, y: 0, font: bad) { Hello }
```

```text
Compile error: Font family 'NonExistentFontXYZ' not found (1:26)
```

### Deriving Modified Fonts from `env font`

Once you set `\env font`, any `\Text` in that lexical scope picks it up automatically, and one-off variations only need to name the properties that differ:

```dt
\use std:layout/VStack

\env font = \Font(family: "Georgia", size: 12pt, color: #1e293b);

\VStack(x: 0, y: 0, gap: 10px) {
    \Text { Ambient base font (Georgia 12pt, weight 400) }
    \Text(font: \Font(weight: 700, color: #0f172a)) { Derived bold (inherits family & size) }
    \Text(font: \Font(italic: true, color: #475569)) { Derived italic accent }
    \Text(font: \Font(small_caps: true, letter_spacing: 1.2px, color: #1d4ed8)) {
        Small Caps With Tracking
    }
    \Text(font: \Font(size: 18pt, weight: 700, color: #0f172a)) {
        Derived Heading (18pt — auto line_height)
    }
}
```

<img src="images/text_fonts_and_paragraphs/example_3.png" alt="Example 3" width="564" height="137">

### Reading Live Font Metrics in the DAG

Every `\Font` node exposes exact OpenType metrics as reactive `Distance` output ports:

| Output Port | Meaning |
| :--- | :--- |
| `cap_height` | Height of flat capital letters (such as `H` and `T`) above the baseline. |
| `x_height` | Height of lowercase `x` above the baseline. |
| `ascent` | Font ascender height above the baseline (tall strokes like `h`, `l`, `b`). |
| `descent` | Font descender depth below the baseline (positive distance; tails like `p`, `g`, `y`). |
| `em_top` | Top of the em square above the baseline (`size - descent`). |
| `line_gap` | External leading recommended by the font metrics below the descender. |
| `gap_bottom` | Total depth from baseline to the bottom of the font's line gap (`descent + line_gap`). |
| `line_height` | Effective baseline-to-baseline distance (explicit if set, otherwise natural font line height). |

Because these metrics are ordinary DAG ports, you can size accent bars to `heading_font.cap_height`, align icons to `font.x_height`, or inspect every landmark directly:

```dt
\let display = \Font(family: "Georgia", size: 64px, color: #0f172a);
\let label_font = \Font(family: "Arial", size: 8.5pt, weight: 600, color: #475569);

\let t = \Text(x: 10px, y: 26px, font: display) { Typography };

\let b = t.baseline;
\let x0 = 0px;
\let x1 = t.right + 14px;

// Vertical metric guides computed directly from display.* and t.baseline
\Line(x1: x0, y1: b - display.ascent,     x2: x1, y2: b - display.ascent,     thickness: 1px, color: #94a3b8)
\Line(x1: x0, y1: b - display.cap_height, x2: x1, y2: b - display.cap_height, thickness: 1px, color: #16a34a)
\Line(x1: x0, y1: b - display.x_height,   x2: x1, y2: b - display.x_height,   thickness: 1px, color: #ea580c)
\Line(x1: x0, y1: b,                      x2: x1, y2: b,                      thickness: 1.5px, color: #ef4444)
\Line(x1: x0, y1: b + display.descent,    x2: x1, y2: b + display.descent,    thickness: 1px, color: #7c3aed)

\Text(x: x1 + 6px, baseline: b - display.ascent - 2px,     font: \Font(font: label_font, color: #64748b)) { ascent (\(display.ascent.to_px().to_fixed(1))px) }
\Text(x: x1 + 6px, baseline: b - display.cap_height + 8px, font: \Font(font: label_font, color: #16a34a)) { cap_height (\(display.cap_height.to_px().to_fixed(1))px) }
\Text(x: x1 + 6px, baseline: b - display.x_height + 4px,   font: \Font(font: label_font, color: #ea580c)) { x_height (\(display.x_height.to_px().to_fixed(1))px) }
\Text(x: x1 + 6px, baseline: b + 3px,                      font: \Font(font: label_font, color: #ef4444)) { baseline }
\Text(x: x1 + 6px, baseline: b + display.descent + 4px,    font: \Font(font: label_font, color: #7c3aed)) { descent (\(display.descent.to_px().to_fixed(1))px) }
```

<img src="images/text_fonts_and_paragraphs/example_4.png" alt="Example 4" width="523" height="149">

## `\Text` Fundamentals

`\Text` shapes, wraps, and paints OpenType text. Its ports cover positioning, sizing, styling, and language:

| Port | Kind | Type | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `x` | Required Input | `Distance` | *(from `\Children` or explicit)* | Left coordinate of the text box. |
| `y` / `baseline` | Required Input *(one of the two)* | `Distance` | — | Supply `y` to position the top edge (at `text_bounds.start_at`), or supply `baseline` to position the first line's typographic baseline directly. The omitted port is computed automatically. |
| `env font` | Required Input | `Font` | Ambient `env font` | Active `\Font` node. |
| `width` | Optional Input / Output | `Distance` | Intrinsic single-line width | Omit to shrink-wrap on one line; provide to wrap into multiple lines. |
| `height` | Output | `Distance` | Computed | Optical height from first line's `start_at` to last line's `end_at`. |
| `baseline_offset` | Output | `Distance` | Computed | Distance from `y` (`top`) down to the first line's `baseline`. |
| `env text_bounds` | Optional `env` Input | `TextBounds` | `Capital` / `Baseline` | Optical vertical trimming bounds. |
| `env paragraph_style` | Optional `env` Input | `ParagraphStyle` | `\ParagraphStyle()` | Alignment, indent, line breaking, and hyphenation rules. |
| `env lang` | Optional `env` Input | `String` | `"en-US"` | BCP-47 language tag used for automatic hyphenation (e.g., `"en-US"`, `"de-DE"`, `"fr"`). |
| `underline` | Optional Input | `Boolean` | `false` | Draws an underline beneath the text run. |
| `z`, `opacity`, `cursor`, `env clip` | Optional Input | — | `0`, `1.0`, `"Default"`, `window.clip` | Standard visual primitive ports. |

### Positioning by `baseline`

Supplying `baseline:` instead of `y:` aligns text runs of completely different sizes and typefaces onto the exact same typographic baseline—without manual pixel nudging:

```dt
\let base_y = 40px;

\let num = \Text(
    x: 0,
    baseline: base_y,
    font: \Font(family: "Georgia", size: 36pt, weight: 700, color: #0f172a)
) { 42.8 };

\let unit = \Text(
    x: num.right + 4px,
    baseline: base_y,
    font: \Font(family: "Arial", size: 13pt, weight: 700, color: #2563eb)
) { ms };

\let note = \Text(
    x: unit.right + 12px,
    baseline: base_y,
    font: \Font(family: "Arial", size: 10pt, color: #64748b)
) { p99 layout pass };

// Reference baseline drawn across all three text nodes
\Line(x1: 0, y1: base_y, x2: note.right, y2: base_y, thickness: 1px, color: #ef444480)
```

<img src="images/text_fonts_and_paragraphs/example_5.png" alt="Example 5" width="280" height="83">

### Unconstrained vs. Width-Constrained Wrapping

When `width` is **omitted**, `\Text` stays on a single line and computes `width` from the shaped advance width of its content. When `width` is **provided** (explicitly or pushed down by a container like `VStackStretch`), `\Text` wraps lines to fit within `width` and computes `height` from the resulting lines:

```dt
\use std:layout/VStack
\use std:layout/ZStack

\env font = \Font(family: "Georgia", size: 11pt, color: #1e293b);
\let meta = \Font(family: "Arial", size: 8.5pt, color: #64748b);

\VStack(x: 0, y: 0, gap: 16px) {
    // 1. Unconstrained: single line, width is computed from the text
    \VStack(gap: 9px) {
        \let single_box = \ZStack {
            \let single = \Text { Single-line intrinsic width };
            \Rect(width: single.width, height: single.height, color: #00000000, border_color: #38bdf8, border_width: 1px)
        };
        \Text(font: meta) {
            Unconstrained: \(single_box.width.to_px().to_fixed(0))x\(single_box.height.to_px().to_fixed(0))px
        }
    }

    // 2. Width-constrained: wraps into multiple lines at 200px
    \VStack(gap: 9px) {
        \let wrapped_box = \ZStack(width: 200px) {
            \let wrapped = \Text {
                Width-constrained text wraps cleanly across multiple lines and reports its total optical height.
            };
            \Rect(height: wrapped.height, color: #00000000, border_color: #38bdf8, border_width: 1px)
        };
        \Text(font: meta) {
            Constrained (width: 200px): \(wrapped_box.width.to_px().to_fixed(0))x\(wrapped_box.height.to_px().to_fixed(0))px
        }
    }
}
```

<img src="images/text_fonts_and_paragraphs/example_6.png" alt="Example 6" width="236" height="157">

### Content Blocks, Interpolation (`\( ... )`) & Escapes

A `\Text` element's content always lives inside its `{ ... }` block. Inside `{ ... }` you can mix plain prose, inline components (`\Bold`, `\Italic`, `\Link`, `\InlineBox`—covered in Chapter 6), and dynamic expression interpolations written as **`\( expr )`**:

* `\( expr )` accepts printable scalar values (`String`, `Integer`, `Float`, `Boolean`) and updates reactively in the DAG.
* Dimensional types (`Distance`, `Area`, `Duration`) must be converted to a scalar first—for example, `\(card.width.to_px().to_fixed(1))px`.

Because `\`, `{`, `}`, `~`, and comments (`//`, `/*`) have special meaning inside content blocks, DirectedType provides a concise set of typographic escapes:

| Sequence | Produces | Common Use |
| :--- | :--- | :--- |
| `\\`, `\{`, `\}` | Literal `\`, `{`, `}` | Showing markup or braces in prose (unescaped `{` is a parse error). |
| `\/`, `\*` | Literal `/`, `*` | Writing `https:\/\/example.com` or `a \* b` without triggering `//` or `/*` comments. |
| `\ ` *(backslash + space)* | Preserved space | Prevents collapsing adjacent spaces. |
| `~` / `\~` | Non-breaking space (`U+00A0`) / literal `~` | Keeping numbers and units together (`100~km`, `Fig.~4`). |
| `\-` | Discretionary soft hyphen (`U+00AD`) | Manual hyphenation hints inside long words (`electro\-magnetism`). |
| `\=` | Non-breaking hyphen | Keeping hyphenated compounds on one line (`UTF\=8`, `x\=height`). |
| `\|` | Forced line break | Hard line break inside a single `\Text` (poetry stanzas, addresses). |

### Whitespace & Paragraph Coalescing Rules

DirectedType follows TeX-style whitespace rules so you can wrap source lines cleanly in your editor without affecting rendered spacing:

1. **Inline whitespace collapses:** Runs of spaces, tabs, and single newlines inside prose collapse into a single space, and leading/trailing whitespace at the edges of `{ ... }` is trimmed.
2. **Blank lines split paragraphs inside block containers:** When you write bare prose directly inside a layout container such as `\VStackStretch { ... }`, the compiler automatically wraps each contiguous run of prose into a synthetic `\Text` child—and every blank line starts a new `\Text` sibling, receiving the container's `gap`, `width`, `env font`, and `env paragraph_style`.
3. **Blank lines are forbidden inside a single `\Text`:** A `\Text` node represents *one* paragraph. Putting a blank line inside `\Text { ... }` is a compile-time error:

```dt
\env font = \Font(family: "Arial", size: 11pt);

\Text(x: 0, y: 0, width: 220px) {
    First paragraph inside one Text element.

    Second paragraph is not allowed here.
}
```

```text
Compile error: Paragraph break (blank line) is not permitted inside single \Text element (4:45)
```

Instead, write multi-paragraph prose directly inside a vertical container (or use `\|` when you want a forced line break inside a single paragraph):

```dt
\use std:layout/VStackStretch

\env font = \Font(family: "Georgia", size: 10.5pt, line_height: 15pt, color: #1e293b);

\VStackStretch(x: 0, y: 0, width: 260px, gap: 12px) {
    Bare prose inside a VStackStretch automatically coalesces into a
    Text paragraph, collapsing source newlines into single spaces.

    A blank line splits the prose into a second sibling paragraph,
    separated by the container's 12px gap.

    DirectedType Press\|
    42 Baseline Avenue\|
    Typesetting City
}
```

<img src="images/text_fonts_and_paragraphs/example_7.png" alt="Example 7" width="296" height="230">

## Optical Vertical Metrics (`\TextBounds`)

In HTML and CSS, a text element's bounding box includes extra leading above the capital letters and below the baseline. When you place a CSS heading inside a card with `16px` padding, the top gap looks noticeably larger than the side gaps, and centering a short label inside a button often feels subtly off.

DirectedType solves this with **`\TextBounds(start_at: ..., end_at: ...)`**, which trims a `\Text` node's `top` and `bottom` edges to exact OpenType landmarks. By default, every `\Text` uses **`TextStart.Capital`** at the top and **`TextEnd.Baseline`** at the bottom—so `top` sits flush on the flat top of capital letters and `bottom` sits flush on the last line's baseline.

| `TextStart` Variant | Where `y` (`top`) Sits on the First Line |
| :--- | :--- |
| **`TextStart.Capital`** *(default)* | Flush with the flat top of capital letters (`cap_height` above baseline). |
| **`TextStart.Ascender`** | Flush with the font's ascender line (`ascent` above baseline). |
| **`TextStart.EmTop`** | Flush with the top of the em square (`size - descent` above baseline). |
| **`TextStart.LineHeight`** | Top of the full line-height box (includes upper half-leading). |

| `TextEnd` Variant | Where `bottom` Sits on the Last Line |
| :--- | :--- |
| **`TextEnd.Baseline`** *(default)* | Flush with the last line's typographic baseline. |
| **`TextEnd.Descender`** | Includes the descender depth (`descent` below baseline). |
| **`TextEnd.GapBottom`** | Includes descender depth plus the font's line gap (`gap_bottom` below baseline). |
| **`TextEnd.LineHeight`** | Bottom of the full line-height box (includes lower half-leading). |

You can set `text_bounds:` on an individual `\Text` or scope it for a whole subtree via `\env text_bounds = \TextBounds(...)`. Below, the exact same `24pt` text (with `line_height: 38pt`) is outlined in cyan under four `TextBounds` combinations:

```dt
\use std:layout/HStack
\use std:layout/VStack
\use std:layout/ZStack

\let sample_font = \Font(family: "Georgia", size: 22pt, line_height: 36pt, color: #0f172a);

\Component BoundsSpecimen(x: Distance, y: Distance, start: TextStart, end: TextEnd, label: String, env font: Font) {
    \alias width = root.width;
    \alias height = root.height;
    \let root = \VStack(x, y, gap: 12px) {
        \ZStack {
            \let t = \Text(
                font: font,
                text_bounds: \TextBounds(start_at: start, end_at: end)
            ) { Hgp };
            \Rect(width: t.width, height: t.height, color: #00000000, border_color: #0284c7, border_width: 1.5px)
        }
        \Text(font: \Font(family: "Arial", size: 8pt, color: #475569)) { \(label) }
    }
}

\HStack(x: 0, y: 0, gap: 18px) {
    \BoundsSpecimen(font: sample_font, start: TextStart.Capital,    end: TextEnd.Baseline,   label: "Capital / Baseline")
    \BoundsSpecimen(font: sample_font, start: TextStart.Ascender,   end: TextEnd.Descender,  label: "Ascender / Descender")
    \BoundsSpecimen(font: sample_font, start: TextStart.EmTop,      end: TextEnd.GapBottom,  label: "EmTop / GapBottom")
    \BoundsSpecimen(font: sample_font, start: TextStart.LineHeight, end: TextEnd.LineHeight, label: "LineHeight / LineHeight")
}
```

<img src="images/text_fonts_and_paragraphs/example_8.png" alt="Example 8" width="486" height="104">

Look at what that difference does in real UI layout: when both dark cards below apply an identical `1em` padding on all four sides, the default `Capital` / `Baseline` card feels optically balanced on top, bottom, left, and right, whereas `LineHeight` / `LineHeight` adds noticeable extra air at the top and bottom:

```dt
\use std:layout/HStack
\use std:layout/ZStack
\use std:layout/Pad

\env font = \Font(family: "Arial", size: 10.5pt, line_height: 16pt, color: #f8fafc);

\Component PaddedCard(x: Distance, y: Distance, bounds: TextBounds, title: String, env font: Font) {
    \alias width = 200px;
    \alias height = root.height;
    \let root = \ZStack(x, y, width) {
        \Rect(height: parent.height, color: #0f172a, radius: 8px)
        \Pad(padding: 1em) {
            \Text(text_bounds: bounds) {
                \(title): equal 1em padding measured on all four sides of the text box.
            }
        }
    }
}

\HStack(x: 0, y: 0, gap: 16px) {
    \PaddedCard(
        bounds: \TextBounds(start_at: TextStart.Capital, end_at: TextEnd.Baseline),
        title: "Capital / Baseline"
    )
    \PaddedCard(
        bounds: \TextBounds(start_at: TextStart.LineHeight, end_at: TextEnd.LineHeight),
        title: "LineHeight / LineHeight"
    )
}
```

<img src="images/text_fonts_and_paragraphs/example_9.png" alt="Example 9" width="452" height="150">

## `\ParagraphStyle` & Line Breaking

While `\Font` controls glyph-level appearance (`size`, `weight`, `line_height`, `letter_spacing`), **`\ParagraphStyle`** controls how words break into lines and align across a paragraph. Pass it directly to `paragraph_style:` on `\Text`, or scope it over a document or section with `\env paragraph_style = \ParagraphStyle(...)`.

Like `\Font`, `\ParagraphStyle` supports a derived overload—`\ParagraphStyle(paragraph_style: base, ...)`—so you can tweak a single option (for example, resetting `indent: 0px` on the first paragraph after a heading) while keeping all other book-style settings intact.

### Alignment & First-Line Indentation

Import `Align` from `std:Align` (`\use std:Align`). Five variants apply to paragraphs:

* **`Align.Left`** *(default)* — flush left, ragged right.
* **`Align.Center`** — each line centered horizontally within `width`.
* **`Align.Right`** — flush right, ragged left.
* **`Align.Justify`** — stretches inter-word spaces so every line reaches both margins, leaving the final line flush left.
* **`Align.JustifyAll`** — justifies every line, including the final line.

Set **`indent: Distance = 0px`** to indent the first line of a paragraph (traditionally `1em` to `1.5em` in editorial layouts):

```dt
\use std:Align
\use std:layout/HStack
\use std:layout/VStackStretch
\use std:layout/ZStack
\use std:layout/Pad

\env font = \Font(family: "Georgia", size: 9.5pt, line_height: 13.5pt, color: #1e293b);

\Component AlignBox(x: Distance, y: Distance, title: String, style: ParagraphStyle, env font: Font) {
    \alias width = 148px;
    \alias height = root.height;
    \let root = \ZStack(x, y, width) {
        \Rect(height: parent.height, color: #f8fafc, border_color: #cbd5e1, border_width: 1px, radius: 6px)
        \Pad(padding: 10px) {
            \VStackStretch(gap: 6px) {
                \Text(font: \Font(family: "Arial", size: 8.5pt, weight: 700, color: #0f172a)) { \(title) }
                \Text(paragraph_style: style) {
                    Good typography makes complex prose effortless to read and scan across lines.
                }
            }
        }
    }
}

\HStack(x: 0, y: 0, gap: 10px) {
    \AlignBox(title: "Align.Left",    style: \ParagraphStyle(align: Align.Left))
    \AlignBox(title: "Align.Center",  style: \ParagraphStyle(align: Align.Center))
    \AlignBox(title: "Align.Right",   style: \ParagraphStyle(align: Align.Right))
    \AlignBox(title: "Justify + 1.5em", style: \ParagraphStyle(align: Align.Justify, indent: 1.5em))
}
```

<img src="images/text_fonts_and_paragraphs/example_10.png" alt="Example 10" width="658" height="133">

### Greedy vs. Knuth–Plass Optimal Line Breaking (`LineBreak`)

`\ParagraphStyle(line_break: ...)` chooses between two line-breaking algorithms:

* **`LineBreak.Greedy`** *(default)* — first-fit line breaking: packs as many words onto each line as fit before advancing to the next. Fast and predictable for UI labels, tooltips, and wide screen columns.
* **`LineBreak.Optimal`** — implements the **Knuth–Plass (1981)** box–glue–penalty dynamic programming algorithm (the same global optimization pioneered by TeX). Instead of deciding one line at a time, it evaluates *all* feasible line-break sequences for the entire paragraph and chooses the one with the lowest total demerits—balancing inter-word spacing evenly across lines, discouraging awkward rivers of white space, penalizing consecutive hyphenated lines (`flagged_demerits`), and avoiding visually jarring jumps between very tight and very loose adjacent lines (`fitness_demerits`).

Comparing the exact same narrow justified paragraph under `LineBreak.Greedy` (left) and `LineBreak.Optimal` (right) shows how global optimization redistributes slack across earlier lines to eliminate stretched gaps:

```dt
\use std:Align
\use std:layout/HStack
\use std:layout/VStackStretch
\use std:layout/ZStack
\use std:layout/Pad

\env font = \Font(family: "Georgia", size: 10pt, line_height: 14.5pt, color: #1e293b);

\let prose = "In a narrow justified column, greedy first-fit breaking packs each line independently without looking ahead. When an unusually long word arrives on the next line, the preceding line can stretch into wide gaps. Optimal Knuth-Plass breaking considers the entire paragraph together to keep spacing even from start to finish.";

\Component BreakerColumn(x: Distance, y: Distance, title: String, mode: LineBreak, text_body: String, env font: Font) {
    \alias width = 204px;
    \alias height = root.height;
    \let root = \ZStack(x, y, width) {
        \Rect(height: parent.height, color: #ffffff, border_color: #cbd5e1, border_width: 1px, radius: 6px)
        \Pad(padding: 12px) {
            \VStackStretch(gap: 8px) {
                \Text(font: \Font(family: "Arial", size: 8.5pt, weight: 700, color: #2563eb)) { \(title) }
                \Text(paragraph_style: \ParagraphStyle(align: Align.Justify, line_break: mode, hyphens: Hyphens.None)) {
                    \(text_body)
                }
            }
        }
    }
}

\HStack(x: 0, y: 0, gap: 16px) {
    \BreakerColumn(title: "LineBreak.Greedy",  mode: LineBreak.Greedy,  text_body: prose)
    \BreakerColumn(title: "LineBreak.Optimal", mode: LineBreak.Optimal, text_body: prose)
}
```

<img src="images/text_fonts_and_paragraphs/example_11.png" alt="Example 11" width="460" height="299">

### Hyphenation, Language & Overflow Wrap

Narrow columns become dramatically cleaner when words can hyphenate cleanly across line endings. Three settings work together:

* **`hyphens: Hyphens`**
  * **`Hyphens.Auto`** *(default)* — automatically finds syllabic break points using Liang hyphenation patterns for the active `env lang` (default `"en-US"`). If a specific word contains a manual soft hyphen (`\-`), your explicit `\-` points override automatic hyphenation for that word.
  * **`Hyphens.Manual`** — breaks only at explicit hyphens (`-`) and manual soft hyphens (`\-`).
  * **`Hyphens.None`** — disables discretionary hyphenation altogether.
* **`env lang: String = "en-US"`** — sets the BCP-47 language tag used by automatic hyphenation (e.g., `\env lang = "de-DE";` or `\env lang = "fr";`).
* **`overflow_wrap: OverflowWrap`**
  * **`OverflowWrap.BreakWord`** *(default)* — last-resort mid-word break when a single unbreakable token (such as a long URL) is wider than `Text.width`.
  * **`OverflowWrap.AllowOverflow`** — never splits inside an unbreakable token, letting it extend past `width` instead.

Here is the same narrow justified column with `Hyphens.None` on the left versus `Hyphens.Auto` (paired with `LineBreak.Optimal`) on the right:

```dt
\use std:Align
\use std:layout/HStack
\use std:layout/VStackStretch
\use std:layout/ZStack
\use std:layout/Pad

\env font = \Font(family: "Georgia", size: 10pt, line_height: 14.5pt, color: #1e293b);
\env lang = "en-US";

\let sample = "Professional book typesetting combines Knuth-Plass optimization with language-specific hyphenation dictionaries, preventing unsightly rivers in narrow architectural and editorial columns.";

\Component HyphenColumn(x: Distance, y: Distance, title: String, mode: Hyphens, body: String, env font: Font) {
    \alias width = 186px;
    \alias height = root.height;
    \let root = \ZStack(x, y, width) {
        \Rect(height: parent.height, color: #ffffff, border_color: #cbd5e1, border_width: 1px, radius: 6px)
        \Pad(padding: 12px) {
            \VStackStretch(gap: 8px) {
                \Text(font: \Font(family: "Arial", size: 8.5pt, weight: 700, color: #0d9488)) { \(title) }
                \Text(paragraph_style: \ParagraphStyle(align: Align.Justify, line_break: LineBreak.Optimal, hyphens: mode)) {
                    \(body)
                }
            }
        }
    }
}

\HStack(x: 0, y: 0, gap: 16px) {
    \HyphenColumn(title: "Hyphens.None", mode: Hyphens.None, body: sample)
    \HyphenColumn(title: "Hyphens.Auto", mode: Hyphens.Auto, body: sample)
}
```

<img src="images/text_fonts_and_paragraphs/example_12.png" alt="Example 12" width="424" height="221">

### Line Height, Letter Spacing & Fine Typographic Tuning

Remember that **line height** and **letter spacing** belong to **`\Font`** (since they affect glyph metrics and vertical rhythm), while **word spacing** and Knuth–Plass parameters belong to **`\ParagraphStyle`**. Combining tight/airy `line_height`, tracked-out `letter_spacing` for uppercase or small-caps kickers, and derived `\ParagraphStyle` lets you craft crisp editorial hierarchy:

```dt
\use std:Align
\use std:layout/VStackStretch
\use std:layout/ZStack
\use std:layout/Pad

\env font = \Font(family: "Georgia", size: 10.5pt, line_height: 16pt, color: #334155);
\let kicker_font = \Font(family: "Arial", size: 8.5pt, weight: 700, letter_spacing: 1.8px, color: #2563eb);
\let title_font  = \Font(family: "Georgia", size: 17pt, weight: 700, line_height: 21pt, letter_spacing: -0.3px, color: #0f172a);

\let book_para = \ParagraphStyle(align: Align.Justify, line_break: LineBreak.Optimal, indent: 1.5em);
\let opener_para = \ParagraphStyle(paragraph_style: book_para, indent: 0px);

\ZStack(x: 0, y: 0, width: 320px) {
    \Rect(height: parent.height, color: #ffffff, border_color: #cbd5e1, border_width: 1px, radius: 8px)
    \Pad(padding: 18px) {
        \VStackStretch(gap: 10px) {
            \Text(font: kicker_font) { CHAPTER FIVE }
            \Text(font: title_font, paragraph_style: \ParagraphStyle(hyphens: Hyphens.None)) {
                The Craft of Reactive Typography
            }
            \Text(paragraph_style: opener_para) {
                Opening paragraphs traditionally omit first-line indentation while inheriting optimal justification from the shared paragraph style.
            }
            \Text(paragraph_style: book_para) {
                Subsequent paragraphs pick up the 1.5em indent automatically, maintaining an even 16pt baseline rhythm throughout the column.
            }
        }
    }
}
```

<img src="images/text_fonts_and_paragraphs/example_13.png" alt="Example 13" width="356" height="260">

For fine book-design control, here is the complete set of `\ParagraphStyle` parameters:

| Port | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `align` | `Align` | `Align.Left` | `Left`, `Center`, `Right`, `Justify`, or `JustifyAll`. |
| `indent` | `Distance` | `0px` | First-line horizontal indentation. |
| `line_break` | `LineBreak` | `LineBreak.Greedy` | `Greedy` (first-fit) or `Optimal` (Knuth–Plass global optimization). |
| `hyphens` | `Hyphens` | `Hyphens.Auto` | `Auto` (Liang patterns for `env lang`), `Manual` (`\-` and `-`), or `None`. |
| `overflow_wrap` | `OverflowWrap` | `OverflowWrap.BreakWord` | `BreakWord` (emergency mid-word break) or `AllowOverflow`. |
| `word_spacing` | `Distance` | `0px` | Additional space added to (or subtracted from) the natural width of inter-word spaces. |
| `space_stretch` | `Float` | `0.5` | How much an inter-word space may stretch during justification, as a fraction of its natural width. |
| `space_shrink` | `Float` | `1.0 / 3.0` | How much an inter-word space may compress during justification, as a fraction of its natural width. |
| `tolerance` | `Float` | `2.0` | Maximum acceptable line stretch ratio before Knuth–Plass falls back to emergency stretching. |
| `hyphen_penalty` | `Float` | `50.0` | Cost added for breaking a line at a discretionary hyphen (higher values reduce hyphenation frequency). |
| `line_penalty` | `Float` | `10.0` | Base badness added to every line, gently favoring fewer total lines. |
| `flagged_demerits` | `Float` | `3000.0` | Extra demerits for two consecutive hyphenated lines ("ladders"). |
| `fitness_demerits` | `Float` | `3000.0` | Extra demerits when adjacent lines differ sharply in tightness (e.g., very tight right above very loose). |
| `sentence_space` | `Float` | `0.0` | Extra stretch/space factor after sentence-ending punctuation (`0.0` = modern uniform spacing). |
| `looseness` | `Integer` | `0` | Requests Knuth–Plass to set the paragraph `N` lines longer (positive) or shorter (negative) than optimal when feasible—handy for fixing a lone widow line. |
| `min_width` | `Distance` | `0px` | Non-negative minimum effective measure floor for line breaking. |

---

With `\Font`, `\Text`, `\TextBounds`, and `\ParagraphStyle`, you can set everything from optically centered UI labels to Knuth–Plass justified book columns. Next, we'll look at mixing rich inline formatting, embedded 2D widgets, and hyperlinks directly inside flowing text with `\Span`, `\InlineBox`, `\Anchor`, and `\Link`.
