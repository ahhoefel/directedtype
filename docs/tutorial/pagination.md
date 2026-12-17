# Page Layout & Multi-Page Pagination

- [Pagination Primitives](#pagination-primitives)
- [Composable Cross-Page Buckets](#composable-cross-page-buckets)
- [Running Headers, Footers & Two-Sided Spreads](#running-headers-footers--two-sided-spreads)
- [Footnotes & Sidenotes](#footnotes--sidenotes)
  - [Transactional Footnote Packing](#transactional-footnote-packing)
  - [Baseline-Aligned Non-Overlapping Sidenotes](#baseline-aligned-non-overlapping-sidenotes)
- [PDF Outlines & Navigation (\Bookmark)](#pdf-outlines--navigation-bookmark)
- [Authoring with Book.dt & Article.dt](#authoring-with-bookdt--articledt)
- [Single-Source Screen + Print (window.is_print)](#single-source-screen--print-windowis_print)

DirectedType treats print publishing as a first-class target alongside interactive screen applications. Rather than bolting CSS print stylesheets onto a single infinite scroll view, DirectedType models every page as a declarative component inside a **`\PagedFlow`**—giving you full DAG control over margins, running headers, two-sided spreads, bottom-anchored footnotes, margin sidenotes, and PDF outlines.

## Pagination Primitives

Five built-in primitives form the pagination kernel:

| Primitive | Role | Key Ports |
| :--- | :--- | :--- |
| **`\PagedFlow`** | Paginates flowing children across generated page instances. | `page` *(page template node)*, `orphans: Integer = 2`, `widows: Integer = 2`, `gap: Distance = 0px`, `start_page: Integer = 1`; outputs `end_page`, `page_count`. |
| **`page`** *(ambient inside page template)* | Exposes per-page metadata and predecessor links. | `page.number`, `page.count`, `page.is_first`, `page.is_last`, `page.is_odd`, `page.is_even`, `page.is_recto`, `page.is_verso`, `page.prev`, `page.width`, `page.height`, `page.dpi`. |
| **`\FlowBody`** | Marks the rectangular region inside a page template where flowing content lands. | `width`, `height`, `x`, `y`. |
| **`\PageBreak`** | Forces an explicit break inside a `\PagedFlow`. | `to: Break = Break.Page` (`Break.Auto`, `Break.Page`, `Break.Recto`, `Break.Verso`). |
| **`\Pagination`** | Per-element breakability and keep-together rules (passed via `pagination:` on any primitive or component). | `breakable: Boolean = false` *(defaults `true` on `\Text`)*, `keep_with_next: Boolean = false`, `break_before: Break = Break.Auto`. |

When prose crosses the bottom of `\FlowBody`, the pagination engine slices `\Text` blocks line by line across page boundaries while honoring `orphans` (minimum lines left at the bottom of a page) and `widows` (minimum lines carried onto the top of the next page). Setting `pagination: \Pagination(breakable: false, keep_with_next: true)` on headings ensures titles never strand alone at the bottom of a page.

```dt
\Component SimplePage(
    width: Distance = 8.5in,
    height: Distance = 11in,
    x: Distance = page.left,
    y: Distance = page.top,
    env font: Font
) {
    \Rect(x, y, width, height, color: #ffffff)

    // Region where flowing children are paginated
    \FlowBody(
        x: x + 1in,
        y: y + 1in,
        width: width - 2in,
        height: height - 2in
    )

    // Centered page folio at the bottom
    \let folio = \Text(
        x: x + (width - folio.width) / 2,
        y: y + height - 0.6in,
        font: \Font(font: font, size: 9pt, color: #64748b)
    ) { \(page.number) / \(page.count) };
}

\env font = \Font(family: "Georgia", size: 11pt, line_height: 16pt, color: #1e293b);

\PagedFlow(page: \SimplePage(), gap: 12pt) {
    First flowing paragraph in a paginated document.

    \PageBreak(to: Break.Page)

    This paragraph starts cleanly on page two.
}
```

## Composable Cross-Page Buckets

Traditional publishing tools hard-code running headers, footnotes, and margin notes inside the layout engine. DirectedType instead exposes **four composable kernel primitives** so any document class can define its own cross-page mechanics in ordinary `.dt` code:

* **`\PageValue()`** — a single-valued per-page bucket (for example, the chapter title starting on a page).
* **`\PageList()`** — an ordered multi-valued per-page bucket (for example, all footnotes or sidenotes referenced on a page).
* **`\Deposit(into: bucket) { \Payload(...) }`** — placed anywhere inside flowing content (even inline inside `\Text`); deposits its single payload element into `bucket` for whichever page the deposit ultimately lands on.
* **`\Collect(from: list_bucket[page])`** — placed inside a container in the page template; materializes every payload deposited into `list_bucket` on the current `page`.

To inspect a `\PageValue` inside a page template, index it by `page`:

* `bucket[page].has_value` — `Boolean` indicating whether a deposit landed on `page`.
* `bucket[page].value` — the deposited payload node (so you can read `chapter_meta[page].value.title`).

## Running Headers, Footers & Two-Sided Spreads

Because pages evaluate sequentially from page `1` to `N`, any public **`\alias`** exported by a page template can be read from the previous page via **`page.prev`**—rolling running chapter titles forward across pages cleanly without cycles!

Here is the exact pattern used in `components/document/Book.dt`:

```dt
// Inside BookPage:
\let is_verso = two_sided && page.is_verso;
\let body_x = is_verso ? (x + margin_outer) : (x + margin_inner);

// Exported via `\alias` (not `\let`) so the next page can read `page.prev.running_chapter`
\let has_chapter_start = chapter_meta[page].has_value;
\alias running_chapter: String = has_chapter_start
    ? chapter_meta[page].value.title
    : (page.prev ? page.prev.running_chapter : "");

// Suppress running headers on chapter opener pages and before Chapter 1
\let show_header = !has_chapter_start && running_chapter != "";
```

Notice how cleanly every classic book-design rule falls out of ordinary DAG expressions:

* **Two-sided mirrored margins:** `page.is_verso` (even pages) places `margin_outer` on the left and `margin_inner` along the right spine; `page.is_recto` (odd pages) mirrors them.
* **Recto chapter openings:** `\Chapter` sets `pagination: \Pagination(breakable: true, break_before: Break.Recto)`, advancing to an odd right-hand page automatically.
* **Opener-page suppression:** `!has_chapter_start` hides the running header on the first page of each chapter while still updating `running_chapter` for page `N + 1`.
* **Total page counts (`page.count`):** Forward references like `page.count` and `target.page` (for Table of Contents entries) converge automatically in a fixed-point pagination pass.

## Footnotes & Sidenotes

### Transactional Footnote Packing

In a book page template, the bottom footnote container wraps `\Collect(from: footnotes[page])`, and `\FlowBody`'s `height` shrinks dynamically by the footnote block's height plus its separator rule.

When a line containing a `\Footnote { ... }` callout lands on page `p`:

1. Its `\Deposit(into: footnotes)` adds the footnote entry to `footnotes[p]`.
2. `FlowBody.height` on page `p` contracts upward to make room for the footnote.
3. **Transactional rollback:** If that contraction pushes the callout line itself off the bottom of page `p`, the engine rolls back the deposit from page `p` and replays the line (and its footnote) cleanly onto page `p + 1`—guaranteeing a footnote never lands on a different page than its callout!

### Baseline-Aligned Non-Overlapping Sidenotes

In `Book.dt`, `\Sidenote` is an `\InlineBox` that deposits its text together with its inline `anchor_y: baseline` into `env sidenotes: PageList`. Inside the page template, `\SidenoteColumn` collects `sidenotes[page]` into the outer margin and positions each note with a single sibling recurrence:

```dt
\Children(
    x: x,
    width: width,
    y: prev ? max(self.target_y, prev.bottom + gap) : max(y, self.target_y)
)
```

Each sidenote aligns right to the baseline of its callout line in the prose, and whenever two callouts sit close together, the second note nudges cleanly downward to avoid overlapping the first.

## PDF Outlines & Navigation (`\Bookmark`)

Use **`\Bookmark(title: "...", level: 1)`** (either wrapping a heading/chapter or standalone) to emit hierarchical PDF outline bookmarks (table-of-contents sidebar entries in PDF readers). You can also add `outline_title` and `outline_level` directly on an `\Anchor`.

Internal `\Link(to: anchor)` and `\Link(url: "#name")` references automatically resolve to cross-page PDF destination annotations when exported with `cargo dt2pdf`.

## Authoring with `Book.dt` & `Article.dt`

For most publications, you don't need to build a page template from scratch—import **`std:document/Book`** (two-sided book with chapters, running headers, footnotes, and Tufte-style margin sidenotes) or **`std:document/Article`** (single-sided academic/technical paper):

```dt
\use std:Align
\use { Chapter, Footnote, Sidenote, Book } from std:document/Book

\env paragraph_style = \ParagraphStyle(align: Align.Justify, line_break: LineBreak.Optimal);

\Book(
    x: 0,
    y: 0,
    title: "Elements of Reactive Typography",
    two_sided: true,
    page_width: 8.5in,
    page_height: 11in,
    margin_inner: 0.9in,
    margin_outer: 2.3in,
    sidenote_width: 1.55in,
    show_total_pages: true
) {
    \Bookmark(title: "Chapter 1: Single-Pass Pagination")
    \Chapter(number: "1", title: "Single-Pass Pagination") {
        \Text(width: parent.width) {
            Every page in DirectedType is a declarative node.\Footnote(marker: "1") {
                Footnotes pack transactionally at the bottom of the page.
            } Margin commentary aligns to the callout line.\Sidenote(marker: "a") {
                Sidenotes collect in the outer margin without overlapping.
            }
        }
    }
}
```

For full-length publishing walkthroughs in the repository, see:

* **`examples/book_demo.dt`** — a multi-chapter editorial showcase exercising `\Book`, `\Chapter`, `\Footnote`, `\Sidenote`, `\Bookmark`, two-sided spreads, and total page counts.
* **`examples/alice/`** — a complete typeset Crown Octavo reproduction of *Alice's Adventures in Wonderland* (`alice.dt` + `AliceStyle.dt` + 12 chapters + 190 DPI wood engravings + Knuth–Plass justification).

## Single-Source Screen + Print (`window.is_print`)

Because `window.is_print` is `false` in the interactive viewer and `true` when compiling with `cargo dt2pdf`, a single `.dt` document can render as a responsive scrollable web/desktop layout on screen and switch to a paginated `\PagedFlow` or `\Book` for print using structural `\match`:

```dt
\match window.is_print {
    true => \Book(x: 0, y: 0, title: "Annual Report") { \ReportContent },
    false => \Pad(x: 0, y: 0, width: window.width, padding: 32px) {
        \MaxWidth(max_width: 760px) { \ReportContent }
    },
}
```

---

Now that we've covered the entire DirectedType language—from expressions and components to typography, reactivity, DOM transforms, and pagination—our final chapter tours the CLI tools and developer workflow (`viewer`, `dt2pdf`, `dtdoc`, and `docgen`).
