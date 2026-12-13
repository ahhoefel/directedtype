# DirectedType (DTML) Design Document: Module Imports, Visibility & Package Boundaries

- **Status:** Proposed (Complete: Part 1 Imports & Visibility + Part 2 `dt.toml`, Pages, Assets & Bundles)
- **Topic:** Package-Rooted Module Imports (`\use`), Declaration-Level Visibility (`\export` / default internal / `\private`), `dt.toml` Manifest & JSON Schema, `\Window` Page Discovery, Reachability-Driven Asset/WASM Bundling, & Relocatable Deployment Bundles
- **Target Areas:** Lexer & Tokens (`src/token.rs`, `src/lexer.rs`), AST (`src/ast.rs`), Parser (`src/parser/mod.rs`, `src/parser/component.rs`), Module Resolution (`src/compiler/module.rs`), Package Manifest (`dt.toml`, `schemas/dt.toml.schema.json`), Build/Bundling (`build.rs`, `dt build`), Doc Generation (`src/compdoc.rs`), Tutorial (`docs/tutorial/modules_and_components.dt.md`)
- **Related Docs:** [`lexical-scoping.md`](./lexical-scoping.md), [`overloading.md`](./overloading.md), [`overload_intersection_typechecking.md`](./overload_intersection_typechecking.md), [`WASM.md`](./WASM.md)

---

## 1. Executive Summary & Problem Statement

DirectedType's current module system ([`src/compiler/module.rs`](../../src/compiler/module.rs)) resolves quoted string paths in two steps—relative to the importing file, then falling back to the process working directory—and imports all top-level symbols from a file on bare `\use "path.dt"`.

As DirectedType grows from a single repository into standalone documents, multi-page sites, and reusable component libraries, this design creates four core issues:

1. **`"components/"` leaks repository layout into user code:** Users must write `\use "components/layout/VStack.dt"`, conflating the core standard library (`layout/`, `text/`, `document/`), bundled UI kits (`material/`), and user project files under one path namespace. Outside the `directedtype` repository, a user has no `components/` folder on disk.
2. **Implicit working-directory fallback is fragile:** Falling back from file-relative lookup to process CWD silently changes meaning depending on where the CLI is invoked and allows local files to accidentally shadow standard library modules.
3. **Whole-file wildcard imports break symbol traceability:** Bare `\use "path.dt"` dumps every top-level definition from that file into scope. Readers cannot tell which import introduced a given symbol without opening each imported file, and auto-import / unused-import tooling cannot reason precisely about symbol provenance.
4. **Relative paths complicate hierarchical sites and projects:** In a multi-page site (`index.dt`, `products/dohickey.dt`), relative paths like `../../lib/styles.dt` drift with nesting depth and fail to express a shared package root.

### Core Design Principles

1. **100% Symbol-to-File Traceability:** Every unqualified symbol in a file is either a built-in language primitive, defined in the current file, or **explicitly named** in a `\use` declaration pointing to one exact `.dt` file. No wildcard imports, no directory modules, and no barrel/re-export flattening.
2. **1 File = 1 Module; Internal Structure = External Structure:** Libraries are structured on disk exactly as callers import them. If a library author wants shorter import paths, they move the defining files rather than adding re-export facades.
3. **Package-Rooted Paths Only:** All imports are anchored at a package root (either the current package `/` or a named package `pkg:`). Relative paths (`./`, `../`), quotes, and `.dt` suffixes are removed from `\use`.
4. **Visibility Lives in the Language:** Export boundaries are declared directly on definitions across `.dt` files rather than maintained in a separate central manifest table.
5. **`std` Is Simply a Built-In Package:** Standard library modules use the exact same `pkg:path` syntax (`std:layout/VStack`) as any external package (`material:Button`), with no special-case syntax.

---

## 2. Import Syntax & Semantics (`\use`)

DirectedType provides **exactly two** forms of `\use`:

```dt
// Form 1: Primary-symbol import — imports ONLY the single symbol matching the file stem
\use std:layout/VStack
\use std:layout/HStack as Row
\use material:Button
\use /components/Header

// Form 2: Explicit named import — imports ONLY the listed symbols from one file
\use { Pad, default_pad } from std:layout/Pad
\use { card_light, card_dark as dark_surface } from /theme/default
\use { Card, CardStyle } from material:Card
```

Trailing semicolons remain optional on both forms.

### 2.1 Grammar

```ebnf
UseDecl      := "\use" PrimaryUse ";"?
              | "\use" NamedUse ";"?

PrimaryUse   := ModulePath ("as" Ident)?
NamedUse     := "{" UseItem ("," UseItem)* ","? "}" "from" ModulePath
UseItem      := Ident ("as" Ident)?

ModulePath   := CurrentPkgPath | ExternalPkgPath
CurrentPkgPath  := "/" PathSegment ("/" PathSegment)*
ExternalPkgPath := PkgName ":" PathSegment ("/" PathSegment)*

PkgName      := [a-z][a-z0-9_-]*
PathSegment  := [A-Za-z_][A-Za-z0-9_-]*
```

#### Lexical & Structural Constraints on `ModulePath`
* **No quotes and no `.dt` suffix:** Every `ModulePath` resolves deterministically to `<root>/<seg1>/<seg2>/.../<stem>.dt`. Writing `.dt` is a parse/compile error with a fix hint.
* **No relative segments:** Leading `./`, `../`, or embedded `.` / `..` segments are rejected.
* **No trailing slash and no empty segments:** Paths such as `/components/` or `std:layout//VStack` are rejected.
* **No slash after `:`:** External packages use `pkg:path/File` (not `pkg:/path/File`). Because relative paths do not exist anywhere in the language, `pkg:` unambiguously anchors at the root of `pkg`.
* **Reserved package name `std`:** `std` always resolves to the compiler/runtime's embedded standard library package and cannot be shadowed by a user dependency.

### 2.2 Semantics of the Two Forms

#### Form 1: Primary-Symbol Import (`\use <path> [as <Alias>]`)
Form 1 is strict syntactic sugar for importing **only** the single symbol whose name equals the final path segment (the file stem):

```dt
\use std:layout/Pad          // Strictly equivalent to: \use { Pad } from std:layout/Pad
\use std:layout/HStack as Row // Strictly equivalent to: \use { HStack as Row } from std:layout/HStack
```

* **No hidden symbols enter scope:** If `std:layout/Pad.dt` exports both `Pad` and `default_pad`, `\use std:layout/Pad` imports **only** `Pad`. To also use `default_pad`, the caller switches to Form 2: `\use { Pad, default_pad } from std:layout/Pad`.
* **Missing stem symbol is a compile error:** If `/theme/default.dt` defines `card_light` and `card_dark` (and no symbol named `default`), then `\use /theme/default` fails with a diagnostic suggesting Form 2 (`\use { ... } from /theme/default`).
* **Overloaded components:** Importing a component name `Pad` imports *all* overloads of `Pad` defined in `Pad.dt` as a single component family (see §3.3).

#### Form 2: Explicit Named Import (`\use { ... } from <path>`)
Imports only the listed symbols from `<path>.dt`, binding each under its own name or its `as` alias.

* Duplicate symbol bindings within the same `\use` or across multiple `\use` declarations in the same file are rejected unless they refer to the exact same canonical definition under the same bound name (idempotent duplicate).
* Importing a symbol that collides with a top-level definition in the current file is a compile error (resolvable via `as`).

### 2.3 Intentionally Omitted Features
The following features are explicitly **not** included:
* **Wildcard imports** (`\use * from ...` or whole-file dumps) — breaks symbol-to-file traceability.
* **Qualified namespace imports** (`\use * as theme from ...` or `\use std:layout` → `\layout.VStack`) — keeps `\use` surface minimal and avoids markup prefix noise.
* **Directory / multi-file modules** — prevents ambiguity about which file in a directory defines a non-stem symbol (e.g. a lowercase `\let` inside a `PascalCase` component file).
* **Re-exports / barrel flattening** (`\export \use ...`) — preserves 1:1 correspondence between import paths and defining source files.

### 2.4 Hermeticity, Diamonds & Cycles (Preserved)
Existing module guarantees from [`src/compiler/module.rs`](../../src/compiler/module.rs) remain unchanged:
* **Hermetic (non-transitive) imports:** A module can only expose symbols defined directly inside that file. Its own `\use` declarations remain private to its implementation.
* **Idempotent diamond imports:** Two modules importing the same canonical symbol from the same file deduplicate cleanly without conflict.
* **Cyclic imports rejected:** Dependency cycles between `.dt` files produce an immediate cyclic-import compile error.

---

## 3. Declaration-Level Visibility

Visibility is declared directly on top-level definitions in `.dt` source files using three tiers, with **package-internal as the default**:

| Modifier | Visibility Tier | Same File | Same Package (`/...`) | External Packages (`pkg:...`) |
| :--- | :--- | :---: | :---: | :---: |
| `\export` | **Package-public** | Yes | Yes | Yes |
| *(none — default)* | **Package-internal** | Yes | Yes | **No** |
| `\private` | **File-private** | Yes | **No** | **No** |

### 3.1 Syntax & Applicable Declarations

Visibility modifiers precede any top-level named declaration:
* `\Component`, `\Span`, `\InlineBox`
* `\Enum`
* `\let`, `\env`, `\state`

```dt
// Example: Button.dt inside package `material`

// Package-public: importable by external users via `material:Button`
\export \Component Button(
    x: Distance = parent.left,
    y: Distance = parent.top,
    label: String,
    style: ButtonStyle = default_button_style
) {
    ...
}

\export \Component ButtonStyle(bg: Color, fg: Color, radius: Distance = 6px) {}
\export \let default_button_style = \ButtonStyle(bg: #2563eb, fg: #ffffff);

// Package-internal (default): usable by other files in `material` (e.g. `/Chip`), hidden externally
\Component ButtonSurface(width: Distance, height: Distance, color: Color) {
    ...
}

// File-private: only usable inside `Button.dt`
\private \let focus_ring_width = 2px;
```

### 3.2 Why Default Package-Internal?
* **Zero ceremony inside documents, apps, and sites:** Every file within a project can import `/components/Header` or `/theme/default` without annotating declarations with `\export`.
* **Deliberate public APIs for libraries:** Library authors explicitly mark their supported external surface with `\export`, preventing accidental leakage of internal helpers into downstream code while still allowing internal helpers to be shared freely across files within the library.
* **Mixed visibility per file:** A single component file can cleanly mix `\export` public components/styles, default package-internal helpers, and `\private` file-local constants.

### 3.3 Visibility Soundness Rules & Diagnostics
1. **Uniform visibility across component overloads:** If a file defines multiple overloads of the same component name (e.g., two `\Component PadIn(...)` definitions in `PadIn.dt`), **all** overloads of that component in the file must declare the exact same visibility tier. Mixing `\export` and package-internal overloads for the same name is a compile error, guaranteeing that internal and external callers always observe the identical overload set and overload-intersection port contract ([`overload_intersection_typechecking.md`](./overload_intersection_typechecking.md)).
2. **Top-level only:** `\export` and `\private` are only valid on top-level named declarations. Applying them to `\use`, `\assert`, top-level element instantiations, `\match`, or declarations inside a component body is a parse/compile error.
3. **Precise error diagnostics:** When an import fails a visibility check, the compiler distinguishes the cause:
   * Symbol does not exist in `<file>`.
   * Symbol `<name>` in `<file>` is `\private` and cannot be imported outside that file.
   * Symbol `<name>` in `<pkg>:<path>` is package-internal (not marked `\export`) and cannot be imported from outside package `<pkg>`.

---

## 4. Built-Ins, Standard Library (`std:`), & Package Boundaries

The four tiers of DirectedType code are now cleanly separated:

| Tier | Example | How Accessed | Source |
| :--- | :--- | :--- | :--- |
| **Language primitives** | `\Rect`, `\Text`, `\Font`, `\Window`, `\Image`, `\Page` | Implicit prelude (never imported) | Compiler intrinsics (documented in `components/lang/`) |
| **Standard library (`std:`)** | `\use std:layout/VStack`, `\use std:Align`, `\use std:text/Link` | `std:<path>` | Embedded in the compiler/viewer binary (zero disk lookup) |
| **External packages (`pkg:`)** | `\use material:Button`, `\use { Card } from material:Card` | `<pkg>:<path>` | Declared in the package root file |
| **Current package (`/`)** | `\use /components/Header`, `\use { card_light } from /theme/default` | `/<path>` | Resolved relative to the current package root |

### 4.1 Reorganizing Current `components/`
Under this model, the current repository's `components/` directory splits along its natural architectural boundaries:
* `components/lang/` → remains signature-only documentation stubs for implicit built-in primitives (cannot be imported).
* `components/{Align,Easing,Media}.dt`, `layout/`, `text/`, `document/`, `graphics/` → become the embedded **`std:`** package (`std:Align`, `std:layout/VStack`, `std:text/Link`, `std:document/Book`, `std:graphics/Arrow`), with public symbols marked `\export`.
* `components/material/` → becomes an independent first-party package **`material:`** (`material:Button`, `material:Card`, `material:Palette`, …), serving as the real-world testbed for external package resolution and companion WASM bundling.

### 4.2 Standalone (Manifest-Less) Files vs. Packages
* **Standalone files:** A single `.dt` file that only uses built-in primitives and `std:` compiles and renders with **no package root file** required. This keeps quick sketches, CLI one-offs, and embedded tutorial snippets zero-boilerplate.
* **Packages:** As soon as a `.dt` file uses a current-package import (`/...`) or an external package import (`pkg:...` other than `std:`), a package root is required. The compiler locates the nearest package root file by walking upward from the entry file's directory (or uses an explicit `--root` override for tooling and tests). If none is found, compilation fails with a clear diagnostic explaining that a package root file is required.

---

## 5. Compiler & Tooling Impact

### 5.1 AST & Parser (`src/ast.rs`, `src/parser/`)
* Add `Visibility` enum (`Private`, `Internal` [default], `Export`) to top-level `ComponentDef`, `EnumDef`, `LetBinding`, `EnvBinding`, and `StateBinding`.
* Replace `UseDeclaration.path: String` with a structured `ModulePath`:
  ```rust
  pub enum ModuleRoot {
      CurrentPackage,          // `/...`
      Package(String),         // `std:...`, `material:...`
  }

  pub struct ModulePath {
      pub root: ModuleRoot,
      pub segments: Vec<String>,
      pub span: Span,
  }
  ```
* Add `Token::Export` and `Token::Private` (lexed after `\`, matching `\let`, `\use`, `\Component`).
* Update `parse_use_declaration` to parse unquoted `ModulePath` segments and reject string literals / `.dt` suffixes with helpful migration diagnostics.

### 5.2 Module Resolution (`src/compiler/module.rs`)
* Replace `base_dir.join(raw_path)` + CWD fallback with a `PackageContext` / `ModuleResolver` that maps:
  * `ModuleRoot::Package("std")` → embedded stdlib filesystem (compiled into the binary)
  * `ModuleRoot::Package(name)` → dependency root registered by the package descriptor
  * `ModuleRoot::CurrentPackage` → current package root directory
* Enforce stem-only symbol resolution on Form 1 (`UseDeclaration::is_named() == false`), replacing whole-file symbol dumping.
* Enforce visibility checks based on whether the importing file and target file belong to the same package (`same_package: bool`).
* Enforce uniform visibility across all component overloads of the same name within a file.

### 5.3 Documentation & Tooling (`src/compdoc.rs`, `docs/tutorial/`)
* `dtdoc` renders package-qualified import paths (e.g. `\use std:layout/VStack`) and respects `\export` visibility when generating public package documentation.
* Update tutorial chapters (starting with [`docs/tutorial/modules_and_components.dt.md`](../tutorial/modules_and_components.dt.md)) and examples once implemented.
* Because every imported symbol is explicitly named, future compiler passes and LSP tooling can trivially implement exact unused-import warnings, deterministic import sorting, and one-click auto-import.

---

## 6. Package Manifest (`dt.toml`) & Schema

A DirectedType package is anchored by a `dt.toml` file at the package root. Because visibility, exports, pages, and web-server mount paths live outside the manifest, `dt.toml` remains deliberately minimal.

### 6.1 Manifest Format

```toml
[package]
name = "acme-site"        # Package identifier ([a-z][a-z0-9_-]*); optional if never depended on
version = "0.1.0"         # Semver; optional for private projects, required when published
dt_version = ">=0.1"      # Optional minimum DirectedType toolchain version
description = "..."       # Optional metadata (also: authors, license)
entry = "/alice"          # Optional default entry for `dt view` / `dt2pdf` when /index.dt is absent

[dependencies]
# Keys are the exact `pkg:` prefixes used in `\use pkg:...` and asset paths
material = { path = "../material" }
charts = "1.2.0"
icons = { git = "https://github.com/example/dt-icons", rev = "abc1234" }

[assets]
fonts = ["/fonts"]        # Optional package-rooted font directories (auto-discovered by Viewer & dt2pdf)

[companions]
cargo = "Cargo.toml"      # Optional; defaults to auto-discovering Cargo.toml beside dt.toml if present
```

* **Minimal package root:** An empty `dt.toml` (or `[package]` with just `name`) is valid when a project only needs a root anchor for `/...` imports.
* **Root discovery:** Starting from the entry `.dt` file's directory, the compiler/viewer walks upward looking for the nearest `dt.toml`. Tooling (`dtdoc`, tests, tutorial runners) may pass `--root <dir>` or `--no-manifest` to override discovery.
* **Strict schema & editor support:** The manifest structs in Rust derive `serde::Deserialize` with `#[serde(deny_unknown_fields)]` and `schemars::JsonSchema`, generating `schemas/dt.toml.schema.json` directly from the compiler types. TOML language servers (e.g. Taplo) consume this JSON Schema for validation and autocompletion.
* **Lockfile (`dt.lock`):** When remote/versioned dependencies are added, a machine-generated `dt.lock` beside `dt.toml` pins exact resolved versions and content hashes.

---

## 7. Unified Page Model (`\Window`), Internal Links, & Assets

DirectedType does not force rigid distinctions between a single-page document, a multi-page site, and a library. Every package follows one uniform set of rules:

### 7.1 Language-Native Page Discovery (`\Window`)
* **Page detection:** Any `.dt` file in the package containing a top-level `\Window` directive is a viewable page. Files without `\Window` (such as component definitions, enums, and themes) are pure modules and are never exposed as routes in a bundle.
* **Dev-only pages (`\Window(private: true)`):** `\Window` accepts an optional `private: Boolean = false` port. Pages with `\Window(private: true)` remain viewable during local development (`dt view`)—ideal for component galleries, test fixtures, and scratchpads inside a library—but are excluded from production bundles produced by `dt build`.
* **URL mapping (zero route config):**
  * `/index.dt` (when public) is served at both `<mount_root>` and `<mount_root>/index` (as well as `/index.dt`).
  * `/products/dohickey.dt` is served at `<mount_root>/products/dohickey` (omitting `.dt` cleanly).
  * A single-page site and a multi-page site are identical: a single-page site is simply a package containing one public `\Window` file.

### 7.2 Links & Asset URLs (Two Clean Modes)
Links (`\Link`) and image/media references (`\Image`, `\InlineImage`) support two unambiguous forms:

1. **Package-rooted paths** (no relative `./` or `../`, no `.dt` suffix on internal page links):
   * Current package: `/products/dohickey` (page link), `/products/dohickey.png` or `/assets/hero.png` (asset).
   * External package assets: `material:icons/check.png`.
   * **Compile-time verification:** Because package-rooted links and strongly typed `Path` literals are statically resolved, `dt build` catches broken internal links and missing images at compile time.
2. **External URLs & in-page anchors:**
   * `https://...` / `http://...` — passed through untouched to the viewer/network (not bundled).
   * `#anchor` / `#/scope/anchor` — in-page anchor navigation ([`anchors_and_internal_navigation.md`](./anchors_and_internal_navigation.md)).

### 7.3 Co-Located Assets & Reachability-Driven Bundling
Authors may place images and fonts **anywhere in the source tree**—either co-located alongside the `.dt` files that use them (`/products/dohickey.dt` + `/products/dohickey.png`) or in dedicated folders (`/assets/`, `/fonts/`).

To prevent accidental exposure of development files (`.rs` sources, `dt.toml`, `Cargo.toml`, `README.md`, scratch images, or assets used only by `\Window(private: true)` pages), `dt build` uses **reachability-driven bundling** rather than copying directories verbatim:

* **Images & media (`Path` literals):** Because DirectedType's `Path` type is strongly typed (not assembled from arbitrary runtime string concatenation), the compiler statically traces every `Path` literal reachable from public `\Window` pages—including across conditional branches and `\match` arms—and copies **only** those referenced assets into the bundle. External package assets (e.g. `material:icons/check.png`) are bundled into `_pkg/<pkg>/...` in the same way.
* **Fonts:** Only font files actually referenced by `\Font(...)` in public pages (resolved from `[assets].fonts` or explicit paths) are copied into `_fonts/` in the bundle.
* **Companion Rust / WASM:** Companion `.rs` source files and `Cargo.toml` are never shipped in the bundle. Instead, `dt build` compiles companion Rust code to `.wasm` and emits only the compiled `.wasm` modules actually instantiated by public pages into `_wasm/` (shared and cached across pages).

---

## 8. Deployable, Relocatable Bundles (`dt build`)

A deployable bundle is a **deployment unit**, not a monolithic download—visitors only fetch the specific page and assets they view.

### 8.1 Bundle Layout
`dt build` outputs a self-contained directory (suitable for any static web server such as nginx, Caddy, S3, or GitHub Pages) or a single `.dtpkg` archive (mountable by a DirectedType-aware server handler that serves individual entries on demand):

```text
dist/                          # Mount at ANY path, e.g. https://www.site.com/path/to/root/
├── index.dtb                  # Pre-linked compiled page for /index.dt (zero .dt import waterfalls)
├── products/
│   └── dohickey.dtb           # Pre-linked compiled page for /products/dohickey.dt
├── _wasm/
│   └── material.<hash>.wasm   # Compiled companion WASM (shared & HTTP-cached across all pages)
├── _fonts/
│   └── Inter.<hash>.woff2     # Bundled fonts (shared & HTTP-cached across all pages)
├── _pkg/
│   └── material/icons/check.<hash>.png  # Referenced assets from external packages
└── products/
    └── dohickey.<hash>.png    # Referenced assets (content-hashed for immutable HTTP caching)
```

*(Optionally, asset hashing can be disabled for human-readable paths when desired; content-hashed paths allow `Cache-Control: immutable` with zero stale-asset risk on redeploy because `.dtb` pages reference the emitted paths directly.)*

### 8.2 Selective Page Loading (Zero Import Waterfalls)
When a viewer visits `https://www.site.com/path/to/root/products/dohickey`:
1. It fetches **only** `products/dohickey.dtb`—all `\use` imports (`/lib/styles`, `/components/Header`, `material:Button`, `std:layout/VStack`) are already resolved, typechecked, and linked inside `dohickey.dtb` at build time.
2. It fetches **only** the images, fonts, and `_wasm/*.wasm` chunks referenced by `dohickey.dtb`, in parallel.
3. Navigating via `\Link` to `/index` fetches only `index.dtb` plus any uncached assets unique to that page; shared `_wasm/` and `_fonts/` files hit the HTTP cache.

### 8.3 Relocatable Webserver Mounting (Zero Base-URL Config)
Where a bundle is mounted (`https://www.site.com/path/to/root`) is strictly a **web server configuration concern** and never appears in `dt.toml`:

* Every compiled `.dtb` page records its relative depth to the package root (e.g., `index.dtb` stores `package_root = "."`; `products/dohickey.dtb` stores `package_root = ".."`).
* At runtime, the viewer resolves every package-rooted link (`/index`) and bundled asset against `page_url.join(package_root)`.
* Consequently, the exact same built bundle runs unmodified whether mounted at `https://www.site.com/`, mounted at `https://www.site.com/path/to/root/`, or opened offline from disk (`file:///.../dist/index.dtb`).

