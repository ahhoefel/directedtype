# CLI Tools & Developer Workflow

- [Interactive Viewer (cargo viewer)](#interactive-viewer-cargo-viewer)
  - [Viewer Options](#viewer-options)
  - [Built-In DOM / DAG Inspector](#built-in-dom--dag-inspector)
- [Vector PDF Compiler (cargo dt2pdf)](#vector-pdf-compiler-cargo-dt2pdf)
  - [dt2pdf Options](#dt2pdf-options)
- [Component Reference Generator (cargo dtdoc)](#component-reference-generator-cargo-dtdoc)
  - [dtdoc Options](#dtdoc-options)
- [Tutorial & Doc Compiler (cargo docgen)](#tutorial--doc-compiler-cargo-docgen)
  - [Code Fence Directives](#code-fence-directives)
  - [Table of Contents & Multi-Page Navigation (docgen.toml)](#table-of-contents--multi-page-navigation-docgentoml)

DirectedType ships with four command-line tools configured as Cargo aliases in `.cargo/config.toml`—covering interactive development, print-ready vector PDF publishing, automatic API reference generation, and live-verified tutorial authoring:

| Command | Purpose |
| :--- | :--- |
| **`cargo viewer`** | Interactive GPU viewer with hot-reload, headless PNG rendering, DOM dump, and built-in DOM / DAG Inspector. |
| **`cargo dt2pdf`** | Vector PDF compiler with embedded fonts, images, internal/external links, and bookmarks. |
| **`cargo dtdoc`** | Automatic component reference PDF generator scanning `.dt` modules. |
| **`cargo docgen`** | Markdown + standalone HTML documentation compiler for `.dt.md` files (what builds this tutorial!). |
| **`cargo build-wasm`** | Compiles Rust companion `.rs` files into sibling `.wasm` binaries for sandboxed execution. |

## Interactive Viewer (`cargo viewer`)

`cargo viewer` compiles a `.dt` document, opens a native GPU-accelerated Vello window, and watches the `.dt` file (plus imported modules and referenced image assets) for live hot-reload on save:

```bash
# Open interactively at 1024x720
cargo viewer examples/book_demo.dt -w 1024 -h 720

# Render headlessly directly to a PNG image (ideal for CI or visual regression snapshots)
cargo viewer examples/demo.dt -o preview.png -w 800 -h 600

# Print the evaluated DOM tree and resolved coordinates to stdout and exit
cargo viewer examples/demo.dt --dump-dom
```

### Viewer Options

| Flag | Description |
| :--- | :--- |
| `-w, --width <INT>` | Initial viewport width in logical pixels (default: `800`). |
| `-h, --height <INT>` | Initial viewport height in logical pixels (default: `600`). |
| `-o, --output <PATH>` | Render headlessly to a PNG file and exit without opening a window. |
| `-d, --dump-dom` | Print the evaluated DOM tree to stdout and exit. |
| `--assert-level <LEVEL>` | Layout `\assert` verification mode: `off`, `geometric` *(default)*, `critical`, or `sample`. |
| `--strict-asserts` | Promote unverifiable layout assert warnings into hard errors. |
| `--assert-samples <N>` | Viewport sample count when using `--assert-level sample` (default: `9`). |
| `--assert-viewports <LIST>` | Extra comma-separated `WxH` viewports to verify (e.g., `320x480,1440x900`). |

### Built-In DOM / DAG Inspector

Click the **Inspect** toggle in the viewer's navigation bar to open the built-in **DOM & DAG Inspector** side panel:

* **Visual Element Picker:** Hover and click any primitive on the canvas to highlight its exact bounding box and select it in the DOM tree.
* **Live Property & Source Inspection:** Inspect every resolved port (`x`, `y`, `width`, `height`, `baseline`, `color`, `clip`, `\state`) alongside its authored equation.
* **Dependency Graph Navigation:** Click any property in the inspector detail pane to trace its upstream dependencies and downstream dependents across the DAG—making layout debugging and cycle/alignment investigations immediate.

## Vector PDF Compiler (`cargo dt2pdf`)

`cargo dt2pdf` compiles any `.dt` document (with `window.is_print` set to `true`) into a crisp, pure-vector PDF with embedded OpenType font subsets, lossless upright JPEG/PNG embedding, vector SVG paths, clickable internal/external links, and hierarchical `\Bookmark` outlines:

```bash
# Compile to examples/book_demo.pdf
cargo dt2pdf examples/book_demo.dt

# Deterministic PDF 2.0 build with strict internal anchor verification
cargo dt2pdf examples/alice/alice.dt -o alice.pdf --pdf-version 2.0 --deterministic --strict-links
```

### `dt2pdf` Options

| Flag | Description |
| :--- | :--- |
| `-o, --output <PATH>` | Output PDF path (defaults to `<input>.pdf`). |
| `--pdf-version <1.7\|2.0>` | Target PDF specification version (default: `1.7`). |
| `--compressed` / `--uncompressed` | Enable *(default)* or disable FlateDecode stream compression (handy when inspecting raw PDF operators). |
| `--width <PT>` / `--height <PT>` | Fallback page dimensions in PDF points for non-paginated documents. |
| `--deterministic` | Pin PDF metadata timestamps and IDs for byte-for-byte reproducible builds. |
| `--strict-links` | Fail compilation if any internal `#anchor` link is unresolved. |
| `--assert-level`, `--strict-asserts`, `--assert-samples`, `--assert-viewports` | Same layout `\assert` verification controls as `viewer`. |

## Component Reference Generator (`cargo dtdoc`)

`cargo dtdoc` scans `.dt` files or directories, extracts public `\Component`, `\Span`, `\InlineBox`, `\Enum`, `\env`, and `\let` signatures (including all overloads and parameter defaults), and generates a single internally-linked PDF reference manual complete with a Table of Contents and PDF outlines:

```bash
# Generate docs/components.pdf from components/ (default)
cargo dtdoc

# Document a custom package and also keep the generated .dt source
cargo dtdoc my_pkg/ -o my_pkg_ref.pdf --title "My UI Kit" --emit-dt my_pkg_ref.dt
```

### `dtdoc` Options

| Flag | Description |
| :--- | :--- |
| `[FILES_OR_DIRS...]` | One or more `.dt` files or directories to document (defaults to `components/`). |
| `-o, --output <PATH>` | Output PDF path (default: `docs/components.pdf`). |
| `--emit-dt <PATH>` | Also save the generated intermediate `.dt` document. |
| `--title <TITLE>` / `--subtitle <TEXT>` | Customize cover title and subtitle. |
| `--root <DIR>` | Base directory for resolving package imports (default: `.`). |
| `--pdf-version`, `--uncompressed`, `--deterministic` | Forwarded to the PDF backend. |
| `--no-strict-links` | Allow unresolved internal `#anchor` links (strict checking is on by default). |

## Tutorial & Doc Compiler (`cargo docgen`)

`cargo docgen` turns `.dt.md` Markdown templates into standard `.md` and standalone `.html` pages while **compiling and live-rendering** every annotated ```` ```dt ```` code block so documentation can never drift out of sync with the compiler:

```bash
# Compile all .dt.md files in docs/tutorial/
cargo docgen docs/tutorial

# Watch a chapter and recompile automatically on save
cargo docgen docs/tutorial/intro.dt.md --watch

# Emit HTML only, or Markdown only
cargo docgen docs/tutorial --html
cargo docgen docs/tutorial --md-only
```

### Code Fence Directives

Annotate any ```` ```dt ```` fence in a `.dt.md` file with a compilation mode and optional render attributes:

| Directive | Behavior |
| :--- | :--- |
| ```` ```dt ```` *(plain)* | Emitted verbatim without compiling. |
| ```` ```dt compiles ```` | Compiles the snippet and fails the build if it produces any error (no PNG rendered). |
| ```` ```dt compile-error ```` | Compiles the snippet, asserts that it **fails**, and embeds the compiler's exact error output beneath the code block. |
| ```` ```dt render ```` | Compiles and renders the snippet to a Retina PNG in `images/<doc>/` and embeds it in the generated `.md` and `.html`. |

Additional options on ```` ```dt render ```` fences:

* **Layout:** `side-by-side` (code left, render right), `hide-code` (image only—great for diagrams authored directly in DirectedType!), or stacked *(default)*.
* **Canvas & Framing:** `width=N`, `height=N`, `padding=N`, `no-crop-marks` / `crop-marks=true|false`, `bg=#rrggbb` / `bg=transparent`, `scale=2.0`, `name=slug`, `alt="..."`.
* **Hidden preamble lines:** Prefix setup lines with `# ` inside any compiled block (for example, `# \use std:layout/VStack`) to compile them without cluttering the displayed code snippet.

### Table of Contents & Multi-Page Navigation (`docgen.toml`)

* Place `<!-- toc -->` anywhere in a `.dt.md` file to expand an inline Table of Contents from its headings.
* Standalone `.html` output automatically includes a floating sidebar TOC (disable with `--no-sidebar`).
* Drop a **`docgen.toml`** manifest in your documentation folder to define cross-page sidebar navigation across all chapters and external reference links (such as `../components.pdf`):

```toml
title = "DirectedType Tutorial"

[[sections]]
title = "Part I: Core Language & Layout"
pages = [
  "intro.dt.md",
  "values_and_expressions.dt.md",
]

[[sections]]
title = "Reference"
pages = [
  { title = "Component Reference (PDF)", path = "../components.pdf" },
]
```

---

You now have the full tour of DirectedType—from the single-pass DAG model, types, modules, visual primitives, and Knuth–Plass typography to `\Expr`, structural `\match`, animations, Rust/WASM companions, `on_prepare` transforms, multi-page pagination, and CLI tooling. For quick lookups of component signatures and ports, consult the [Component Reference (PDF)](../components.pdf) or run `cargo dtdoc`.
