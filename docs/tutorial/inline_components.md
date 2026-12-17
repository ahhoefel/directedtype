# Inline Components, Text Flow & Navigation

- [The Three Component Kinds](#the-three-component-kinds)
- [Authoring \Span Components](#authoring-span-components)
  - [Post-Shaping Output Ports on \Span](#post-shaping-output-ports-on-span)
- [Authoring \InlineBox Components](#authoring-inlinebox-components)
- [Standard Text Components (std:text/)](#standard-text-components-stdtext)
- [Anchors & Hyperlinks](#anchors--hyperlinks)
  - [\Anchor & \AnchorScope](#anchor--anchorscope)
  - [\Link & \LinkStyle](#link--linkstyle)

In [Text, Fonts & Paragraph Layout](text_fonts_and_paragraphs.html), we shaped uniform paragraphs with `\Font`, `\Text`, `\TextBounds`, and `\ParagraphStyle`. Real prose rarely stays uniform: paragraphs mix **bold** and *italic* emphasis, inline `code`, superscripts, keyboard badges, icons, and hyperlinks—all wrapping smoothly across line boundaries while still participating in the layout DAG.

This chapter covers DirectedType's three component kinds (`\Component`, `\Span`, `\InlineBox`), authoring custom inline spans and atomic inline widgets, the standard text component library (`std:text/*`), and navigation with `\Anchor`, `\AnchorScope`, `\Link`, and `\LinkStyle`.

## The Three Component Kinds

Every user-defined component in DirectedType has one of three kinds, declared by its keyword:

| Keyword | Role | Wraps Across Lines? | Allowed Inside `\Text`? | Geometry Flow |
| :--- | :--- | :---: | :---: | :--- |
| **`\Component`** | Standard 2D block layout component | No | No | Arbitrary DAG equations (`x`, `y`, `width`, `height`) |
| **`\Span`** | Inline styled range inside text | **Yes** | **Yes** | Participates in text shaping; exposes post-shaping `x`, `y`, `width`, `height`, `baseline` |
| **`\InlineBox`** | Atomic 2D widget embedded inside text (or standalone in blocks) | No *(atomic unit)* | **Yes** | Two-way DAG: intrinsic `width`, `height`, `baseline_offset` flow *in*; positioned `x`, `y` flow *out* |

Attempting to place a block `\Component` directly inside `\Text { ... }` is rejected at compile time—use `\Span` for wrappable text styles and `\InlineBox` for atomic inline widgets:

```dt
\env font = \Font(family: "Arial", size: 11pt);

\Component BoxBlock(x: Distance = 0px, y: Distance = 0px) {
    \Rect(x, y, width: 20px, height: 20px, color: #2563eb)
}

\Text(x: 0, y: 0, width: 200px) {
    Inline prose with \BoxBlock inside.
}
```

```text
Compile error: Block component 'BoxBlock' cannot be placed inside \Text; only plain text, \Span, and \InlineBox are allowed (8:23)
```

## Authoring `\Span` Components

A **`\Span`** wraps inline prose (and other nested `\Span` or `\InlineBox` children) inside a `\Text` block or bare prose flow. Instead of painting its own box, a `\Span` contributes style overrides—such as a derived `\env font`, highlight `bg`, `color`, `underline`, or `baseline_shift`—that the text shaper flattens into continuous inline glyph runs.

Because a `\Span` is flattened into the enclosing paragraph's glyph run, it can start near the end of one line and wrap cleanly onto the next, and nested spans compose naturally (for example, `\Bold { \Italic { ... } }` inherits both `weight: 700` and `italic: true` via `\Font(font: parent.font, ...)`).

```dt
\use std:layout/VStackStretch
\use std:text/Bold
\use std:text/Italic

\env font = \Font(family: "Georgia", size: 11pt, line_height: 17pt, color: #1e293b);

// Custom \Span with highlight background and accent text color
\Span Highlight(env font: Font, bg: Color = #fef08a, color: Color = #854d0e) {
    \Children
}

// Custom \Span deriving a smaller shifted font
\Span Sub(env font: Font) {
    \env font = \Font(font: parent.font, size: parent.font.size * 0.72);
    \let baseline_shift = self.font.size * 0.25;
    \Children
}

\VStackStretch(x: 0, y: 0, width: 320px, gap: 10px) {
    Spans compose and wrap seamlessly: \Bold{bold}, \Italic{italic},
    \Bold{\Italic{bold italic}}, chemical formulas like H\Sub{2}O, and
    \Highlight{highlighted phrases that break cleanly across line boundaries}.
}
```

<img src="images/inline_components/example_1.png" alt="Example 1" width="358" height="127">

### Post-Shaping Output Ports on `\Span`

Every `\Span` instance also exposes read-only **post-shaping output ports**—`x`, `y`, `width`, `height`, and `baseline`—computed once the enclosing paragraph finishes line breaking. Binding a span with `\let` lets block-level elements outside the paragraph align directly to a word or footnote marker deep inside flowing prose—such as baseline-aligned margin sidenotes:

```dt
\use std:layout/VStackStretch
\use std:text/Bold
\use std:text/Sup

\env font = \Font(family: "Georgia", size: 10.5pt, line_height: 16pt, color: #1e293b);
\let note_font = \Font(family: "Arial", size: 8.5pt, line_height: 12.5pt, color: #1e3a8a);

\let col = \VStackStretch(x: 0, y: 0, width: 220px, gap: 10px) {
    Every span exposes its post-shaping baseline once the paragraph wraps.\let n1 = \Sup { [1] }
    External boxes can wire their own \Bold{baseline} directly to that marker without
    introducing a layout cycle.
};

// Margin sidenote aligned to n1.baseline!
\Rect(
    x: col.right + 14px,
    y: note.top - 6px,
    width: 148px,
    height: note.height + 12px,
    color: #eff6ff,
    border_color: #bfdbfe,
    border_width: 1px,
    radius: 6px
)
\let note = \Text(
    x: col.right + 22px,
    baseline: n1.baseline,
    width: 132px,
    font: note_font
) {
    \Bold{[1]} Wired directly to n1.baseline in the same single DAG pass.
};
```

<img src="images/inline_components/example_2.png" alt="Example 2" width="418" height="153">

## Authoring `\InlineBox` Components

An **`\InlineBox`** is an atomic 2D component that can flow inline inside `\Text` (just like a single glyph that never splits across lines) *and* can also be placed standalone inside block containers like `\HStack`.

Inside `\Text`, an `\InlineBox` participates in a clean **two-way DAG contract** with the text shaper:

1. **Before line breaking (bottom-up into the shaper):** the `\InlineBox` computes its intrinsic `width`, `height`, and optional `baseline_offset` (distance from its top edge to where the surrounding text's baseline should sit; defaults to `height`). Crucially, these three ports must *not* depend on `x` or `y`.
2. **After line breaking (top-down back out):** the text shaper places the box on its line and feeds the resolved `x` and `y` coordinates back into the `\InlineBox` so its internal `\Rect`, `\Text`, or `\Image` primitives paint at the exact right position.

Here is a custom `\InlineBox` keyboard-shortcut badge (`\Kbd`) used both inline inside wrapping prose and standalone inside an `\HStack`:

```dt
\use std:layout/VStackStretch
\use std:layout/HStack

\env font = \Font(family: "Arial", size: 10.5pt, line_height: 18pt, color: #1e293b);

\InlineBox Kbd(
    env font: Font,
    x: Distance,
    y: Distance,
    pad_x: Distance = 6px,
    pad_y: Distance = 2.5px
) {
    \let kbd_font = \Font(font: font, family: "Courier New", size: 0.85em, weight: 700, color: #0f172a);

    \Rect(
        x: x,
        y: y,
        width: width,
        height: height,
        color: #f1f5f9,
        border_color: #cbd5e1,
        border_width: 1px,
        radius: 4px
    )

    \let label = \Text(x: x + pad_x, y: y + pad_y, font: kbd_font) {
        \Children
    };

    \alias width = label.width + 2 * pad_x;
    \alias height = label.height + 2 * pad_y;
    \alias baseline_offset = pad_y + label.baseline_offset;
}

\VStackStretch(x: 0, y: 0, width: 320px, gap: 12px) {
    Press \Kbd{Cmd} + \Kbd{Shift} + \Kbd{P} to open the command palette,
    or \Kbd{Esc} to dismiss it at any time.

    \HStack(gap: 6px) {
        \Kbd{Cmd}
        \Kbd{Option}
        \Kbd{I}
    }
}
```

<img src="images/inline_components/example_3.png" alt="Example 3" width="356" height="97">

## Standard Text Components (`std:text/*`)

The standard library provides ready-to-use inline spans, inline boxes, and structured lists under `std:text/`:

| Component | Import | Kind | Description |
| :--- | :--- | :--- | :--- |
| **`Bold`** | `std:text/Bold` | `\Span` | Sets `weight` (`700` by default) while preserving inherited font properties. |
| **`Italic`** | `std:text/Italic` | `\Span` | Enables `italic: true` while preserving inherited font properties. |
| **`Code`** | `std:text/Code` | `\Span` | Monospace span (`0.9x` size, default `bg: #e9e9e9`, `color: #0f172a`). |
| **`SmallCaps`** | `std:text/SmallCaps` | `\Span` | Enables `small_caps: true` while preserving inherited font properties. |
| **`Sup`** | `std:text/Sup` | `\Span` | Superscript span (`0.75x` size with upward `baseline_shift`). |
| **`InlineImage`** | `std:text/InlineImage` | `\InlineBox` | Aspect-preserving raster/SVG image flowing inline inside text (same 3 sizing overloads as `\Image`, plus `baseline_offset`). |
| **`List` / `Item`** | `std:text/List` | `\Component` | Hanging-indent bulleted (`BulletType.Bullet`) or numbered (`BulletType.Number`) lists that auto-measure the widest marker across all items. |
| **`Link` / `LinkStyle`** | `std:text/Link` | `\Span` / `\Component` | Interactive hypertext links with hover/focus state styling. |

Here is a compact example combining `Bold`, `Italic`, `Code`, `SmallCaps`, `Sup`, `InlineImage`, and `List`:

```dt
\use std:layout/VStackStretch
\use std:text/Bold
\use std:text/Italic
\use std:text/Code
\use std:text/SmallCaps
\use std:text/Sup
\use std:text/InlineImage
\use { List, Item, BulletType } from std:text/List

\env font = \Font(family: "Georgia", size: 10.5pt, line_height: 16pt, color: #1e293b);

\VStackStretch(x: 0, y: 0, width: 340px, gap: 12px) {
    Combine \Bold{bold}, \Italic{italic}, \SmallCaps{Small Caps},
    \Code{\\Span}, superscripts\Sup{2}, and inline vector icons like
    \InlineImage(src: "../../examples/alice/images/asterism_star.svg", height: 11pt, baseline_offset: 10pt)
    directly in prose.

    \List(inset: 22px, item_gap: 8px, gap: 6px, bullet_type: BulletType.Number) {
        \Item { Automatic marker alignment via \Code{max(children.bullet_width)}. }
        \Item { Multi-line items wrap cleanly along the hanging indent without overlapping the marker. }
    }
}
```

<img src="images/inline_components/example_4.png" alt="Example 4" width="376" height="174">

## Anchors & Hyperlinks

DirectedType supports both **internal document navigation** (jumping to sections in the viewer, scrolling a specific `ScrollView` pane, or emitting clickable internal links in PDFs) and **external URLs** (`https://...`, `mailto:...`).

### `\Anchor` & `\AnchorScope`

* **`\Anchor(name: ...)`** marks a named navigation destination at its `(x, y)` position. It can stand alone (`\Anchor(name: "top")`) or wrap a heading or section (`\Anchor(name: "intro") { ... }`), forwarding its child's bounds. It also accepts optional `outline_title` and `outline_level` ports for PDF bookmarks.
* **`\AnchorScope(name: ...)`** creates a hierarchical namespace (like filesystem directories) so reusable components can define local anchor names without colliding globally. It exposes its resolved canonical `path: String`.

Inside an `\AnchorScope(name: "chapter1")`, an `\Anchor(name: "intro")` registers at `/chapter1/intro`. Links inside the same scope can target it relatively (`url: "#intro"`), while links anywhere in the document can target it by full path (`url: "#/chapter1/intro"`).

### `\Link` & `\LinkStyle`

Import `Link` and `LinkStyle` from `std:text/Link`. `\Link` is a `\Span` with two overloads:

1. **String URL (`url: String`):**
   * External URLs (`"https://..."`) open in the system browser (or emit a PDF URI annotation).
   * Internal fragment URLs (`"#intro"`, `"#/chapter1/intro"`) scroll smoothly to the matching `\Anchor`.
2. **Typed Anchor Reference (`to: Anchor`):**
   * Wire directly to a `\let` anchor node (`\Link(to: sec_intro) { ... }`), verified at compile time so renaming or deleting an anchor never leaves a dangling link!

By default, internal links scroll the root `window`. Pass **`view: my_scroll_view`** to target a specific `std:layout/ScrollView` pane instead (useful for sidebars or split-pane documentation viewers).

Style links across your document by setting `\env link_style` with **`\LinkStyle`**, which provides both a 3-port uniform overload (`color`, `underline`, `bg`) and a 9-port interactive overload (`color`, `underline`, `bg`, `hover_*`, `focused_*`):

```dt
\use std:layout/VStackStretch
\use { Link, LinkStyle } from std:text/Link

\env font = \Font(family: "Arial", size: 10.5pt, line_height: 16pt, color: #1e293b);

\env link_style = \LinkStyle(
    color: #2563eb,
    underline: true,
    bg: #00000000,
    hover_color: #1d4ed8,
    hover_underline: true,
    hover_bg: #dbeafe80,
    focused_color: #1e40af,
    focused_underline: true,
    focused_bg: #dbeafe
);

\let pill_link = \LinkStyle(color: #7c3aed, underline: false, bg: #ede9fe);

\VStackStretch(x: 0, y: 0, width: 340px, gap: 10px) {
    \AnchorScope(name: "guide") {
        \let intro = \Anchor(name: "intro") {
            \Text(font: \Font(size: 13pt, weight: 700, color: #0f172a)) { 1. Introduction }
        };
    }

    Jump to \Link(url: "#/guide/intro") { Section 1 by path },
    follow a \Link(to: intro) { typed Anchor reference }, or visit an
    \Link(url: "https://example.com", link_style: pill_link) { external URL }.
}
```

<img src="images/inline_components/example_5.png" alt="Example 5" width="376" height="96">

---

Now that you can build rich inline text flows and navigation, we'll move into DirectedType's expressive power tools—starting with first-class expressions as properties (`\Expr`).
