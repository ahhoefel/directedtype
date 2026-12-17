# DOM Transforms & Prepare Hooks (`on_prepare`)

- [Static DOM Rewriting Before Expansion](#static-dom-rewriting-before-expansion)
- [The PrepareContext & Transaction API](#the-preparecontext--transaction-api)
  - [Querying & Reading the Component DOM](#querying--reading-the-component-dom)
  - [Mutating the Component DOM](#mutating-the-component-dom)
- [Case Studies from the Standard Library](#case-studies-from-the-standard-library)
  - [1. Auto-Generated TableOfContents (components/document/TableOfContents.rs)](#1-auto-generated-tableofcontents-componentsdocumenttableofcontentsrs)
  - [2. Bibliography & Citation Resolution (components/document/Bibliography.rs)](#2-bibliography--citation-resolution-componentsdocumentbibliographyrs)

In [Reactive State, Events & Companion Components](reactive_state_and_companions.html), companion methods ran *after* layout in response to user input, mutating `\state` values inside a fixed component tree.

Some document features, however, need to inspect the whole document and **generate or rewrite DOM nodes before expansion and layout ever begin**—for example, scanning all headings to build a Table of Contents, or parsing a BibTeX file to number inline `\Cite` markers and populate a sorted `References` section. For those tasks, DirectedType provides the **`on_prepare`** companion hook and the transactional Component DOM API.

## Static DOM Rewriting Before Expansion

Every document flows through two distinct tree phases:

```text
Source (.dt) ──▶ Component DOM ──▶ on_prepare hooks (transactional rewrites) ──▶ DAG Expansion & Layout ──▶ Pixels / PDF
```

| Use `on_prepare` (DOM Transform) When… | Use `\state` / `\match` (Runtime Reactive) When… |
| :--- | :--- |
| The structure depends on the document's authored markup or static assets (headings, citations, indexes, syntax-highlighted code blocks). | The structure or styling changes dynamically in response to clicks, hovers, drags, or viewport resizes. |
| You need to query across the entire document tree (`query_by_tag`) and synthesize an arbitrary number of children or wrapper nodes (`\Anchor`, `\TocEntry`, `\BibEntry`). | The set of possible subtrees is known at compile time and driven by interactive state or `window.width`. |
| The generated markup should participate natively in DAG expansion, pagination, and PDF link generation. | You want sub-millisecond incremental re-evaluation on every user interaction. |

All `on_prepare` edits execute inside a **transactional** DOM layer (`DomTransaction`) with a transform budget to prevent runaway infinite rewrites: if any hook returns an error, its mutations roll back cleanly and report a compile-time diagnostic.

## The `PrepareContext` & `Transaction` API

To opt a Rust/WASM companion into pre-expansion rewriting, add an `on_prepare` method inside its `#[component]` block:

```rust
#[component]
impl MyTransform {
    pub fn on_prepare(&mut self, ctx: &mut PrepareContext<'_>) -> Result<(), DispatchError> {
        let me = ctx.self_handle();
        let targets = ctx.query_by_tag(None, &["Section", "H1"])?;
        // Inspect ports, wrap nodes, or append synthesized children...
        Ok(())
    }
}
```

### Querying & Reading the Component DOM

`PrepareContext` identifies every node with an opaque generational **`NodeHandle`** and exposes read-only tree queries:

| Method | Description |
| :--- | :--- |
| `self_handle()` | Returns the `NodeHandle` of the component instance being prepared. |
| `roots()` / `parent(node)` / `children(node)` / `siblings(node)` | Navigate the pre-expansion Component DOM hierarchy. |
| `ancestors(node)` | Returns the ancestor chain of `node` (useful for avoiding self-recursion, e.g., skipping headings inside a TOC). |
| `query_by_tag(scope, &[...])` | Pre-order scan for all elements matching any of the given tag names (`scope: None` scans the entire document). |
| `tag_name(node)` | Returns the element's tag name (such as `"Chapter"`, `"Cite"`, `"Anchor"`). |
| `get_port_literal(node, port)` | Reads a statically authored literal port value (`String`, `Integer`, `Float`, `Boolean`, etc.). |
| `get_subtree_text(node)` | Collects the plain text inside `node`'s subtree (ideal for extracting heading titles). |
| `document_links(scope)` | Summarizes all `\Anchor` and `\Link` nodes in `scope`. |
| `read_asset(path)` | Reads a sandboxed document-relative asset file (such as a `.bib` file) via the compiler's `FileResolver`. |

### Mutating the Component DOM

All structural edits go through the active `Transaction` behind `PrepareContext`:

| Method | Description |
| :--- | :--- |
| `create_element(tag, key, ports)` | Allocates a new component node with optional key and literal ports. |
| `create_text(text, ports)` / `set_text(node, text)` | Creates a `\Text` node or replaces an element's text content. |
| `parse_fragment(dtml)` | Parses a `.dt` markup snippet directly into DOM nodes. |
| `append_child(parent, child)` / `insert_before(parent, before, child)` | Inserts generated children into a container. |
| `remove_child(parent, child)` / `replace_child(parent, old, new)` | Removes or replaces an existing node in place (for example, turning `\Cite` into `\Link`). |
| `wrap_node(target, wrapper)` | Replaces `target` in its parent with `wrapper` and moves `target` inside `wrapper` (for example, wrapping a heading in an `\Anchor`). |
| `set_port_literal(node, port, val)` / `remove_port(node, port)` | Sets or removes a literal port on a node. |
| `set_port_node_ref(node, port, target_handle)` | Wires a typed node reference port—such as `\Link(to: anchor)` or `\TocEntry(target: anchor)`—directly to another DOM node! |

## Case Studies from the Standard Library

Two built-in publishing components demonstrate how cleanly `on_prepare` composes with the rest of DirectedType's DAG and typography engine:

### 1. Auto-Generated `TableOfContents` (`components/document/TableOfContents.rs`)

When you drop `\TableOfContents` into a document, its `on_prepare` hook:

1. Reads `max_depth` (default `2`) via `ctx.get_port_literal(toc_handle, "max_depth")`.
2. Calls `ctx.query_by_tag(None, &["Chapter", "Section", "H1", "H2", "H3"])` to collect all headings in document order, skipping any inside `toc_handle` via `ctx.ancestors(heading)`.
3. Extracts each heading's `title` and `number` ports (falling back to `ctx.get_subtree_text(heading)`).
4. Checks whether the heading is already wrapped in an `\Anchor`; if not, creates a deterministic slugged `\Anchor(name: "toc-...")` and calls `ctx.wrap_node(heading, anchor)`.
5. Creates a `\TocEntry(number, title, level)`, wires its typed `target` port to the anchor via `ctx.set_port_node_ref(entry, "target", anchor)`, and appends it to `\TableOfContents`.

Inside `TableOfContents.dt`, each `\TocEntry` simply renders `\Link(to: target) { \(display_title) }`, a hairline dot/rule leader `\Line`, and `\Link(to: target) { \(target.page) }`—so clickable links and cross-page numbers work automatically with zero manual plumbing!

### 2. `Bibliography` & Citation Resolution (`components/document/Bibliography.rs`)

`\Bibliography` (`std:document/Bibliography`) resolves inline `\Cite(key: "...")` spans against either an external BibTeX file (`src: "refs.bib"`, read safely via `ctx.read_asset`) or an inline `data:` string:

1. Parses the BibTeX entries (`author`, `title`, `journal`/`booktitle`, `year`).
2. Scans the document with `ctx.query_by_tag(None, &["Cite"])` to collect cited keys in order of first appearance (or sorts alphabetically when `sort: "alpha"`).
3. For each cited reference, creates an `\Anchor(name: "bib-<key>")` wrapping a `\BibEntry(label: "[1]", author, title, venue, year)` and appends it to `\Bibliography`.
4. Replaces every `\Cite(key: "...")` node in place using `ctx.replace_child(parent, cite_handle, link)` with a clickable `\Link(to: target_anchor) { [1] }`.

Here is how `\Bibliography` and `\Cite` look in an article document (the generated `\BibEntry` and `\Link` components are imported so the rewritten nodes resolve in scope):

```dt
\use std:document/Article
\use { Cite, BibEntry, Bibliography } from std:document/Bibliography
\use std:text/Link

\Article(
    x: 0,
    y: 0,
    title: "Reactive Typesetting",
    page_width: 8.5in,
    page_height: 11in,
    font: \Font(family: "Georgia", size: 11pt, line_height: 15pt)
) {
    \Text(width: parent.width) {
        Optimal paragraph breaking was introduced by Knuth and Plass \Cite(key: "knuth81"),
        building on digital typography concepts later collected in The TeXbook \Cite(key: "knuth84").
        Re-citing an earlier source reuses the same number \Cite(key: "knuth81").
    }

    \Bibliography(
        title: "References",
        sort: "citation",
        data: "@article{knuth81, author={D. E. Knuth and M. F. Plass}, title={Breaking Paragraphs into Lines}, journal={Software: Practice and Experience}, year={1981}} @book{knuth84, author={D. E. Knuth}, title={The TeXbook}, journal={Addison-Wesley}, year={1984}}"
    )
}
```

---

Now that we've seen how `on_prepare` generates Tables of Contents and Bibliographies, let's look at DirectedType's multi-page pagination engine—turning flowing documents into print-ready books, articles, running headers, footnotes, sidenotes, and PDFs.
