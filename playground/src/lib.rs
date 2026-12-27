use std::cell::RefCell;
use std::path::Path;

use directedtype::compiler::expanded::NodeId;
use directedtype::compiler::module::VirtualResolver;
use directedtype::compiler::text::register_font_bytes_with_generics;
use directedtype::compiler::CompiledDocument;
use directedtype::component::{ComponentRegistry, ContextAction};
use directedtype::interaction::{Event, EventKind, Modifiers, MouseButton, Point};
use directedtype::parser::parse_document;
use directedtype::render::color::Rgba8;
use directedtype::render::cpu::{CpuRenderOptions, CpuRenderer};
use parley::fontique::GenericFamily;
use serde::Serialize;

mod embedded_material {
    include!(concat!(env!("OUT_DIR"), "/embedded_material.rs"));
}

const VIRTUAL_ROOT_DT_TOML: &str = r#"[package]
name = "playground"
version = "0.1.0"

[dependencies]
material = { path = "material" }
"#;

/// Build a virtual filesystem pre-populated with the `material:` package so playground snippets
/// can import both `std:*` and `material:*` without hitting disk.
pub fn build_virtual_resolver() -> VirtualResolver {
    let mut resolver = VirtualResolver::new();
    resolver.insert("dt.toml", VIRTUAL_ROOT_DT_TOML);
    for &(rel_path, contents) in embedded_material::EMBEDDED_MATERIAL_FILES {
        resolver.insert(format!("material/{rel_path}"), contents);
    }
    resolver
}

#[derive(Serialize)]
struct CompileResponse {
    ok: bool,
    error: Option<String>,
    warnings: Vec<String>,
    content_width: f64,
    content_height: f64,
    has_active_timers: bool,
}

#[derive(Serialize)]
struct InteractionResponse {
    dirty: bool,
    cursor: &'static str,
    has_active_timers: bool,
    content_width: f64,
    content_height: f64,
}

#[derive(Serialize)]
struct TickResponse {
    dirty: bool,
    has_active_timers: bool,
}

pub struct PlaygroundSession {
    compiled: Option<CompiledDocument>,
    renderer: CpuRenderer,
    registry: ComponentRegistry,
    resolver: VirtualResolver,
    scroll_x: f64,
    scroll_y: f64,
    window_width: f64,
    window_height: f64,
    hovered_path: Vec<NodeId>,
    captured_node: Option<NodeId>,
    last_result: Vec<u8>,
    pixel_buf: Vec<u8>,
}

impl Default for PlaygroundSession {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaygroundSession {
    pub fn new() -> Self {
        Self {
            compiled: None,
            renderer: CpuRenderer::new(),
            registry: ComponentRegistry::standard(),
            resolver: build_virtual_resolver(),
            scroll_x: 0.0,
            scroll_y: 0.0,
            window_width: 800.0,
            window_height: 600.0,
            hovered_path: Vec::new(),
            captured_node: None,
            last_result: Vec::new(),
            pixel_buf: Vec::new(),
        }
    }

    pub fn register_font(&mut self, bytes: Vec<u8>, role: u32) {
        let generics: &[GenericFamily] = match role {
            // Primary sans-serif font (also serves as fallback for system-ui / serif until a serif is loaded)
            1 => &[
                GenericFamily::SansSerif,
                GenericFamily::SystemUi,
                GenericFamily::UiSansSerif,
                GenericFamily::Serif,
            ],
            // Monospace font
            2 => &[GenericFamily::Monospace, GenericFamily::UiMonospace],
            // Serif font
            3 => &[GenericFamily::Serif, GenericFamily::UiSerif],
            _ => &[],
        };
        register_font_bytes_with_generics(bytes, generics);
        self.renderer.sync_fonts();
    }

    pub fn compile(&mut self, source: &str, width: f64, height: f64) -> String {
        self.window_width = width.max(1.0);
        self.window_height = height.max(1.0);
        self.hovered_path.clear();
        self.captured_node = None;

        let resp = match parse_document(source) {
            Err(err) => {
                self.compiled = None;
                CompileResponse {
                    ok: false,
                    error: Some(err.to_string()),
                    warnings: Vec::new(),
                    content_width: self.window_width,
                    content_height: self.window_height,
                    has_active_timers: false,
                }
            }
            Ok(doc) => match CompiledDocument::compile_with_registry(
                &doc,
                self.window_width,
                self.window_height,
                Path::new("."),
                &self.resolver,
                &self.registry,
            ) {
                Err(err) => {
                    self.compiled = None;
                    CompileResponse {
                        ok: false,
                        error: Some(err.to_string()),
                        warnings: Vec::new(),
                        content_width: self.window_width,
                        content_height: self.window_height,
                        has_active_timers: false,
                    }
                }
                Ok(mut compiled) => {
                    if self.scroll_x != 0.0 || self.scroll_y != 0.0 {
                        let _ = compiled.set_window_scroll(self.scroll_x, self.scroll_y);
                    }
                    let (cw, ch) = content_bounds(&compiled);
                    let warnings: Vec<String> =
                        compiled.warnings().iter().map(|w| w.to_string()).collect();
                    let has_active_timers = compiled.has_active_timers();
                    self.compiled = Some(compiled);
                    CompileResponse {
                        ok: true,
                        error: None,
                        warnings,
                        content_width: cw,
                        content_height: ch,
                        has_active_timers,
                    }
                }
            },
        };

        serde_json::to_string(&resp).unwrap_or_else(|_| "{\"ok\":false}".into())
    }

    pub fn resize(&mut self, width: f64, height: f64) -> String {
        self.window_width = width.max(1.0);
        self.window_height = height.max(1.0);
        let resp = if let Some(compiled) = self.compiled.as_mut() {
            match compiled.resize_window(self.window_width, self.window_height) {
                Ok(_) => {
                    let (cw, ch) = content_bounds(compiled);
                    CompileResponse {
                        ok: true,
                        error: None,
                        warnings: Vec::new(),
                        content_width: cw,
                        content_height: ch,
                        has_active_timers: compiled.has_active_timers(),
                    }
                }
                Err(err) => CompileResponse {
                    ok: false,
                    error: Some(err.to_string()),
                    warnings: Vec::new(),
                    content_width: self.window_width,
                    content_height: self.window_height,
                    has_active_timers: false,
                },
            }
        } else {
            CompileResponse {
                ok: false,
                error: None,
                warnings: Vec::new(),
                content_width: self.window_width,
                content_height: self.window_height,
                has_active_timers: false,
            }
        };
        serde_json::to_string(&resp).unwrap_or_else(|_| "{\"ok\":false}".into())
    }

    pub fn set_scroll(&mut self, scroll_x: f64, scroll_y: f64) {
        self.scroll_x = scroll_x.max(0.0);
        self.scroll_y = scroll_y.max(0.0);
        if let Some(compiled) = self.compiled.as_mut() {
            let _ = compiled.set_window_scroll(self.scroll_x, self.scroll_y);
        }
    }

    pub fn render(&mut self, phys_w: u32, phys_h: u32, scale_factor: f64) -> &[u8] {
        let w = phys_w.clamp(1, u16::MAX as u32) as u16;
        let h = phys_h.clamp(1, u16::MAX as u32) as u16;
        let scale = if scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };

        if let Some(compiled) = self.compiled.as_ref() {
            let options = CpuRenderOptions {
                background: Some(Rgba8::from_rgba8(255, 255, 255, 255)),
                scale_factor: scale,
                scroll_offset: (self.scroll_x, self.scroll_y),
            };
            self.pixel_buf = self
                .renderer
                .render_to_rgba8(compiled.layout(), w, h, &options);
        } else {
            self.pixel_buf.clear();
            self.pixel_buf.resize(w as usize * h as usize * 4, 255);
        }
        &self.pixel_buf
    }

    /// Handles pointer/wheel interaction events from the browser canvas.
    ///
    /// `kind`:
    /// - `0` = PointerMove
    /// - `1` = PointerDown
    /// - `2` = PointerUp
    /// - `3` = Click
    /// - `4` = Scroll (wheel)
    /// - `5` = PointerLeave (canvas exit)
    pub fn pointer_event(
        &mut self,
        kind: u32,
        logical_x: f64,
        logical_y: f64,
        button_code: u32,
        mods_bits: u32,
        delta_x: f64,
        delta_y: f64,
    ) -> String {
        let Some(compiled) = self.compiled.as_mut() else {
            return serde_json::to_string(&InteractionResponse {
                dirty: false,
                cursor: "default",
                has_active_timers: false,
                content_width: self.window_width,
                content_height: self.window_height,
            })
            .unwrap();
        };

        let doc_pt = Point::new(logical_x + self.scroll_x, logical_y + self.scroll_y);
        let button = match button_code {
            1 => MouseButton::Middle,
            2 => MouseButton::Right,
            _ => MouseButton::Left,
        };
        let modifiers = Modifiers {
            shift: (mods_bits & 1) != 0,
            ctrl: (mods_bits & 2) != 0,
            alt: (mods_bits & 4) != 0,
            meta: (mods_bits & 8) != 0,
        };

        let mut dirty = false;

        // Canvas leave: fire PointerLeave on all currently hovered nodes
        if kind == 5 {
            for &node_id in &self.hovered_path {
                let mut ev = Event::new(
                    EventKind::PointerLeave,
                    doc_pt,
                    Point::default(),
                    modifiers,
                    node_id,
                )
                .with_bubble_path(vec![node_id]);
                if let Ok(changed) = compiled.dispatch_event(&mut ev) {
                    if !changed.is_empty() {
                        dirty = true;
                    }
                }
            }
            self.hovered_path.clear();
            let (cw, ch) = content_bounds(compiled);
            return serde_json::to_string(&InteractionResponse {
                dirty,
                cursor: "default",
                has_active_timers: compiled.has_active_timers(),
                content_width: cw,
                content_height: ch,
            })
            .unwrap();
        }

        let hit = compiled.layout().hit_test(doc_pt);

        // Update hover chain on move
        if kind == 0 {
            let new_path = hit.as_ref().map(|h| h.bubble_path.clone()).unwrap_or_default();
            for &old_id in &self.hovered_path {
                if !new_path.contains(&old_id) {
                    let mut ev = Event::new(
                        EventKind::PointerLeave,
                        doc_pt,
                        Point::default(),
                        modifiers,
                        old_id,
                    )
                    .with_bubble_path(vec![old_id]);
                    if let Ok(changed) = compiled.dispatch_event(&mut ev) {
                        if !changed.is_empty() {
                            dirty = true;
                        }
                    }
                }
            }
            for &new_id in &new_path {
                if !self.hovered_path.contains(&new_id) {
                    let mut ev = Event::new(
                        EventKind::PointerEnter,
                        doc_pt,
                        Point::default(),
                        modifiers,
                        new_id,
                    )
                    .with_bubble_path(vec![new_id]);
                    if let Ok(changed) = compiled.dispatch_event(&mut ev) {
                        if !changed.is_empty() {
                            dirty = true;
                        }
                    }
                }
            }
            self.hovered_path = new_path;
        }

        let ev_kind = match kind {
            0 => EventKind::PointerMove,
            1 => EventKind::PointerDown { button },
            2 => EventKind::PointerUp { button },
            3 => EventKind::Click { button },
            4 => EventKind::Scroll { delta_x, delta_y },
            _ => EventKind::PointerMove,
        };

        // Route to captured node if pointer capture is active (e.g. Slider drag)
        if let Some(cap_id) = self.captured_node {
            if matches!(kind, 0 | 2) {
                let local_pt = compiled
                    .layout()
                    .get_node(cap_id)
                    .map(|n| Point::new(doc_pt.x - n.rect.x, doc_pt.y - n.rect.y))
                    .unwrap_or_default();
                let mut ev = Event::new(ev_kind.clone(), doc_pt, local_pt, modifiers, cap_id)
                    .with_bubble_path(vec![cap_id]);
                if let Ok(changed) = compiled.dispatch_event(&mut ev) {
                    if !changed.is_empty() {
                        dirty = true;
                    }
                }
                if kind == 2 {
                    self.captured_node = None;
                }
            }
        } else if let Some(ref h) = hit {
            let mut ev = Event::new(
                ev_kind,
                h.global_point,
                h.local_point,
                modifiers,
                h.target,
            )
            .with_bubble_path(h.bubble_path.clone());
            if let Ok(changed) = compiled.dispatch_event(&mut ev) {
                if !changed.is_empty() {
                    dirty = true;
                }
            }
        }

        // Drain and execute emitted context actions (callbacks, pointer capture, focus)
        let actions = compiled.take_actions();
        for action in actions {
            match action {
                ContextAction::CapturePointer(id) => {
                    self.captured_node = Some(id);
                }
                ContextAction::ReleasePointer => {
                    self.captured_node = None;
                }
                other => {
                    if let Ok(changed) = compiled.execute_action(other) {
                        if !changed.is_empty() {
                            dirty = true;
                        }
                    }
                }
            }
        }

        let cursor = hit
            .as_ref()
            .map(|h| resolve_cursor(compiled, &h.bubble_path))
            .unwrap_or("default");
        let (cw, ch) = content_bounds(compiled);

        serde_json::to_string(&InteractionResponse {
            dirty,
            cursor,
            has_active_timers: compiled.has_active_timers(),
            content_width: cw,
            content_height: ch,
        })
        .unwrap()
    }

    pub fn tick(&mut self, dt_micros: f64) -> String {
        let Some(compiled) = self.compiled.as_mut() else {
            return "{\"dirty\":false,\"has_active_timers\":false}".into();
        };
        let dt = dt_micros.max(0.0).round() as i64;
        let dirty = if compiled.has_active_timers() && dt > 0 {
            compiled
                .advance_timers(dt)
                .map(|changed| !changed.is_empty())
                .unwrap_or(false)
        } else {
            false
        };
        serde_json::to_string(&TickResponse {
            dirty,
            has_active_timers: compiled.has_active_timers(),
        })
        .unwrap()
    }
}

fn content_bounds(compiled: &CompiledDocument) -> (f64, f64) {
    let layout = compiled.layout();
    let mut max_w = layout
        .get_value(NodeId::WINDOW, "width")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let mut max_h = layout
        .get_value(NodeId::WINDOW, "height")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    for node in &layout.nodes {
        if !node.active {
            continue;
        }
        if node.rect.width > 0.0 {
            max_w = max_w.max(node.rect.x + node.rect.width);
        }
        if node.rect.height > 0.0 {
            max_h = max_h.max(node.rect.y + node.rect.height);
        }
    }
    (max_w, max_h)
}

fn resolve_cursor(compiled: &CompiledDocument, bubble_path: &[NodeId]) -> &'static str {
    let layout = compiled.layout();
    for &id in bubble_path {
        if let Some(node) = layout.get_node(id) {
            if let Some(c) = node.properties.get("cursor").and_then(|v| v.as_str()) {
                return match c {
                    "pointer" | "Pointer" => "pointer",
                    "text" | "Text" => "text",
                    "grab" | "Grab" => "grab",
                    "grabbing" | "Grabbing" => "grabbing",
                    "not-allowed" | "NotAllowed" => "not-allowed",
                    "ew-resize" => "ew-resize",
                    "ns-resize" => "ns-resize",
                    _ => "default",
                };
            }
            if node.event_handlers.contains_key("on_click")
                || node.event_handlers.contains_key("on_pointer_down")
            {
                return "pointer";
            }
        }
    }
    "default"
}

// =============================================================================
// WebAssembly C-ABI exports (zero external bindgen CLI required)
// =============================================================================

thread_local! {
    static SESSION: RefCell<PlaygroundSession> = RefCell::new(PlaygroundSession::new());
}

fn store_result(json: String) -> u32 {
    SESSION.with(|s| {
        let mut s = s.borrow_mut();
        s.last_result = json.into_bytes();
        s.last_result.len() as u32
    })
}

#[no_mangle]
pub extern "C" fn pg_alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1));
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

#[no_mangle]
pub unsafe extern "C" fn pg_dealloc(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        let _ = Vec::from_raw_parts(ptr, 0, len.max(1));
    }
}

#[no_mangle]
pub unsafe extern "C" fn pg_register_font(ptr: *const u8, len: usize, role: u32) {
    if ptr.is_null() || len == 0 {
        return;
    }
    let slice = std::slice::from_raw_parts(ptr, len);
    let bytes = slice.to_vec();
    SESSION.with(|s| s.borrow_mut().register_font(bytes, role));
}

#[no_mangle]
pub unsafe extern "C" fn pg_compile(
    src_ptr: *const u8,
    src_len: usize,
    width: f64,
    height: f64,
) -> u32 {
    let src = if src_ptr.is_null() || src_len == 0 {
        ""
    } else {
        let slice = std::slice::from_raw_parts(src_ptr, src_len);
        std::str::from_utf8(slice).unwrap_or("")
    };
    let json = SESSION.with(|s| s.borrow_mut().compile(src, width, height));
    store_result(json)
}

#[no_mangle]
pub extern "C" fn pg_resize(width: f64, height: f64) -> u32 {
    let json = SESSION.with(|s| s.borrow_mut().resize(width, height));
    store_result(json)
}

#[no_mangle]
pub extern "C" fn pg_set_scroll(scroll_x: f64, scroll_y: f64) {
    SESSION.with(|s| s.borrow_mut().set_scroll(scroll_x, scroll_y));
}

#[no_mangle]
pub extern "C" fn pg_render(phys_w: u32, phys_h: u32, scale_factor: f64) -> *const u8 {
    SESSION.with(|s| {
        let mut s = s.borrow_mut();
        s.render(phys_w, phys_h, scale_factor).as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn pg_pointer_event(
    kind: u32,
    logical_x: f64,
    logical_y: f64,
    button_code: u32,
    mods_bits: u32,
    delta_x: f64,
    delta_y: f64,
) -> u32 {
    let json = SESSION.with(|s| {
        s.borrow_mut().pointer_event(
            kind,
            logical_x,
            logical_y,
            button_code,
            mods_bits,
            delta_x,
            delta_y,
        )
    });
    store_result(json)
}

#[no_mangle]
pub extern "C" fn pg_tick(dt_micros: f64) -> u32 {
    let json = SESSION.with(|s| s.borrow_mut().tick(dt_micros));
    store_result(json)
}

#[no_mangle]
pub extern "C" fn pg_result_ptr() -> *const u8 {
    SESSION.with(|s| s.borrow().last_result.as_ptr())
}

#[no_mangle]
pub extern "C" fn pg_result_len() -> usize {
    SESSION.with(|s| s.borrow().last_result.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_playground_session_compiles_std_and_material() {
        let mut session = PlaygroundSession::new();
        let src = r#"
            \use std:layout/VStack
            \use { Button, ButtonVariant } from material:Button

            \VStack(x: 20px, y: 20px, gap: 12px) {
                \Text(font: \Font(size: 20px, weight: 700, color: #0f172a)) {
                    Playground Smoke Test
                }
                \Button("ok_btn"; variant: ButtonVariant.Contained) { Click Me }
            }
        "#;
        let json = session.compile(src, 400.0, 300.0);
        assert!(json.contains("\"ok\":true"), "compile failed: {json}");
        let pixels = session.render(400, 300, 1.0);
        assert_eq!(pixels.len(), 400 * 300 * 4);
        // Should contain non-white pixels from rendered text and button
        assert!(
            pixels.chunks_exact(4).any(|px| px[0] < 240 || px[1] < 240 || px[2] < 240),
            "expected non-white rendered content"
        );
    }

    #[test]
    fn test_pointer_move_over_static_rect_is_not_dirty() {
        let mut session = PlaygroundSession::new();
        let src = r#"\Rect(x: 10px, y: 10px, width: 100px, height: 100px, color: #2563eb)"#;
        let compile_json = session.compile(src, 200.0, 200.0);
        assert!(compile_json.contains("\"ok\":true"));

        let move_json = session.pointer_event(0, 50.0, 50.0, 0, 0, 0.0, 0.0);
        assert!(
            move_json.contains("\"dirty\":false"),
            "moving over a static rect should not trigger a redraw: {move_json}"
        );
    }
}
