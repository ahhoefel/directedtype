# Reactive State, Events & Companion Components

- [The One-Way Pipeline](#the-one-way-pipeline)
- [Reactive State & Identity (\state & key;)](#reactive-state--identity-state--key)
  - [Component Keys (key;)](#component-keys-key)
- [Event Handler Ports](#event-handler-ports)
- [Writing Rust / WebAssembly Companions](#writing-rust--webassembly-companions)
  - [Handler Signatures & Context API](#handler-signatures--context-api)
  - [Building & Auto-Discovering .wasm Companions](#building--auto-discovering-wasm-companions)
- [UI Component Gallery (components/material/)](#ui-component-gallery-componentsmaterial)

So far, we have built declarative layouts, typography, structural switches, and transitions. To make an application truly interactive—counters, sliders, tabs, forms, or custom editors—DirectedType pairs declarative `.dt` markup with **companion logic** written in Rust (compiled to sandboxed WebAssembly `.wasm` or linked natively).

## The One-Way Pipeline

DirectedType keeps layout pure and deterministic by enforcing a strict **one-way pipeline**:

```text
Input Events ──▶ Companion Logic (Rust / WASM) ──▶ \state Mutations ──▶ Incremental DAG Re-evaluation ──▶ Pixels
```

1. **Input Events:** Pointer, scroll, focus, and keyboard events hit-test against the resolved scene and dispatch to the target component's companion handler.
2. **Companion Logic:** The Rust/WASM companion reads immutable port/state snapshots via `Context`, updates its own private fields, and queues `\state` mutations (or host actions such as pointer capture or callbacks).
3. **Incremental DAG Re-evaluation:** The engine applies all queued state mutations in one batch and re-evaluates only the dirty downstream nodes in the topological DAG—updating coordinates, text, structural `\match` branches, and `\Transition` targets.
4. **Pixels:** Vello re-records only dirty layers and presents the updated frame.

Because companion code never mutates layout coordinates imperatively, layout constraints can never drift out of sync with application state.

## Reactive State & Identity (`\state` & `key;`)

Declare reactive state inside a `\Component` (or at the document root) using **`\state`**. Both the static type and initial value are required:

```dt
\Component ToggleBox(x: Distance = 0px, y: Distance = 0px, initial: Boolean = false) {
    \state active: Boolean = initial;
    \state hovered: Boolean = false;

    \let fill = active ? #2563eb : (hovered ? #e2e8f0 : #f1f5f9);
    \Rect(x, y, width: 120px, height: 36px, radius: 8px, color: fill, cursor: "Pointer")
}

// Optional explicit key before `;` preserves companion state across DOM updates
\ToggleBox("theme-toggle"; x: 0, y: 0, initial: true)
```

### Component Keys (`key;`)

When DOM subtrees change (for example, across structural `\match` updates or dynamic lists), you can attach an explicit **component key** before a semicolon inside the element's parentheses:

* Single key: `\Counter("primary"; x: 0, y: 0, initial: 3)`
* Composite key: `\Row(group_id, item_id; ...)`

Keys give a component instance stable identity so its companion struct, `\state` values, and active `\Transition` animations survive structural updates cleanly.

## Event Handler Ports

Visual primitives (`\Rect`, `\Line`, `\Image`, `\Text`, `\Box`) and custom components accept event handler ports of type `Handler`. Binding `on_click: increment` wires the event to the `increment` method on the enclosing component's companion (or forwards a parent `Handler` parameter down to an inner hit-test surface):

| Event Port | Triggered When |
| :--- | :--- |
| `on_click` | Primary click completes inside the hit-test target. |
| `on_pointer_down` / `on_pointer_up` | Mouse button or touch press / release. |
| `on_pointer_move` | Pointer moves over the target (or anywhere while pointer capture is active—used for dragging sliders and scrollbars). |
| `on_pointer_enter` / `on_pointer_leave` | Pointer enters or exits the target's bounds (hover states). |
| `on_scroll` | Mousewheel or trackpad scroll gesture over the target. |
| `on_focus` / `on_blur` | Element gains or loses keyboard focus. |

Components can also declare custom callback ports of type `Handler = unset` (such as `on_change: Handler = unset` on `material:Slider` or `on_click: Handler = unset` on `material:Button`) so parent companions receive strongly typed payloads when child controls change.

## Writing Rust / WebAssembly Companions

A companion file sits right beside its `.dt` file with the same stem (for example, `examples/Counter.dt` and `examples/Counter.rs`). Guest companions depend on **`directedtype-guest`** and compile to standalone `wasm32-unknown-unknown` modules—running inside an isolated Wasmtime sandbox with zero filesystem or network access.

Here is the companion for `examples/Counter.dt`:

```rust
use directedtype_guest::prelude::*;

#[derive(Default, Debug)]
pub struct Counter {
    pub count: i32,
}

#[component]
impl Counter {
    pub fn on_mount(&mut self, ctx: &mut Context<'_>) {
        if let Some(initial) = ctx.get_port_integer("initial") {
            self.count = initial as i32;
        }
    }

    pub fn increment(&mut self, ctx: &mut Context<'_>) -> Result<(), DispatchError> {
        if self.count < 10 {
            self.count += 1;
            ctx.set_state("count", self.count);
        }
        Ok(())
    }

    pub fn decrement(&mut self, ctx: &mut Context<'_>) -> Result<(), DispatchError> {
        if self.count > 0 {
            self.count -= 1;
            ctx.set_state("count", self.count);
        }
        Ok(())
    }

    pub fn reset(&mut self, ctx: &mut Context<'_>) -> Result<(), DispatchError> {
        self.count = 0;
        ctx.set_state("count", 0i64);
        Ok(())
    }
}

export_component!(Counter);
```

### Handler Signatures & `Context` API

The `#[component]` procedural macro generates dispatch glue for methods in the `impl` block. Handler methods can take any of three signatures:

* `(&mut self, ctx: &mut Context<'_>) -> Result<(), DispatchError>`
* `(&mut self, event: &mut Event, ctx: &mut Context<'_>) -> Result<(), DispatchError>` (for reading pointer coordinates, mouse buttons, or scroll deltas)
* `(&mut self, payload: T, ctx: &mut Context<'_>) -> Result<(), DispatchError>` (for child callbacks passing typed values like `f64`, `i64`, `bool`, or `String` via `FromPayload`)

Key `Context` methods:

| Method | Purpose |
| :--- | :--- |
| `get_port_integer` / `float` / `distance` / `duration` / `bool` / `string` | Read resolved input port values on this component instance. |
| `get_state_*` | Read current `\state` values (e.g., syncing initial state in `on_mount`). |
| `set_state(name, value)` | Queue a reactive `\state` mutation applied in one batch when the handler returns (also supports `Timer` / `IndefiniteTimer` values). |
| `get_callback::<T>(port_name)` | Retrieve a typed `Option<Callback<T>>` bound by a parent; invoke with `cb.emit(ctx, payload)`. |
| `capture_pointer()` / `release_pointer()` | Capture pointer move/up events during drags (used by `Slider` and `ScrollView`). |
| `set_focus(target)` / `open_url(url)` / `scroll_to_node(target)` | Request host focus, external link navigation, or scrolling. |

### Building & Auto-Discovering `.wasm` Companions

Compile companion `.rs` files into sibling `.wasm` binaries using the workspace build task:

```bash
cargo build-wasm
```

When the viewer loads `Counter.dt`, it automatically discovers `Counter.wasm` alongside it, instantiates the sandboxed Wasmtime module, and routes every declared `Handler` method through it. (Standard-library components like `ScrollView` and `material:*` compile directly into the host binary with the exact same `#[component]` API.)

## UI Component Gallery (`components/material/`)

The **`material:`** package (`components/material/`) provides a full suite of interactive widgets built with `.dt` markup, `\Transition` animations, and Rust companions:

| Module | Exports | Highlights |
| :--- | :--- | :--- |
| `material:Palette` | `MaterialColor`, `material_primary`, `material_secondary`, `material_success`, `material_error`, `material_info`, `material_warning` | Material color tokens with `.main`, `.dark`, `.light`, and `.contrast_text`. |
| `material:Typography` | `H1`–`H6`, `Subtitle1`, `Subtitle2`, `Body1`, `Body2`, `Caption`, `Overline` | Pre-configured typographic scale components. |
| `material:Paper` & `Card` | `Paper`, `Card`, `CardHeader`, `CardContent`, `CardActions` | Elevated or outlined surfaces with elevation shadows. |
| `material:Button` | `Button`, `ButtonVariant` (`Contained`, `Outlined`, `Text`), `ButtonSize` | Hover, focus, press, disabled states, and `on_click`. |
| `material:Checkbox`, `Radio`, `Switch` | `Checkbox`, `Radio`, `Switch` | Interactive selection controls with smooth state transitions. |
| `material:Slider` | `Slider`, `SliderMark`, `SliderSize` | Pointer-captured draggable track with optional tick marks and value labels. |
| `material:Chip` & `Avatar` | `Chip`, `Avatar` | Compact tags, deletable chips, and circular/rounded avatars. |
| `material:Tabs`, `AppBar`, `List` | `Tabs`, `Tab`, `AppBar`, `Toolbar`, `List`, `ListItemButton` | Navigation bars, tab strips, and interactive lists. |

Here is a live render of several `material:` widgets composed together (run `cargo viewer examples/material_gallery.dt` to interact with the full gallery):

```dt
\use std:Align
\use std:layout/VStack
\use std:layout/HStack
\use { MaterialColor } from material:Palette
\use { Button, ButtonVariant, ButtonSize } from material:Button
\use { Chip, ChipVariant } from material:Chip
\use { Switch } from material:Switch
\use { Checkbox } from material:Checkbox
\use { Slider } from material:Slider

\VStack(x: 0, y: 0, gap: 14px) {
    \HStack(gap: 10px, align: Align.Center) {
        \Button(variant: ButtonVariant.Contained, size: ButtonSize.Small, color: MaterialColor.Primary) { Primary }
        \Button(variant: ButtonVariant.Outlined,  size: ButtonSize.Small, color: MaterialColor.Secondary) { Outlined }
        \Button(variant: ButtonVariant.Text,      size: ButtonSize.Small, color: MaterialColor.Success) { Text }
    }

    \HStack(gap: 12px, align: Align.Center) {
        \Switch(checked: true)
        \Checkbox(checked: true)
        \Chip(label: "Filled",   variant: ChipVariant.Filled, color: MaterialColor.Primary)
        \Chip(label: "Outlined", variant: ChipVariant.Outlined)
    }

    \Slider(width: 240px, value: 65)
}
```

<img src="images/reactive_state_and_companions/example_1.png" alt="Example 1" width="312" height="181">

---

Runtime companions react to *user events* after layout is built. Next, we'll look at a companion hook that runs *before* DAG expansion: `on_prepare` DOM transforms, which power auto-generated Tables of Contents and Bibliographies.
