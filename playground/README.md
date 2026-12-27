# DirectedType Browser Playground

A client-side WebAssembly playground that runs the full DirectedType compiler, DAG layout engine, Parley text shaper, standard & Material interactive components, and `vello_cpu` 2D rasterizer directly in the browser—with zero server compute.

## Build & Run Locally

1. Ensure the `wasm32-unknown-unknown` target is installed via `rustup`:
   ```sh
   rustup target add wasm32-unknown-unknown
   ```
2. Build the release `.wasm` module and copy it into `playground/web/`:
   ```sh
   cargo build-playground
   ```
   *(Pass `--debug` for faster debug builds during development: `cargo build-playground --debug`.)*
3. Serve `playground/web/` from any static HTTP server:
   ```sh
   python3 -m http.server 8080 --directory playground/web
   ```
4. Open <http://localhost:8080> in your browser.

## Local Storage & Loading Code via URL

Documents are stored in browser `localStorage` (`dt_playground_files_v1`) and seeded with starter files on first load. Use the top-right file switcher to switch, create (`+ New`), rename, or delete saved files, and **Save** (`Cmd/Ctrl+S`) to persist changes.

Opening a URL with `#code=` or `?src=` opens a new unsaved document without overwriting your saved files; clicking **Save** prompts for a filename to store it:

1. **`#code=<deflate-raw-base64url>`**: Raw-DEFLATE compressed UTF-8 source encoded as unpadded base64url in the URL fragment (never sent to the server; also responds to live `hashchange` updates). In browser DevTools you can generate one via `await dtEncodeCodeHash(source)`.
2. **`?src=<url>`**: Fetches a `.dt` file from a relative, same-origin, or CORS-enabled `http`/`https` URL (e.g. `?src=/examples/demo.dt` or a `raw.githubusercontent.com` URL).

## Fonts

Browsers do not expose raw OS font binaries to WebAssembly for privacy/fingerprinting reasons, so `playground/web/fonts/` ships a bundled open-source variable font pair (`Inter` + `JetBrains Mono`) registered into Parley's `FontContext` at boot.

## Layout & Architecture

* `playground/src/lib.rs`: C-ABI WebAssembly exports (`pg_register_font`, `pg_compile`, `pg_resize`, `pg_set_scroll`, `pg_render`, `pg_pointer_event`, `pg_tick`) with zero external bindgen CLI requirements.
* `playground/build.rs`: Embeds `components/material/*.dt` into the virtual filesystem alongside `std:` so Material widgets work out of the box.
* `playground/web/`: Split-pane editor, HiDPI `<canvas>` backed by `vello_cpu`, and a stacked transparent overlay `<canvas>` prepared for text-selection highlights, carets, and inspector overlays.
