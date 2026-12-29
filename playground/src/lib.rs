use std::cell::RefCell;
use std::path::Path;

use directedtype::compiler::expanded::NodeId;
use directedtype::compiler::graph::VarId;
use directedtype::compiler::module::VirtualResolver;
use directedtype::compiler::text::register_font_bytes_with_generics;
use directedtype::compiler::CompiledDocument;
use directedtype::component::{ComponentRegistry, ContextAction};
use directedtype::interaction::{Event, EventKind, Modifiers, MouseButton, Point};
use directedtype::parser::parse_document;
use directedtype::render::color::Rgba8;
use directedtype::render::cpu::{CpuRenderOptions, CpuRenderer};
use directedtype::selection::{ClickGranularity, DocumentSelection, SelectionMove, SelectionRect};
use parley::fontique::GenericFamily;
use serde::Serialize;

mod embedded_material {
    include!(concat!(env!("OUT_DIR"), "/embedded_material.rs"));
}

const VIRTUAL_ROOT_DT_TOML: &str = r#"[package]
name = "playground"
version = "0.1.0"

[dependencies]
material = { path = "components/material" }
"#;

/// Build a virtual filesystem pre-populated with the `material:` package so playground snippets
/// can import both `std:*` and `material:*` without hitting disk.
pub fn build_virtual_resolver() -> VirtualResolver {
    let mut resolver = VirtualResolver::new();
    resolver.insert("dt.toml", VIRTUAL_ROOT_DT_TOML);
    for &(rel_path, contents) in embedded_material::EMBEDDED_MATERIAL_FILES {
        resolver.insert(format!("components/material/{rel_path}"), contents);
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
    scroll_x: f64,
    scroll_y: f64,
    max_scroll_x: f64,
    max_scroll_y: f64,
    has_active_timers: bool,
    selection_rects: Vec<SelectionRect>,
}

#[derive(Serialize)]
struct InteractionResponse {
    dirty: bool,
    selection_changed: bool,
    cursor: &'static str,
    has_active_timers: bool,
    content_width: f64,
    content_height: f64,
    scroll_x: f64,
    scroll_y: f64,
    max_scroll_x: f64,
    max_scroll_y: f64,
    open_url: Option<String>,
    selection_rects: Vec<SelectionRect>,
}

#[derive(Serialize)]
struct TickResponse {
    dirty: bool,
    has_active_timers: bool,
    scroll_x: f64,
    scroll_y: f64,
    max_scroll_x: f64,
    max_scroll_y: f64,
    selection_rects: Vec<SelectionRect>,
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
    pressed_node: Option<(NodeId, MouseButton)>,
    captured_node: Option<NodeId>,
    active_selection: Option<DocumentSelection>,
    is_selecting_text: bool,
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
            pressed_node: None,
            captured_node: None,
            active_selection: None,
            is_selecting_text: false,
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
        self.pressed_node = None;
        self.captured_node = None;
        self.active_selection = None;
        self.is_selecting_text = false;

        let resp = match parse_document(source) {
            Err(err) => {
                self.compiled = None;
                CompileResponse {
                    ok: false,
                    error: Some(err.to_string()),
                    warnings: Vec::new(),
                    content_width: self.window_width,
                    content_height: self.window_height,
                    scroll_x: 0.0,
                    scroll_y: 0.0,
                    max_scroll_x: 0.0,
                    max_scroll_y: 0.0,
                    has_active_timers: false,
                    selection_rects: Vec::new(),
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
                        scroll_x: 0.0,
                        scroll_y: 0.0,
                        max_scroll_x: 0.0,
                        max_scroll_y: 0.0,
                        has_active_timers: false,
                        selection_rects: Vec::new(),
                    }
                }
                Ok(compiled) => {
                    self.compiled = Some(compiled);
                    self.clamp_and_sync_scroll();
                    let (cw, ch, max_sx, max_sy) = self.scroll_bounds();
                    let compiled_ref = self.compiled.as_ref().unwrap();
                    let warnings: Vec<String> = compiled_ref
                        .warnings()
                        .iter()
                        .map(|w| w.to_string())
                        .collect();
                    CompileResponse {
                        ok: true,
                        error: None,
                        warnings,
                        content_width: cw,
                        content_height: ch,
                        scroll_x: self.scroll_x,
                        scroll_y: self.scroll_y,
                        max_scroll_x: max_sx,
                        max_scroll_y: max_sy,
                        has_active_timers: compiled_ref.has_active_timers(),
                        selection_rects: Vec::new(),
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
                    self.clamp_and_sync_scroll();
                    let (cw, ch, max_sx, max_sy) = self.scroll_bounds();
                    CompileResponse {
                        ok: true,
                        error: None,
                        warnings: Vec::new(),
                        content_width: cw,
                        content_height: ch,
                        scroll_x: self.scroll_x,
                        scroll_y: self.scroll_y,
                        max_scroll_x: max_sx,
                        max_scroll_y: max_sy,
                        has_active_timers: self
                            .compiled
                            .as_ref()
                            .is_some_and(|c| c.has_active_timers()),
                        selection_rects: self.current_selection_rects(),
                    }
                }
                Err(err) => CompileResponse {
                    ok: false,
                    error: Some(err.to_string()),
                    warnings: Vec::new(),
                    content_width: self.window_width,
                    content_height: self.window_height,
                    scroll_x: self.scroll_x,
                    scroll_y: self.scroll_y,
                    max_scroll_x: 0.0,
                    max_scroll_y: 0.0,
                    has_active_timers: false,
                    selection_rects: Vec::new(),
                },
            }
        } else {
            CompileResponse {
                ok: false,
                error: None,
                warnings: Vec::new(),
                content_width: self.window_width,
                content_height: self.window_height,
                scroll_x: 0.0,
                scroll_y: 0.0,
                max_scroll_x: 0.0,
                max_scroll_y: 0.0,
                has_active_timers: false,
                selection_rects: Vec::new(),
            }
        };
        serde_json::to_string(&resp).unwrap_or_else(|_| "{\"ok\":false}".into())
    }

    /// Sets the outer viewport scroll offset directly (e.g. from dragging a viewport scrollbar),
    /// clamping to active scroll bounds and returning updated scroll metrics as JSON.
    pub fn set_scroll(&mut self, scroll_x: f64, scroll_y: f64) -> String {
        let old_x = self.scroll_x;
        let old_y = self.scroll_y;
        self.scroll_x = scroll_x;
        self.scroll_y = scroll_y;
        self.clamp_and_sync_scroll();
        let dirty = (self.scroll_x - old_x).abs() > 0.001 || (self.scroll_y - old_y).abs() > 0.001;
        let (_, _, max_sx, max_sy) = self.scroll_bounds();
        serde_json::to_string(&TickResponse {
            dirty,
            has_active_timers: self
                .compiled
                .as_ref()
                .is_some_and(|c| c.has_active_timers()),
            scroll_x: self.scroll_x,
            scroll_y: self.scroll_y,
            max_scroll_x: max_sx,
            max_scroll_y: max_sy,
            selection_rects: self.current_selection_rects(),
        })
        .unwrap()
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

    /// Handles pointer and wheel interaction events from the browser canvas.
    ///
    /// `kind`:
    /// - `0` = PointerMove
    /// - `1` = PointerDown
    /// - `2` = PointerUp (synthesizes `Click` matching `viewer.rs` capture/ancestor rules)
    /// - `4` = Scroll (wheel; `delta_y > 0` scrolls up / content down, matching winit/ScrollView)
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
        if self.compiled.is_none() {
            return serde_json::to_string(&InteractionResponse {
                dirty: false,
                selection_changed: false,
                cursor: "default",
                has_active_timers: false,
                content_width: self.window_width,
                content_height: self.window_height,
                scroll_x: 0.0,
                scroll_y: 0.0,
                max_scroll_x: 0.0,
                max_scroll_y: 0.0,
                open_url: None,
                selection_rects: Vec::new(),
            })
            .unwrap();
        }

        let doc_pt = Point::new(logical_x + self.scroll_x, logical_y + self.scroll_y);
        let button = match button_code {
            1 => MouseButton::Middle,
            2 => MouseButton::Right,
            _ => MouseButton::Left,
        };
        let modifiers = decode_modifiers(mods_bits);

        let mut dirty = false;
        let mut selection_changed = false;
        let mut open_url: Option<String> = None;

        // Canvas leave: fire PointerLeave on all currently hovered nodes
        if kind == 5 {
            let prev_hovered = std::mem::take(&mut self.hovered_path);
            for node_id in prev_hovered {
                let mut ev = Event::new(
                    EventKind::PointerLeave,
                    doc_pt,
                    Point::default(),
                    modifiers,
                    node_id,
                )
                .with_bubble_path(vec![node_id]);
                let (d, url) = self.dispatch_and_drain(&mut ev);
                dirty |= d;
                if url.is_some() {
                    open_url = url;
                }
            }
            return self.make_interaction_response(dirty, false, "default", open_url);
        }

        let hit = self.compiled.as_ref().unwrap().layout().hit_test(doc_pt);

        match kind {
            // PointerMove
            0 => {
                if self.is_selecting_text {
                    if let (Some(sel), Some(compiled)) =
                        (self.active_selection, self.compiled.as_ref())
                    {
                        let next_sel = self
                            .renderer
                            .shaped_texts()
                            .extend_document_selection(sel, doc_pt, compiled.layout());
                        self.active_selection = Some(next_sel);
                        selection_changed = true;
                    }
                    return self.make_interaction_response(false, selection_changed, "text", None);
                }

                if let Some(cap_id) = self.captured_node {
                    if let Some((local_pt, bubble)) = self.node_local_and_bubble(cap_id, doc_pt) {
                        let mut ev = Event::new(
                            EventKind::PointerMove,
                            doc_pt,
                            local_pt,
                            modifiers,
                            cap_id,
                        )
                        .with_bubble_path(bubble);
                        let (d, url) = self.dispatch_and_drain(&mut ev);
                        dirty |= d;
                        if url.is_some() {
                            open_url = url;
                        }
                    }
                } else {
                    let new_path = hit
                        .as_ref()
                        .map(|h| h.bubble_path.clone())
                        .unwrap_or_default();
                    let old_path = self.hovered_path.clone();

                    for &old_id in &old_path {
                        if !new_path.contains(&old_id) {
                            let mut ev = Event::new(
                                EventKind::PointerLeave,
                                doc_pt,
                                Point::default(),
                                modifiers,
                                old_id,
                            )
                            .with_bubble_path(vec![old_id]);
                            let (d, url) = self.dispatch_and_drain(&mut ev);
                            dirty |= d;
                            if url.is_some() {
                                open_url = url;
                            }
                        }
                    }
                    for &new_id in &new_path {
                        if !old_path.contains(&new_id) {
                            let mut ev = Event::new(
                                EventKind::PointerEnter,
                                doc_pt,
                                Point::default(),
                                modifiers,
                                new_id,
                            )
                            .with_bubble_path(vec![new_id]);
                            let (d, url) = self.dispatch_and_drain(&mut ev);
                            dirty |= d;
                            if url.is_some() {
                                open_url = url;
                            }
                        }
                    }
                    self.hovered_path = new_path;

                    if let Some(ref h) = hit {
                        let mut ev = Event::new(
                            EventKind::PointerMove,
                            h.global_point,
                            h.local_point,
                            modifiers,
                            h.target,
                        )
                        .with_bubble_path(h.bubble_path.clone());
                        let (d, url) = self.dispatch_and_drain(&mut ev);
                        dirty |= d;
                        if url.is_some() {
                            open_url = url;
                        }
                    }
                }
            }

            // PointerDown
            1 => {
                // Focus the nearest focusable ancestor (or clear focus if clicking empty/unfocusable area)
                let focus_target = hit.as_ref().and_then(|h| {
                    let layout = self.compiled.as_ref()?.layout();
                    h.bubble_path.iter().copied().find(|&id| {
                        layout.get_node(id).is_some_and(|n| {
                            if let Some(v) = n.properties.get("tabindex").and_then(|t| t.as_f64()) {
                                return v >= 0.0;
                            }
                            n.event_handlers.contains_key("on_focus")
                        })
                    })
                });
                if let Some(compiled) = self.compiled.as_mut() {
                    if let Ok(changed) = compiled.set_focused_node(focus_target) {
                        if !changed.is_empty() {
                            dirty = true;
                        }
                    }
                }

                let interactive_hit = hit.as_ref().is_some_and(|h| {
                    let compiled = self.compiled.as_ref().unwrap();
                    has_interactive_pointer_handler(compiled, &h.bubble_path)
                });

                if let Some(ref h) = hit {
                    self.pressed_node = Some((h.target, button));
                    let mut ev = Event::new(
                        EventKind::PointerDown { button },
                        h.global_point,
                        h.local_point,
                        modifiers,
                        h.target,
                    )
                    .with_bubble_path(h.bubble_path.clone());
                    let (d, url) = self.dispatch_and_drain(&mut ev);
                    dirty |= d;
                    if url.is_some() {
                        open_url = url;
                    }
                } else {
                    self.pressed_node = None;
                }

                // Begin document-wide text selection on left press when no interactive control owns the hit.
                // `delta_x` carries optional multi-click count (0 or 1 = char, 2 = word, 3+ = paragraph).
                if button == MouseButton::Left {
                    let consumed_by_control =
                        interactive_hit || self.captured_node.is_some() || dirty;
                    if !consumed_by_control {
                        let click_count = (delta_x.round() as i32).max(1);
                        let granularity = match click_count {
                            1 => ClickGranularity::Character,
                            2 => ClickGranularity::Word,
                            _ => ClickGranularity::Paragraph,
                        };

                        if click_count == 1 && modifiers.shift && self.active_selection.is_some() {
                            if let (Some(existing), Some(compiled)) =
                                (self.active_selection, self.compiled.as_ref())
                            {
                                let extended = self
                                    .renderer
                                    .shaped_texts()
                                    .extend_document_selection(existing, doc_pt, compiled.layout());
                                self.active_selection = Some(extended);
                                self.is_selecting_text = true;
                                self.pressed_node = None;
                                selection_changed = true;
                            }
                        } else if granularity != ClickGranularity::Character {
                            let multi_sel = self.compiled.as_ref().and_then(|c| {
                                self.renderer.shaped_texts().selection_from_click(
                                    doc_pt,
                                    granularity,
                                    c.layout(),
                                )
                            });
                            if let Some(sel) = multi_sel {
                                self.active_selection = Some(sel);
                                self.is_selecting_text = true;
                                self.pressed_node = None;
                                selection_changed = true;
                            } else if self.active_selection.take().is_some() {
                                self.is_selecting_text = false;
                                selection_changed = true;
                            }
                        } else {
                            let text_hit = self.compiled.as_ref().and_then(|c| {
                                let cache = self.renderer.shaped_texts();
                                if let Some(direct) = cache.hit_test_text(doc_pt, c.layout()) {
                                    Some(direct)
                                } else if !cache.hits_non_selectable_text(doc_pt, c.layout()) {
                                    cache.hit_test_for_drag(doc_pt, c.layout())
                                } else {
                                    None
                                }
                            });
                            if let Some(th) = text_hit {
                                let had_prev = self.active_selection.is_some();
                                self.active_selection =
                                    Some(DocumentSelection::collapsed(th.into()));
                                self.is_selecting_text = true;
                                self.pressed_node = None;
                                selection_changed = had_prev;
                            } else if self.active_selection.take().is_some() {
                                self.is_selecting_text = false;
                                selection_changed = true;
                            }
                        }
                    } else if self.active_selection.take().is_some() {
                        self.is_selecting_text = false;
                        selection_changed = true;
                    }
                }
            }

            // PointerUp (also synthesizes Click matching viewer.rs semantics)
            2 => {
                if self.is_selecting_text {
                    self.is_selecting_text = false;
                    if let Some(sel) = self.active_selection {
                        self.active_selection = Some(sel.finish_drag_gesture());
                    }
                    if self.active_selection.is_some_and(|s| s.is_collapsed())
                        || self.selected_text().is_empty()
                    {
                        if self.active_selection.take().is_some() {
                            selection_changed = true;
                        }
                    }
                    let cursor = self.resolve_hover_cursor(doc_pt, hit.as_ref());
                    return self.make_interaction_response(false, selection_changed, cursor, None);
                }

                if let Some(cap_id) = self.captured_node.take() {
                    self.pressed_node = None;
                    if let Some((local_pt, bubble)) = self.node_local_and_bubble(cap_id, doc_pt) {
                        let mut up_ev = Event::new(
                            EventKind::PointerUp { button },
                            doc_pt,
                            local_pt,
                            modifiers,
                            cap_id,
                        )
                        .with_bubble_path(bubble.clone());
                        let (d, url) = self.dispatch_and_drain(&mut up_ev);
                        dirty |= d;
                        if url.is_some() {
                            open_url = url;
                        }

                        if let Some(ref h) = hit {
                            if h.bubble_path.contains(&cap_id) {
                                let mut click_ev = Event::new(
                                    EventKind::Click { button },
                                    doc_pt,
                                    local_pt,
                                    modifiers,
                                    cap_id,
                                )
                                .with_bubble_path(bubble);
                                let (cd, curl) = self.dispatch_and_drain(&mut click_ev);
                                dirty |= cd;
                                if curl.is_some() {
                                    open_url = curl;
                                }
                            }
                        }
                    }
                } else if let Some((pressed_id, pressed_btn)) = self.pressed_node.take() {
                    if let Some(ref h) = hit {
                        let mut up_ev = Event::new(
                            EventKind::PointerUp { button },
                            h.global_point,
                            h.local_point,
                            modifiers,
                            h.target,
                        )
                        .with_bubble_path(h.bubble_path.clone());
                        let (d, url) = self.dispatch_and_drain(&mut up_ev);
                        dirty |= d;
                        if url.is_some() {
                            open_url = url;
                        }

                        if pressed_btn == button {
                            let pressed_bubble = self
                                .compiled
                                .as_ref()
                                .unwrap()
                                .layout()
                                .bubble_path_for_node(pressed_id);
                            if let Some(common_idx) = h
                                .bubble_path
                                .iter()
                                .position(|id| !id.is_window() && pressed_bubble.contains(id))
                            {
                                let click_bubble = h.bubble_path[common_idx..].to_vec();
                                let mut click_ev = Event::new(
                                    EventKind::Click { button },
                                    h.global_point,
                                    h.local_point,
                                    modifiers,
                                    click_bubble[0],
                                )
                                .with_bubble_path(click_bubble);
                                let (cd, curl) = self.dispatch_and_drain(&mut click_ev);
                                dirty |= cd;
                                if curl.is_some() {
                                    open_url = curl;
                                }
                            }
                        }
                    }
                }
            }

            // Scroll (wheel / trackpad)
            4 => {
                let mut handled_inner = false;
                if let Some(ref h) = hit {
                    let mut ev = Event::new(
                        EventKind::Scroll { delta_x, delta_y },
                        h.global_point,
                        h.local_point,
                        modifiers,
                        h.target,
                    )
                    .with_bubble_path(h.bubble_path.clone());
                    let (d, url) = self.dispatch_and_drain(&mut ev);
                    if d {
                        handled_inner = true;
                        dirty = true;
                    }
                    if url.is_some() {
                        open_url = url;
                    }
                }

                // Only scroll the outer viewport when no inner container (e.g. \ScrollView) consumed it
                if !handled_inner {
                    if self.apply_window_scroll_delta(-delta_x, -delta_y) {
                        dirty = true;
                    }
                }
                if dirty && self.active_selection.is_some() {
                    selection_changed = true;
                }
            }

            _ => {}
        }

        if dirty {
            self.clamp_and_sync_scroll();
        }

        let cursor = if let Some(cap_id) = self.captured_node {
            let compiled = self.compiled.as_ref().unwrap();
            let bubble = compiled.layout().bubble_path_for_node(cap_id);
            resolve_cursor(compiled, &bubble)
        } else {
            self.resolve_hover_cursor(doc_pt, hit.as_ref())
        };

        self.make_interaction_response(dirty, selection_changed, cursor, open_url)
    }

    /// Handles keyboard navigation & activation when the preview canvas has focus.
    ///
    /// `key_code`:
    /// - `0` = Tab (`Shift` reverses direction)
    /// - `1` = Enter
    /// - `2` = Space
    /// - `3` = ArrowDown (`Shift` extends active selection)
    /// - `4` = ArrowUp (`Shift` extends active selection)
    /// - `5` = PageDown
    /// - `6` = PageUp
    /// - `7` = Home (`Shift` extends active selection to line start)
    /// - `8` = End (`Shift` extends active selection to line end)
    /// - `9` = Escape
    /// - `10` = ArrowRight (`Shift` extends active selection; `+Alt/Ctrl` by word)
    /// - `11` = ArrowLeft (`Shift` extends active selection; `+Alt/Ctrl` by word)
    /// - `12` = SelectAll (`Cmd/Ctrl+A`)
    pub fn key_event(&mut self, key_code: u32, mods_bits: u32) -> String {
        if self.compiled.is_none() {
            return self.make_interaction_response(false, false, "default", None);
        }

        let modifiers = decode_modifiers(mods_bits);
        let mut dirty = false;
        let mut selection_changed = false;
        let mut open_url: Option<String> = None;

        match key_code {
            // Tab / Shift+Tab focus traversal
            0 => {
                let target = if modifiers.shift {
                    self.focus_adjacent(false)
                } else {
                    self.focus_adjacent(true)
                };
                if let Some(next_id) = target {
                    if let Some(compiled) = self.compiled.as_mut() {
                        if let Ok(changed) = compiled.set_focused_node(Some(next_id)) {
                            if !changed.is_empty() {
                                dirty = true;
                            }
                        }
                    }
                    if self.scroll_into_view(next_id) {
                        dirty = true;
                    }
                }
            }

            // Enter / Space: activate currently focused node
            1 | 2 => {
                if let Some(target_id) = self.compiled.as_ref().and_then(|c| c.focused_node()) {
                    let bubble = self
                        .compiled
                        .as_ref()
                        .unwrap()
                        .layout()
                        .bubble_path_for_node(target_id);
                    let doc_pt = self
                        .compiled
                        .as_ref()
                        .unwrap()
                        .layout()
                        .get_node(target_id)
                        .map(|n| {
                            if !n.fragments.is_empty() {
                                Point::new(n.fragments[0].x, n.fragments[0].y)
                            } else {
                                Point::new(n.rect.x, n.rect.y)
                            }
                        })
                        .unwrap_or_default();
                    let mut click_ev = Event::new(
                        EventKind::Click {
                            button: MouseButton::Left,
                        },
                        doc_pt,
                        Point::default(),
                        modifiers,
                        target_id,
                    )
                    .with_bubble_path(bubble);
                    let (d, url) = self.dispatch_and_drain(&mut click_ev);
                    dirty |= d;
                    open_url = url;
                }
            }

            // Shift+Arrow / Shift+Home / Shift+End extends active text selection
            3 | 4 | 7 | 8 | 10 | 11 if modifiers.shift && self.active_selection.is_some() => {
                let word_mod = modifiers.alt || modifiers.ctrl;
                let movement = match key_code {
                    3 => SelectionMove::Down,
                    4 => SelectionMove::Up,
                    7 => SelectionMove::LineStart,
                    8 => SelectionMove::LineEnd,
                    10 => {
                        if modifiers.meta {
                            SelectionMove::LineEnd
                        } else if word_mod {
                            SelectionMove::WordRight
                        } else {
                            SelectionMove::Right
                        }
                    }
                    11 => {
                        if modifiers.meta {
                            SelectionMove::LineStart
                        } else if word_mod {
                            SelectionMove::WordLeft
                        } else {
                            SelectionMove::Left
                        }
                    }
                    _ => unreachable!(),
                };
                if let (Some(sel), Some(compiled)) = (self.active_selection, self.compiled.as_ref())
                {
                    let next_sel = self.renderer.shaped_texts().extend_selection_by_key(
                        sel,
                        movement,
                        compiled.layout(),
                    );
                    if next_sel != sel {
                        self.active_selection = Some(next_sel);
                        selection_changed = true;
                    }
                }
            }

            // Viewport scrolling shortcuts
            3 => dirty |= self.apply_window_scroll_delta(0.0, 40.0),
            4 => dirty |= self.apply_window_scroll_delta(0.0, -40.0),
            5 => dirty |= self.apply_window_scroll_delta(0.0, self.window_height * 0.8),
            6 => dirty |= self.apply_window_scroll_delta(0.0, -self.window_height * 0.8),
            7 => {
                let old_y = self.scroll_y;
                self.scroll_y = 0.0;
                self.clamp_and_sync_scroll();
                dirty |= (self.scroll_y - old_y).abs() > 0.001;
            }
            8 => {
                let (_, _, _, max_sy) = self.scroll_bounds();
                let old_y = self.scroll_y;
                self.scroll_y = max_sy;
                self.clamp_and_sync_scroll();
                dirty |= (self.scroll_y - old_y).abs() > 0.001;
            }
            9 => {
                if self.active_selection.take().is_some() {
                    self.is_selecting_text = false;
                    selection_changed = true;
                }
                if let Some(compiled) = self.compiled.as_mut() {
                    if let Ok(changed) = compiled.set_focused_node(None) {
                        if !changed.is_empty() {
                            dirty = true;
                        }
                    }
                }
            }
            10 => dirty |= self.apply_window_scroll_delta(40.0, 0.0),
            11 => dirty |= self.apply_window_scroll_delta(-40.0, 0.0),
            // Select All (Cmd/Ctrl+A)
            12 => {
                if let Some(all) = self.renderer.shaped_texts().select_all_document() {
                    self.active_selection = Some(all);
                    self.is_selecting_text = false;
                    selection_changed = true;
                }
            }
            _ => {}
        }

        if dirty {
            self.clamp_and_sync_scroll();
            if self.active_selection.is_some() {
                selection_changed = true;
            }
        }

        self.make_interaction_response(dirty, selection_changed, "default", open_url)
    }

    pub fn tick(&mut self, dt_micros: f64) -> String {
        let Some(compiled) = self.compiled.as_mut() else {
            return serde_json::to_string(&TickResponse {
                dirty: false,
                has_active_timers: false,
                scroll_x: 0.0,
                scroll_y: 0.0,
                max_scroll_x: 0.0,
                max_scroll_y: 0.0,
                selection_rects: Vec::new(),
            })
            .unwrap();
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
        if dirty {
            self.clamp_and_sync_scroll();
        }
        let (_, _, max_sx, max_sy) = self.scroll_bounds();
        serde_json::to_string(&TickResponse {
            dirty,
            has_active_timers: self
                .compiled
                .as_ref()
                .is_some_and(|c| c.has_active_timers()),
            scroll_x: self.scroll_x,
            scroll_y: self.scroll_y,
            max_scroll_x: max_sx,
            max_scroll_y: max_sy,
            selection_rects: self.current_selection_rects(),
        })
        .unwrap()
    }

    /// Returns the currently selected clean UTF-8 text (empty string if nothing is selected).
    pub fn selected_text(&self) -> String {
        let Some(sel) = self.active_selection else {
            return String::new();
        };
        self.renderer.shaped_texts().selected_text(sel)
    }

    /// Returns active selection highlight rectangles projected into logical viewport coordinates.
    pub fn current_selection_rects(&self) -> Vec<SelectionRect> {
        let (Some(sel), Some(compiled)) = (self.active_selection, self.compiled.as_ref()) else {
            return Vec::new();
        };
        self.renderer
            .shaped_texts()
            .selection_rects(sel, compiled.layout())
            .into_iter()
            .map(|r| r.translate(-self.scroll_x, -self.scroll_y))
            .collect()
    }

    // -------------------------------------------------------------------------
    // Internal helpers matching viewer.rs semantics
    // -------------------------------------------------------------------------

    fn node_local_and_bubble(
        &self,
        node_id: NodeId,
        doc_pt: Point,
    ) -> Option<(Point, Vec<NodeId>)> {
        let layout = self.compiled.as_ref()?.layout();
        let node = layout.get_node(node_id)?;
        let (sx, sy) = layout.clip_scroll_offset(node.clip);
        let local_pt = Point::new(doc_pt.x + sx - node.rect.x, doc_pt.y + sy - node.rect.y);
        let bubble = layout.bubble_path_for_node(node_id);
        Some((local_pt, bubble))
    }

    fn dispatch_and_drain(&mut self, ev: &mut Event) -> (bool, Option<String>) {
        let mut dirty = false;
        let mut open_url = None;

        if let Some(compiled) = self.compiled.as_mut() {
            if let Ok(changed) = compiled.dispatch_event(ev) {
                if !changed.is_empty() {
                    dirty = true;
                }
            }
        }

        // Drain emitted ContextActions recursively (callbacks can enqueue further actions)
        for _ in 0..32 {
            let actions = match self.compiled.as_mut() {
                Some(c) => c.take_actions(),
                None => break,
            };
            if actions.is_empty() {
                break;
            }
            for action in actions {
                match action {
                    ContextAction::CapturePointer(id) => {
                        self.captured_node = Some(id);
                    }
                    ContextAction::ReleasePointer => {
                        self.captured_node = None;
                    }
                    ContextAction::SetFocus { target } => {
                        if let Some(compiled) = self.compiled.as_mut() {
                            if let Ok(changed) = compiled.set_focused_node(target) {
                                if !changed.is_empty() {
                                    dirty = true;
                                }
                            }
                        }
                    }
                    ContextAction::ScrollToNode { target, container } => {
                        if let Some(pane_id) = container {
                            if let Some(compiled) = self.compiled.as_mut() {
                                if let Ok(changed) =
                                    compiled.scroll_container_to_node(pane_id, target)
                                {
                                    if !changed.is_empty() {
                                        dirty = true;
                                    }
                                }
                                if let Ok(changed) = compiled.set_focused_node(Some(target)) {
                                    if !changed.is_empty() {
                                        dirty = true;
                                    }
                                }
                            }
                        } else {
                            if let Some(compiled) = self.compiled.as_mut() {
                                if let Ok(changed) = compiled.set_focused_node(Some(target)) {
                                    if !changed.is_empty() {
                                        dirty = true;
                                    }
                                }
                            }
                            if self.scroll_to_node(target) {
                                dirty = true;
                            }
                        }
                    }
                    ContextAction::OpenUrl { url } => {
                        if url.starts_with('#') {
                            let target = self
                                .compiled
                                .as_ref()
                                .and_then(|c| c.resolve_anchor(ev.target, &url))
                                .map(|(id, _)| id);
                            if let Some(target_id) = target {
                                if let Some(compiled) = self.compiled.as_mut() {
                                    if let Ok(changed) = compiled.set_focused_node(Some(target_id))
                                    {
                                        if !changed.is_empty() {
                                            dirty = true;
                                        }
                                    }
                                }
                                if self.scroll_to_node(target_id) {
                                    dirty = true;
                                }
                            }
                        } else if url.starts_with("http://") || url.starts_with("https://") {
                            open_url = Some(url);
                        }
                    }
                    ContextAction::InvokeCallback {
                        target,
                        method,
                        payload,
                    } => {
                        if let Some(compiled) = self.compiled.as_mut() {
                            if let Ok(changed) = compiled.dispatch_callback(target, &method, payload)
                            {
                                if !changed.is_empty() {
                                    dirty = true;
                                }
                            }
                        }
                    }
                }
            }
        }

        (dirty, open_url)
    }

    fn is_vscroll_active(&self) -> bool {
        let Some(compiled) = self.compiled.as_ref() else {
            return false;
        };
        let enabled = compiled
            .layout()
            .values
            .get(&VarId::new(NodeId::WINDOW, "vscroll"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        enabled || self.window_height + 0.5 < compiled.window_min_height()
    }

    fn is_hscroll_active(&self) -> bool {
        let Some(compiled) = self.compiled.as_ref() else {
            return false;
        };
        let enabled = compiled
            .layout()
            .values
            .get(&VarId::new(NodeId::WINDOW, "hscroll"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        enabled || self.window_width + 0.5 < compiled.window_min_width()
    }

    fn scroll_bounds(&self) -> (f64, f64, f64, f64) {
        let Some(compiled) = self.compiled.as_ref() else {
            return (self.window_width, self.window_height, 0.0, 0.0);
        };
        let (cw, ch) = content_bounds(compiled);
        let max_sx = if self.is_hscroll_active() {
            (cw - self.window_width).max(0.0)
        } else {
            0.0
        };
        let max_sy = if self.is_vscroll_active() {
            (ch - self.window_height).max(0.0)
        } else {
            0.0
        };
        (cw, ch, max_sx, max_sy)
    }

    fn clamp_and_sync_scroll(&mut self) {
        let (_, _, max_sx, max_sy) = self.scroll_bounds();
        self.scroll_x = self.scroll_x.clamp(0.0, max_sx);
        self.scroll_y = self.scroll_y.clamp(0.0, max_sy);
        if let Some(compiled) = self.compiled.as_mut() {
            let _ = compiled.set_window_scroll(self.scroll_x, self.scroll_y);
        }
    }

    fn apply_window_scroll_delta(&mut self, dx: f64, dy: f64) -> bool {
        let (_, _, max_sx, max_sy) = self.scroll_bounds();
        let old_x = self.scroll_x;
        let old_y = self.scroll_y;
        if self.is_hscroll_active() {
            self.scroll_x = (self.scroll_x + dx).clamp(0.0, max_sx);
        }
        if self.is_vscroll_active() {
            self.scroll_y = (self.scroll_y + dy).clamp(0.0, max_sy);
        }
        let changed =
            (self.scroll_x - old_x).abs() > 0.001 || (self.scroll_y - old_y).abs() > 0.001;
        if changed {
            if let Some(compiled) = self.compiled.as_mut() {
                let _ = compiled.set_window_scroll(self.scroll_x, self.scroll_y);
            }
        }
        changed
    }

    fn scroll_to_node(&mut self, node_id: NodeId) -> bool {
        let Some(node) = self
            .compiled
            .as_ref()
            .and_then(|c| c.layout().get_node(node_id))
        else {
            return false;
        };
        let target_y = if !node.fragments.is_empty() {
            node.fragments[0].y
        } else {
            node.rect.y
        };
        let (_, _, _, max_sy) = self.scroll_bounds();
        let next_y = (target_y - 24.0).clamp(0.0, max_sy);
        if (next_y - self.scroll_y).abs() > 0.001 {
            self.scroll_y = next_y;
            self.clamp_and_sync_scroll();
            true
        } else {
            false
        }
    }

    fn scroll_into_view(&mut self, node_id: NodeId) -> bool {
        let Some(node) = self
            .compiled
            .as_ref()
            .and_then(|c| c.layout().get_node(node_id))
        else {
            return false;
        };
        let (node_y, node_h) = if !node.fragments.is_empty() {
            (node.fragments[0].y, node.fragments[0].height)
        } else {
            (node.rect.y, node.rect.height)
        };
        let (_, _, _, max_sy) = self.scroll_bounds();
        let pad = 20.0;
        let next_y = if node_y < self.scroll_y + pad {
            (node_y - pad).clamp(0.0, max_sy)
        } else if node_y + node_h > self.scroll_y + self.window_height - pad {
            (node_y + node_h + pad - self.window_height).clamp(0.0, max_sy)
        } else {
            return false;
        };
        if (next_y - self.scroll_y).abs() > 0.001 {
            self.scroll_y = next_y;
            self.clamp_and_sync_scroll();
            true
        } else {
            false
        }
    }

    fn focus_adjacent(&self, forward: bool) -> Option<NodeId> {
        let compiled = self.compiled.as_ref()?;
        let layout = compiled.layout();
        let mut focusable: Vec<_> = layout
            .nodes
            .iter()
            .filter(|n| {
                if !n.active || n.id.is_window() {
                    return false;
                }
                if let Some(v) = n.properties.get("tabindex").and_then(|t| t.as_f64()) {
                    return v >= 0.0;
                }
                n.event_handlers.contains_key("on_focus")
            })
            .collect();
        if focusable.is_empty() {
            return None;
        }
        focusable.sort_by(|a, b| {
            let ay = if !a.fragments.is_empty() {
                a.fragments[0].y
            } else {
                a.rect.y
            };
            let by = if !b.fragments.is_empty() {
                b.fragments[0].y
            } else {
                b.rect.y
            };
            ay.partial_cmp(&by)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    let ax = if !a.fragments.is_empty() {
                        a.fragments[0].x
                    } else {
                        a.rect.x
                    };
                    let bx = if !b.fragments.is_empty() {
                        b.fragments[0].x
                    } else {
                        b.rect.x
                    };
                    ax.partial_cmp(&bx).unwrap_or(std::cmp::Ordering::Equal)
                })
        });
        let ids: Vec<NodeId> = focusable.into_iter().map(|n| n.id).collect();
        let idx = match compiled.focused_node() {
            Some(curr) => match ids.iter().position(|&id| id == curr) {
                Some(pos) => {
                    if forward {
                        (pos + 1) % ids.len()
                    } else if pos == 0 {
                        ids.len() - 1
                    } else {
                        pos - 1
                    }
                }
                None => {
                    if forward {
                        0
                    } else {
                        ids.len() - 1
                    }
                }
            },
            None => {
                if forward {
                    0
                } else {
                    ids.len() - 1
                }
            }
        };
        Some(ids[idx])
    }

    fn resolve_hover_cursor(
        &self,
        doc_pt: Point,
        hit: Option<&directedtype::interaction::HitTestResult>,
    ) -> &'static str {
        let Some(compiled) = self.compiled.as_ref() else {
            return "default";
        };
        if let Some(h) = hit {
            let c = resolve_cursor(compiled, &h.bubble_path);
            if c != "default" {
                return c;
            }
        }
        if self
            .renderer
            .shaped_texts()
            .hit_test_text(doc_pt, compiled.layout())
            .is_some()
        {
            return "text";
        }
        "default"
    }

    fn make_interaction_response(
        &self,
        dirty: bool,
        selection_changed: bool,
        cursor: &'static str,
        open_url: Option<String>,
    ) -> String {
        let (cw, ch, max_sx, max_sy) = self.scroll_bounds();
        serde_json::to_string(&InteractionResponse {
            dirty,
            selection_changed,
            cursor,
            has_active_timers: self
                .compiled
                .as_ref()
                .is_some_and(|c| c.has_active_timers()),
            content_width: cw,
            content_height: ch,
            scroll_x: self.scroll_x,
            scroll_y: self.scroll_y,
            max_scroll_x: max_sx,
            max_scroll_y: max_sy,
            open_url,
            selection_rects: self.current_selection_rects(),
        })
        .unwrap()
    }
}

fn decode_modifiers(mods_bits: u32) -> Modifiers {
    Modifiers {
        shift: (mods_bits & 1) != 0,
        ctrl: (mods_bits & 2) != 0,
        alt: (mods_bits & 4) != 0,
        meta: (mods_bits & 8) != 0,
    }
}

/// Computes content dimensions across active, unclipped, non-scroll-dependent layout nodes
/// (matching `viewer.rs::content_width` / `content_height`).
fn content_bounds(compiled: &CompiledDocument) -> (f64, f64) {
    let layout = compiled.layout();
    let mut max_w: f64 = 0.0;
    let mut max_h: f64 = 0.0;
    for node in &layout.nodes {
        if !node.active || node.clip.is_some() {
            continue;
        }
        if !node.scroll_x_dependent && node.rect.width > 0.0 {
            max_w = max_w.max(node.rect.x + node.rect.width);
        }
        if !node.scroll_y_dependent && node.rect.height > 0.0 {
            max_h = max_h.max(node.rect.y + node.rect.height);
        }
    }
    (max_w, max_h)
}

fn has_interactive_pointer_handler(compiled: &CompiledDocument, bubble_path: &[NodeId]) -> bool {
    let layout = compiled.layout();
    for &id in bubble_path {
        if let Some(node) = layout.get_node(id) {
            if node.event_handlers.contains_key("on_click")
                || node.event_handlers.contains_key("on_pointer_down")
            {
                return true;
            }
        }
    }
    false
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
pub extern "C" fn pg_set_scroll(scroll_x: f64, scroll_y: f64) -> u32 {
    let json = SESSION.with(|s| s.borrow_mut().set_scroll(scroll_x, scroll_y));
    store_result(json)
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
pub extern "C" fn pg_key_event(key_code: u32, mods_bits: u32) -> u32 {
    let json = SESSION.with(|s| s.borrow_mut().key_event(key_code, mods_bits));
    store_result(json)
}

#[no_mangle]
pub extern "C" fn pg_tick(dt_micros: f64) -> u32 {
    let json = SESSION.with(|s| s.borrow_mut().tick(dt_micros));
    store_result(json)
}

#[no_mangle]
pub extern "C" fn pg_selected_text() -> u32 {
    let text = SESSION.with(|s| s.borrow().selected_text());
    store_result(text)
}

#[no_mangle]
pub extern "C" fn pg_selection_rects() -> u32 {
    let json = SESSION.with(|s| {
        serde_json::to_string(&s.borrow().current_selection_rects())
            .unwrap_or_else(|_| "[]".into())
    });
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
        assert!(
            pixels
                .chunks_exact(4)
                .any(|px| px[0] < 240 || px[1] < 240 || px[2] < 240),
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

    #[test]
    fn test_switch_click_triggers_timer_animation_and_ticks() {
        let mut session = PlaygroundSession::new();
        let src = r#"
            \use { Switch } from material:Switch
            \Switch("sw"; x: 20px, y: 20px)
        "#;
        let compile_json = session.compile(src, 300.0, 200.0);
        assert!(compile_json.contains("\"ok\":true"), "{compile_json}");

        // Press and release inside Switch (58x38 at 20,20 -> center ~49,39)
        let _ = session.pointer_event(1, 49.0, 39.0, 0, 0, 0.0, 0.0);
        let up_json = session.pointer_event(2, 49.0, 39.0, 0, 0, 0.0, 0.0);
        assert!(up_json.contains("\"dirty\":true"), "click should mutate switch: {up_json}");
        assert!(
            up_json.contains("\"has_active_timers\":true"),
            "Switch toggle should activate animation timer: {up_json}"
        );

        let tick1 = session.tick(16_000.0);
        assert!(tick1.contains("\"dirty\":true"), "mid-flight tick should be dirty: {tick1}");

        // Advance past animation duration (150ms) so timer settles
        let _ = session.tick(250_000.0);
        let tick_done = session.tick(16_000.0);
        assert!(
            tick_done.contains("\"has_active_timers\":false"),
            "Switch timer should finish: {tick_done}"
        );
    }

    #[test]
    fn test_scrollview_consumes_wheel_without_scrolling_window() {
        let mut session = PlaygroundSession::new();
        let src = r#"
            \use std:layout/ScrollView
            \use std:layout/VStack

            \ScrollView("sv"; x: 20px, y: 20px, width: 220px, height: 120px) {
                \VStack(gap: 12px) {
                    \Rect(width: 180px, height: 80px, color: #3b82f6)
                    \Rect(width: 180px, height: 80px, color: #10b981)
                    \Rect(width: 180px, height: 80px, color: #f59e0b)
                }
            }
            \Rect(x: 20px, y: 400px, width: 100px, height: 100px, color: #64748b)
        "#;
        let compile_json = session.compile(src, 300.0, 260.0);
        assert!(compile_json.contains("\"ok\":true"), "{compile_json}");

        // Wheel DOWN (negative delta_y in DirectedType convention) inside ScrollView -> ScrollView scrolls, window stays at 0
        let inside = session.pointer_event(4, 80.0, 60.0, 0, 0, 0.0, -40.0);
        assert!(inside.contains("\"dirty\":true"), "{inside}");
        assert!(
            inside.contains("\"scroll_y\":0.0"),
            "outer window should NOT scroll when ScrollView consumes wheel: {inside}"
        );

        // Wheel DOWN outside ScrollView -> outer window scrolls
        let outside = session.pointer_event(4, 270.0, 200.0, 0, 0, 0.0, -40.0);
        assert!(outside.contains("\"dirty\":true"), "{outside}");
        assert!(
            outside.contains("\"scroll_y\":40.0"),
            "outer window should scroll when wheeling outside ScrollView: {outside}"
        );
    }

    #[test]
    fn test_tab_focus_and_enter_activation() {
        let mut session = PlaygroundSession::new();
        let src = r#"
            \use { Switch } from material:Switch
            \Switch("sw1"; x: 20px, y: 20px)
        "#;
        let compile_json = session.compile(src, 300.0, 200.0);
        assert!(compile_json.contains("\"ok\":true"), "{compile_json}");

        // Tab focuses the Switch
        let tab_json = session.key_event(0, 0);
        assert!(tab_json.contains("\"dirty\":true"), "Tab should focus Switch: {tab_json}");

        // Enter activates the focused Switch (triggering its animation timer)
        let enter_json = session.key_event(1, 0);
        assert!(
            enter_json.contains("\"has_active_timers\":true"),
            "Enter should toggle focused Switch: {enter_json}"
        );
    }

    #[test]
    fn test_single_node_drag_selection_and_ibeam_without_vello_redraw() {
        let mut session = PlaygroundSession::new();
        let src = r#"
            \Text(x: 20px, y: 20px, font: \Font(size: 18px)) {
                Hello DirectedType
            }
        "#;
        let compile_json = session.compile(src, 400.0, 120.0);
        assert!(compile_json.contains("\"ok\":true"), "{compile_json}");
        let _ = session.render(400, 120, 1.0);

        // Hover over selectable text -> I-beam cursor, zero vello_cpu redraw
        let hover_json = session.pointer_event(0, 40.0, 28.0, 0, 0, 0.0, 0.0);
        assert!(
            hover_json.contains("\"cursor\":\"text\""),
            "expected text cursor over plain Text: {hover_json}"
        );
        assert!(
            hover_json.contains("\"dirty\":false"),
            "hovering plain Text should not trigger vello redraw: {hover_json}"
        );

        // Drag from left to right across the text -> selection rects populated, dirty stays false
        let down_json = session.pointer_event(1, 21.0, 28.0, 0, 0, 0.0, 0.0);
        assert!(down_json.contains("\"dirty\":false"), "{down_json}");

        let drag_json = session.pointer_event(0, 120.0, 28.0, 0, 0, 0.0, 0.0);
        assert!(
            drag_json.contains("\"dirty\":false"),
            "dragging text selection must NOT trigger vello_cpu redraw: {drag_json}"
        );
        assert!(
            drag_json.contains("\"selection_changed\":true"),
            "dragging should mark selection_changed: {drag_json}"
        );
        assert!(
            !session.current_selection_rects().is_empty(),
            "expected non-empty selection rects during drag"
        );

        let up_json = session.pointer_event(2, 120.0, 28.0, 0, 0, 0.0, 0.0);
        assert!(up_json.contains("\"dirty\":false"), "{up_json}");

        let copied = session.selected_text();
        assert!(
            copied.starts_with("Hello") && copied.len() >= 5,
            "expected dragged selection starting with 'Hello', got {copied:?}"
        );

        // Escape clears the selection without triggering a vello_cpu redraw
        let esc_json = session.key_event(9, 0);
        assert!(esc_json.contains("\"dirty\":false"), "{esc_json}");
        assert!(esc_json.contains("\"selection_changed\":true"), "{esc_json}");
        assert!(session.current_selection_rects().is_empty());
        assert!(session.selected_text().is_empty());

        // Drag again then click empty background to clear
        let _ = session.pointer_event(1, 21.0, 28.0, 0, 0, 0.0, 0.0);
        let _ = session.pointer_event(0, 100.0, 28.0, 0, 0, 0.0, 0.0);
        let _ = session.pointer_event(2, 100.0, 28.0, 0, 0, 0.0, 0.0);
        assert!(!session.current_selection_rects().is_empty());

        let clear_json = session.pointer_event(1, 380.0, 100.0, 0, 0, 0.0, 0.0);
        assert!(clear_json.contains("\"selection_changed\":true"), "{clear_json}");
        assert!(session.current_selection_rects().is_empty());
    }

    #[test]
    fn test_button_click_does_not_select_label_text() {
        let mut session = PlaygroundSession::new();
        let src = r#"
            \use { Button, ButtonVariant } from material:Button
            \Button("b"; x: 20px, y: 20px, variant: ButtonVariant.Contained) { Click Me }
        "#;
        let compile_json = session.compile(src, 300.0, 120.0);
        assert!(compile_json.contains("\"ok\":true"), "{compile_json}");
        let _ = session.render(300, 120, 1.0);

        // Hover over button should show pointer cursor (not text I-beam)
        let hover_json = session.pointer_event(0, 55.0, 38.0, 0, 0, 0.0, 0.0);
        assert!(
            hover_json.contains("\"cursor\":\"pointer\""),
            "expected pointer cursor over Button: {hover_json}"
        );

        // Dragging over a button must not start text selection on its label
        let _ = session.pointer_event(1, 35.0, 38.0, 0, 0, 0.0, 0.0);
        let _ = session.pointer_event(0, 85.0, 38.0, 0, 0, 0.0, 0.0);
        let _ = session.pointer_event(2, 85.0, 38.0, 0, 0, 0.0, 0.0);
        assert!(
            session.current_selection_rects().is_empty(),
            "Button interaction should not create a text selection"
        );
    }

    #[test]
    fn test_multi_node_drag_skips_material_control_labels() {
        let mut session = PlaygroundSession::new();
        let src = r#"
            \use { Button, ButtonVariant } from material:Button
            \use { Switch } from material:Switch
            \use { Checkbox } from material:Checkbox
            \use { Chip } from material:Chip

            \Text(x: 20px, y: 20px, font: \Font(size: 16px)) {
                Intro paragraph
            }
            \Button("b1"; x: 20px, y: 54px, variant: ButtonVariant.Contained, disabled: true) {
                Save Changes
            }
            \Switch("sw1"; x: 180px, y: 58px, label: "Dark Mode")
            \Checkbox("cb1"; x: 20px, y: 108px, label: "Remember")
            \Chip("ch1"; x: 160px, y: 108px, label: "Beta Tag")
            \Text(x: 20px, y: 160px, font: \Font(size: 16px)) {
                Outro paragraph
            }
        "#;
        let compile_json = session.compile(src, 420.0, 220.0);
        assert!(compile_json.contains("\"ok\":true"), "{compile_json}");
        let _ = session.render(420, 220, 1.0);

        // Hovering over the disabled Button label must NOT show an I-beam cursor
        let hover_disabled = session.pointer_event(0, 75.0, 72.0, 0, 0, 0.0, 0.0);
        assert!(
            !hover_disabled.contains("\"cursor\":\"text\""),
            "disabled Material Button label should not show text cursor: {hover_disabled}"
        );

        // Drag from Intro paragraph down across all Material controls into Outro paragraph
        let _ = session.pointer_event(1, 21.0, 28.0, 0, 0, 0.0, 0.0);
        let drag_json = session.pointer_event(0, 200.0, 168.0, 0, 0, 0.0, 0.0);
        assert!(
            drag_json.contains("\"dirty\":false"),
            "multi-node drag must NOT trigger vello_cpu redraw: {drag_json}"
        );
        assert!(drag_json.contains("\"selection_changed\":true"), "{drag_json}");
        let _ = session.pointer_event(2, 200.0, 168.0, 0, 0, 0.0, 0.0);

        let copied = session.selected_text();
        assert_eq!(
            copied, "Intro paragraph\nOutro paragraph",
            "multi-node drag should select Intro + Outro joined by newline and skip all Material control labels"
        );
        assert_eq!(
            session.current_selection_rects().len(),
            2,
            "expected exactly 2 highlight rects (Intro and Outro only)"
        );
    }

    #[test]
    fn test_multiclick_select_all_and_shift_arrow_shortcuts() {
        let mut session = PlaygroundSession::new();
        let src = r#"
            \Text(x: 20px, y: 20px, font: \Font(size: 16px)) {
                First Word Here
            }
            \Text(x: 20px, y: 55px, font: \Font(size: 16px), selectable: false) {
                Ignored Badge
            }
            \Text(x: 20px, y: 90px, font: \Font(size: 16px)) {
                Second Block
            }
        "#;
        let compile_json = session.compile(src, 400.0, 160.0);
        assert!(compile_json.contains("\"ok\":true"), "{compile_json}");
        let _ = session.render(400, 160, 1.0);

        // Double-click (delta_x = 2.0) on "First"
        let dbl_down = session.pointer_event(1, 32.0, 28.0, 0, 0, 2.0, 0.0);
        assert!(dbl_down.contains("\"dirty\":false"), "{dbl_down}");
        assert!(dbl_down.contains("\"selection_changed\":true"), "{dbl_down}");
        let _ = session.pointer_event(2, 32.0, 28.0, 0, 0, 0.0, 0.0);
        assert_eq!(session.selected_text().trim(), "First");

        // Shift+ArrowRight extends by 1 character without redrawing vello_cpu
        let shift_r = session.key_event(10, 1);
        assert!(shift_r.contains("\"dirty\":false"), "{shift_r}");
        assert!(shift_r.contains("\"selection_changed\":true"), "{shift_r}");
        assert!(
            session.selected_text().len() > "First".len(),
            "Shift+Right should grow selection: {:?}",
            session.selected_text()
        );

        // Triple-click (delta_x = 3.0) selects full first paragraph
        let tri_down = session.pointer_event(1, 32.0, 28.0, 0, 0, 3.0, 0.0);
        assert!(tri_down.contains("\"dirty\":false"), "{tri_down}");
        let _ = session.pointer_event(2, 32.0, 28.0, 0, 0, 0.0, 0.0);
        assert_eq!(session.selected_text(), "First Word Here");

        // Shift+Click on second block extends selection across both selectable blocks (skipping badge)
        let shift_click = session.pointer_event(1, 140.0, 98.0, 0, 1, 1.0, 0.0);
        assert!(shift_click.contains("\"dirty\":false"), "{shift_click}");
        let _ = session.pointer_event(2, 140.0, 98.0, 0, 1, 0.0, 0.0);
        let shift_text = session.selected_text();
        assert!(
            shift_text.starts_with("First Word Here\nSecond") && !shift_text.contains("Ignored"),
            "Shift+Click should extend across blocks skipping non-selectable badge: {shift_text:?}"
        );

        // Escape clears, then Cmd+A (key_code = 12) selects all selectable text
        let _ = session.key_event(9, 0);
        assert!(session.selected_text().is_empty());

        let select_all = session.key_event(12, 8);
        assert!(select_all.contains("\"dirty\":false"), "{select_all}");
        assert!(select_all.contains("\"selection_changed\":true"), "{select_all}");
        assert_eq!(session.selected_text(), "First Word Here\nSecond Block");
        assert_eq!(session.current_selection_rects().len(), 2);
    }
}
