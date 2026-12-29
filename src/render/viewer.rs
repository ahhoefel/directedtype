use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;

use notify::{Event as NotifyEvent, RecommendedWatcher, RecursiveMode, Watcher};
use parley::{FontContext, LayoutContext};
use vello::peniko::Color;
use vello::util::{RenderContext, RenderSurface};
use vello::wgpu;
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::ast::Document;
use crate::component::{ComponentRegistry, ContextAction};
use crate::compiler::evaluate_document_with_window;
use crate::compiler::expanded::NodeId;
use crate::compiler::graph::VarId;
use crate::compiler::layout::ResolvedLayout;
use crate::compiler::module::FsResolver;
use crate::compiler::{CompiledDocument, Value};
use crate::interaction::{Event, EventKind, Modifiers, MouseButton, Point};
use crate::parser::parse_document_with_file;
use crate::render::browser_bar::{BrowserBar, BrowserBarHitResult, NavigationHistory};
use crate::render::scene::{build_scene, ClipSceneCache, SceneOptions, TextSceneCache};
use crate::selection::{
    ClickGranularity, DocumentSelection, FindMatch, FindOptions, FindScrollTarget, SelectionMove,
};

fn has_interactive_pointer_handler(layout: &ResolvedLayout, bubble_path: &[NodeId]) -> bool {
    for &id in bubble_path {
        if let Some(node) = layout.get_node(id) {
            if node.event_handlers.contains_key("on_click")
                || node.event_handlers.contains_key("on_pointer_down")
                || node.properties.contains_key("url")
            {
                return true;
            }
        }
    }
    false
}

fn compute_find_bar_rect(canvas_w: f64, nav_bar_h: f64) -> vello::kurbo::Rect {
    let bar_w = 310.0f64.min((canvas_w - 24.0).max(180.0));
    let x0 = (canvas_w - bar_w - 14.0).max(8.0);
    let y0 = nav_bar_h + 10.0;
    vello::kurbo::Rect::new(x0, y0, x0 + bar_w, y0 + 34.0)
}

#[allow(clippy::too_many_arguments)]
fn draw_find_bar_text(
    scene: &mut Scene,
    font_cx: &mut FontContext,
    layout_cx: &mut LayoutContext<()>,
    text: &str,
    font_size: f32,
    color: Color,
    x: f64,
    baseline_y: f64,
) -> f64 {
    use parley::layout::{Alignment, AlignmentOptions, PositionedLayoutItem};
    use parley::style::StyleProperty;

    if text.is_empty() {
        return 0.0;
    }
    let mut builder = layout_cx.ranged_builder(font_cx, text, 1.0, true);
    builder.push_default(StyleProperty::FontSize(font_size));
    let mut layout = builder.build(text);
    layout.break_all_lines(None);
    layout.align(Alignment::Start, AlignmentOptions::default());

    let layout_baseline = layout
        .lines()
        .next()
        .map(|l| l.metrics().baseline as f64)
        .unwrap_or(font_size as f64 * 0.8);
    let text_affine = vello::kurbo::Affine::translate((x, baseline_y - layout_baseline));
    for line in layout.lines() {
        for item in line.items() {
            if let PositionedLayoutItem::GlyphRun(glyph_run) = item {
                let run = glyph_run.run();
                let font = run.font();
                let glyphs = glyph_run.positioned_glyphs().map(|g| vello::Glyph {
                    id: g.id,
                    x: g.x,
                    y: g.y,
                });
                scene
                    .draw_glyphs(font)
                    .font_size(run.font_size())
                    .transform(text_affine)
                    .brush(vello::peniko::Brush::Solid(color))
                    .draw(vello::peniko::Fill::NonZero, glyphs);
            }
        }
    }
    layout.full_width() as f64
}

/// Copies clean UTF-8 text to the native OS clipboard without adding extra crate dependencies.
fn copy_to_system_clipboard(text: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let run_cmd = |program: &str, args: &[&str], utf8_env: bool| -> bool {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if utf8_env {
            cmd.env("LC_CTYPE", "UTF-8");
        }
        let Ok(mut child) = cmd.spawn() else {
            return false;
        };
        if let Some(mut stdin) = child.stdin.take() {
            if stdin.write_all(text.as_bytes()).is_err() {
                return false;
            }
        }
        child.wait().map(|s| s.success()).unwrap_or(false)
    };

    #[cfg(target_os = "macos")]
    {
        run_cmd("pbcopy", &[], true)
    }
    #[cfg(target_os = "windows")]
    {
        run_cmd("clip", &[], false)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        run_cmd("wl-copy", &[], false)
            || run_cmd("xclip", &["-selection", "clipboard"], false)
            || run_cmd("xsel", &["--clipboard", "--input"], false)
    }
}

#[cfg(target_os = "macos")]
fn configure_metal_layer(window: &Window) {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    if let Ok(handle) = window.window_handle() {
        if let RawWindowHandle::AppKit(appkit_handle) = handle.as_raw() {
            unsafe {
                let view = appkit_handle.ns_view.as_ptr() as *mut AnyObject;

                // 1. Configure NSView:
                // NSViewLayerContentsRedrawDuringViewResize = 2
                // NSViewLayerContentsPlacementTopLeft = 11
                let _: () = msg_send![view, setLayerContentsRedrawPolicy: 2isize];
                let _: () = msg_send![view, setLayerContentsPlacement: 11isize];

                let root_layer: *mut AnyObject = msg_send![view, layer];
                if !root_layer.is_null() {
                    let scale = window.scale_factor();
                    apply_layer_config(root_layer, scale);
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
unsafe fn apply_layer_config(layer: *mut objc2::runtime::AnyObject, scale: f64) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use std::ffi::CStr;

    let s: *const CStr = c"topLeft";
    let ns_gravity: *const AnyObject =
        msg_send![class!(NSString), stringWithUTF8String: s.cast::<std::ffi::c_char>()];

    let _: () = msg_send![layer, setContentsGravity: ns_gravity];
    let _: () = msg_send![layer, setContentsScale: scale];

    let pwt_sel = objc2::sel!(setPresentsWithTransaction:);
    if msg_send![layer, respondsToSelector: pwt_sel] {
        let _: () = msg_send![layer, setPresentsWithTransaction: true];
    }

    let sublayers: *mut AnyObject = msg_send![layer, sublayers];
    if !sublayers.is_null() {
        let count: usize = msg_send![sublayers, count];
        for i in 0..count {
            let sublayer: *mut AnyObject = msg_send![sublayers, objectAtIndex: i];
            apply_layer_config(sublayer, scale);
        }
    }
}

#[cfg(target_os = "macos")]
fn flush_metal_transaction() {
    unsafe {
        use objc2::{class, msg_send};
        let _: () = msg_send![class!(CATransaction), flush];
    }
}

#[cfg(not(target_os = "macos"))]
fn flush_metal_transaction() {}

#[cfg(not(target_os = "macos"))]
fn configure_metal_layer(_window: &Window) {}

/// Configuration options for the interactive viewer.
#[derive(Debug, Clone)]
pub struct ViewerConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub scene_options: SceneOptions,
    pub show_nav_bar: bool,
}

impl Default for ViewerConfig {
    fn default() -> Self {
        Self {
            title: "DirectedType Viewer".into(),
            width: 1024,
            height: 768,
            scene_options: SceneOptions {
                background: Some(Color::WHITE),
                scale_factor: 1.0,
                scroll_offset: (0.0, 0.0),
                ..Default::default()
            },
            show_nav_bar: false,
        }
    }
}

/// Custom event sent to the Winit event loop from background watcher threads.
#[derive(Debug, Clone)]
pub enum ViewerUserEvent {
    FileModified,
}

/// Coalesced pending scroll delta accumulated across high-frequency mouse wheel / trackpad events.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PendingScroll {
    pub delta_x: f64,
    pub delta_y: f64,
}

impl PendingScroll {
    pub fn new(delta_x: f64, delta_y: f64) -> Self {
        Self { delta_x, delta_y }
    }

    pub fn is_empty(&self) -> bool {
        self.delta_x.abs() < 1e-6 && self.delta_y.abs() < 1e-6
    }
}

/// Interactive window viewer application using Winit and Vello.
pub struct ViewerApp {
    config: ViewerConfig,
    watch_path: Option<PathBuf>,
    _watcher: Option<RecommendedWatcher>,
    doc: Option<Document>,
    compiled: Option<CompiledDocument>,
    component_registry: ComponentRegistry,
    static_layout: ResolvedLayout,
    render_cx: RenderContext,
    surface: Option<RenderSurface<'static>>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    font_cx: FontContext,
    layout_cx: LayoutContext<()>,
    text_cache: TextSceneCache,
    clip_cache: ClipSceneCache,
    frame_count: u64,
    last_frame_instant: Option<std::time::Instant>,

    // Interaction state
    cursor_pos: Option<Point>,
    hovered_node: Option<NodeId>,
    pressed_node: Option<(NodeId, MouseButton)>,
    captured_node: Option<NodeId>,
    modifiers: Modifiers,
    inspect_mode: bool,
    selected_node: Option<NodeId>,
    event_handler: Option<EventHandler>,
    inspector_state: crate::inspector::InspectorState,
    panel_component: crate::inspector::InspectPanelComponent,

    // Scrolling & zoom state
    scroll_x: f64,
    scroll_y: f64,
    zoom: f64,
    is_dragging_scrollbar: bool,
    scrollbar_drag_start_y: f64,
    scrollbar_start_scroll_y: f64,
    is_dragging_h_scrollbar: bool,
    scrollbar_drag_start_x: f64,
    scrollbar_start_scroll_x: f64,
    pending_scroll: Option<PendingScroll>,
    inspector_scrollbar_drag: Option<(crate::inspector::InspectorScrollbarKind, f64, f64)>,

    // Focus & target highlighting state
    focused_node: Option<NodeId>,
    target_node: Option<NodeId>,

    // Text selection state
    active_text_selection: Option<DocumentSelection>,
    is_selecting_text: bool,
    last_click_instant: Option<std::time::Instant>,
    last_click_pos: Option<Point>,
    click_count: u8,

    // In-document Find state (Cmd/Ctrl+F)
    find_open: bool,
    find_query: String,
    find_case_sensitive: bool,
    find_matches: Vec<FindMatch>,
    find_active_index: Option<usize>,

    // Browser navigation bar
    browser_bar: Option<BrowserBar>,
    watch_tx: Option<std::sync::mpsc::Sender<()>>,
}

/// Type alias for event callbacks dispatched by `ViewerApp`.
pub type EventHandler = Box<dyn FnMut(&mut Event, &ResolvedLayout)>;

#[inline]
fn current_layout<'a>(
    compiled: &'a Option<CompiledDocument>,
    static_layout: &'a ResolvedLayout,
) -> &'a ResolvedLayout {
    if let Some(c) = compiled {
        c.layout()
    } else {
        static_layout
    }
}

impl ViewerApp {
    pub fn new(layout: ResolvedLayout, config: ViewerConfig) -> Self {
        let browser_bar = if config.show_nav_bar {
            Some(BrowserBar::new(String::new()))
        } else {
            None
        };
        let inspector_state = crate::inspector::InspectorState::new();

        Self {
            config,
            watch_path: None,
            _watcher: None,
            doc: None,
            compiled: None,
            component_registry: ComponentRegistry::standard(),
            static_layout: layout,
            render_cx: RenderContext::new(),
            surface: None,
            window: None,
            renderer: None,
            font_cx: crate::compiler::text::create_font_context(),
            layout_cx: LayoutContext::new(),
            text_cache: TextSceneCache::new(),
            clip_cache: ClipSceneCache::new(),
            frame_count: 0,
            last_frame_instant: None,
            cursor_pos: None,
            hovered_node: None,
            pressed_node: None,
            captured_node: None,
            modifiers: Modifiers::default(),
            inspect_mode: false,
            selected_node: None,
            event_handler: None,
            inspector_state,
            panel_component: crate::inspector::InspectPanelComponent::default(),
            scroll_x: 0.0,
            scroll_y: 0.0,
            zoom: 1.0,
            is_dragging_scrollbar: false,
            scrollbar_drag_start_y: 0.0,
            scrollbar_start_scroll_y: 0.0,
            is_dragging_h_scrollbar: false,
            scrollbar_drag_start_x: 0.0,
            scrollbar_start_scroll_x: 0.0,
            pending_scroll: None,
            inspector_scrollbar_drag: None,
            focused_node: None,
            target_node: None,
            active_text_selection: None,
            is_selecting_text: false,
            last_click_instant: None,
            last_click_pos: None,
            click_count: 0,
            find_open: false,
            find_query: String::new(),
            find_case_sensitive: false,
            find_matches: Vec::new(),
            find_active_index: None,
            browser_bar,
            watch_tx: None,
        }
    }

    /// Creates an interactive window viewer powered by an active `CompiledDocument`.
    pub fn new_with_compiled(mut compiled: CompiledDocument, config: ViewerConfig) -> Self {
        let registry = ComponentRegistry::standard();
        if compiled.instances.is_empty() {
            let _ = compiled.attach_registry(&registry);
        }
        let focused_node = compiled.focused_node;
        let browser_bar = if config.show_nav_bar {
            Some(BrowserBar::new(String::new()))
        } else {
            None
        };
        let mut inspector_state = crate::inspector::InspectorState::new();
        inspector_state.console_warnings =
            compiled.warnings().iter().map(|w| w.to_string()).collect();

        Self {
            config,
            watch_path: None,
            _watcher: None,
            doc: None,
            compiled: Some(compiled),
            component_registry: registry,
            static_layout: ResolvedLayout::default(),
            render_cx: RenderContext::new(),
            surface: None,
            window: None,
            renderer: None,
            font_cx: crate::compiler::text::create_font_context(),
            layout_cx: LayoutContext::new(),
            text_cache: TextSceneCache::new(),
            clip_cache: ClipSceneCache::new(),
            frame_count: 0,
            last_frame_instant: None,
            cursor_pos: None,
            hovered_node: None,
            pressed_node: None,
            captured_node: None,
            modifiers: Modifiers::default(),
            inspect_mode: false,
            selected_node: None,
            event_handler: None,
            inspector_state,
            panel_component: crate::inspector::InspectPanelComponent::default(),
            scroll_x: 0.0,
            scroll_y: 0.0,
            zoom: 1.0,
            is_dragging_scrollbar: false,
            scrollbar_drag_start_y: 0.0,
            scrollbar_start_scroll_y: 0.0,
            is_dragging_h_scrollbar: false,
            scrollbar_drag_start_x: 0.0,
            scrollbar_start_scroll_x: 0.0,
            pending_scroll: None,
            inspector_scrollbar_drag: None,
            focused_node,
            target_node: None,
            active_text_selection: None,
            is_selecting_text: false,
            last_click_instant: None,
            last_click_pos: None,
            click_count: 0,
            find_open: false,
            find_query: String::new(),
            find_case_sensitive: false,
            find_matches: Vec::new(),
            find_active_index: None,
            browser_bar,
            watch_tx: None,
        }
    }

    /// Returns the currently selected clean UTF-8 text in the document (or empty if none).
    pub fn selected_text(&self) -> String {
        let Some(sel) = self.active_text_selection else {
            return String::new();
        };
        self.text_cache.shaped_texts().selected_text(sel)
    }

    fn clear_text_selection(&mut self) -> bool {
        self.is_selecting_text = false;
        self.active_text_selection.take().is_some()
    }

    fn open_find_bar(&mut self) {
        if !self.find_open {
            let sel = self.selected_text();
            let trimmed = sel.trim();
            if !trimmed.is_empty() && !trimmed.contains('\n') && trimmed.len() <= 120 {
                self.find_query = trimmed.to_string();
            }
            self.find_open = true;
        }
        self.update_find(true);
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn close_find_bar(&mut self) {
        self.find_open = false;
        self.find_matches.clear();
        self.find_active_index = None;
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn update_find(&mut self, scroll_to_match: bool) {
        if self.find_query.is_empty() {
            self.find_matches.clear();
            self.find_active_index = None;
            return;
        }
        self.find_matches = self.text_cache.shaped_texts().find_all(
            &self.find_query,
            FindOptions {
                case_sensitive: self.find_case_sensitive,
            },
        );
        self.find_active_index = if self.find_matches.is_empty() {
            None
        } else {
            Some(
                self.find_active_index
                    .unwrap_or(0)
                    .min(self.find_matches.len() - 1),
            )
        };
        if scroll_to_match {
            self.scroll_active_find_into_view();
        }
    }

    fn step_find(&mut self, delta: i32) {
        let total = self.find_matches.len();
        if total == 0 {
            self.find_active_index = None;
            return;
        }
        let cur = self.find_active_index.unwrap_or(0) as isize;
        let next = (cur + delta as isize).rem_euclid(total as isize) as usize;
        self.find_active_index = Some(next);
        self.scroll_active_find_into_view();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn scroll_active_find_into_view(&mut self) {
        let Some(idx) = self.find_active_index else {
            return;
        };
        let Some(&m) = self.find_matches.get(idx) else {
            return;
        };
        let Some(target) = self.text_cache.shaped_texts().match_scroll_target(m) else {
            return;
        };
        self.scroll_find_target_into_view(target);
    }

    fn scroll_find_target_into_view(&mut self, target: FindScrollTarget) {
        // 1. Scroll any enclosing \ScrollView container so the match is visible inside it
        if let Some(clip_id) = target.clip {
            let mut chain = Vec::new();
            let mut curr = Some(clip_id);
            let mut depth = 0;
            {
                let layout = current_layout(&self.compiled, &self.static_layout);
                while let Some(id) = curr {
                    if id.is_window() || depth >= 32 {
                        break;
                    }
                    depth += 1;
                    chain.push(id);
                    curr = layout
                        .get_value(id, "up")
                        .and_then(|v| v.as_node())
                        .filter(|u| !u.is_window());
                }
            }
            for cid in chain {
                let scroll_update = self.compiled.as_ref().and_then(|compiled| {
                    let layout = compiled.layout();
                    let box_id = layout.get_value(cid, "box")?.as_node()?;
                    if box_id.is_window() {
                        return None;
                    }
                    let get_box = |p: &str| {
                        layout
                            .get_value(box_id, p)
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0)
                    };
                    let by = get_box("y");
                    let bh = get_box("height");
                    let cur_sy = layout
                        .get_value(cid, "scroll_y")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    let pad = 16.0f64.min(bh * 0.25);
                    if target.static_rect.y < by + cur_sy + pad
                        || target.static_rect.y + target.static_rect.height > by + cur_sy + bh - pad
                    {
                        let desired_sy = (target.static_rect.y
                            - by
                            - (bh - target.static_rect.height).max(0.0) * 0.35)
                            .max(0.0);
                        let mut owner = layout.get_node(cid).and_then(|n| n.parent);
                        let mut hops = 0;
                        while let Some(oid) = owner {
                            if oid.is_window() || hops >= 8 {
                                break;
                            }
                            hops += 1;
                            if layout
                                .get_node(oid)
                                .is_some_and(|n| n.state_vars.contains_key("scroll_y"))
                            {
                                return Some((oid, desired_sy));
                            }
                            owner = layout.get_node(oid).and_then(|n| n.parent);
                        }
                    }
                    None
                });
                if let Some((owner_id, desired_sy)) = scroll_update {
                    if let Some(compiled) = self.compiled.as_mut() {
                        let _ = compiled.set_state(owner_id, "scroll_y", Value::Distance(desired_sy));
                    }
                }
            }
        }

        // 2. Scroll the outer viewport so the match is comfortably visible
        let (clip_sx, clip_sy) = {
            let layout = current_layout(&self.compiled, &self.static_layout);
            layout.clip_scroll_offset(target.clip)
        };
        let doc_x = target.static_rect.x - clip_sx;
        let doc_y = target.static_rect.y - clip_sy;
        let (vp_w, vp_h) = self.viewport_size();
        let eff_w = vp_w / self.zoom.max(0.1);
        let eff_h = vp_h / self.zoom.max(0.1);
        let max_sy = self.max_scroll_y(vp_h);
        let max_sx = self.max_scroll_x(vp_w);

        let pad_y = 48.0f64.min(eff_h * 0.25);
        if max_sy > 0.0
            && (doc_y < self.scroll_y + pad_y
                || doc_y + target.static_rect.height > self.scroll_y + eff_h - pad_y)
        {
            self.scroll_y = (doc_y - (eff_h - target.static_rect.height).max(0.0) * 0.35)
                .clamp(0.0, max_sy);
            self.sync_window_scroll();
        }

        let pad_x = 32.0f64.min(eff_w * 0.2);
        if max_sx > 0.0
            && (doc_x < self.scroll_x + pad_x
                || doc_x + target.static_rect.width > self.scroll_x + eff_w - pad_x)
        {
            self.scroll_x = (doc_x - (eff_w - target.static_rect.width).max(0.0) * 0.25)
                .clamp(0.0, max_sx);
            self.sync_window_scroll();
        }
    }

    fn handle_find_bar_click(&mut self, point: Point, canvas_w: f64, nav_bar_h: f64) -> bool {
        if !self.find_open {
            return false;
        }
        let bar = compute_find_bar_rect(canvas_w, nav_bar_h);
        if point.x < bar.x0 || point.x > bar.x1 || point.y < bar.y0 || point.y > bar.y1 {
            return false;
        }
        // Buttons at right edge (each 22px wide with 4px gap): [Aa] [Up] [Down] [X]
        let btn_w = 22.0;
        let gap = 4.0;
        let close_x0 = bar.x1 - 6.0 - btn_w;
        let next_x0 = close_x0 - gap - btn_w;
        let prev_x0 = next_x0 - gap - btn_w;
        let case_x0 = prev_x0 - gap - btn_w;

        if point.x >= close_x0 && point.x <= close_x0 + btn_w {
            self.close_find_bar();
        } else if point.x >= next_x0 && point.x <= next_x0 + btn_w {
            self.step_find(1);
        } else if point.x >= prev_x0 && point.x <= prev_x0 + btn_w {
            self.step_find(-1);
        } else if point.x >= case_x0 && point.x <= case_x0 + btn_w {
            self.find_case_sensitive = !self.find_case_sensitive;
            self.update_find(true);
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        true
    }

    /// Registers a callback to receive high-level interaction events.
    pub fn on_event<F: FnMut(&mut Event, &ResolvedLayout) + 'static>(mut self, handler: F) -> Self {
        self.event_handler = Some(Box::new(handler));
        self
    }

    /// Dynamically sets or updates the interaction event callback.
    pub fn set_event_handler<F: FnMut(&mut Event, &ResolvedLayout) + 'static>(&mut self, handler: F) {
        self.event_handler = Some(Box::new(handler));
    }

    /// Toggles the interactive visual inspector overlay.
    pub fn set_inspect_mode(&mut self, enabled: bool) {
        if self.inspect_mode == enabled {
            return;
        }
        self.inspect_mode = enabled;
        let (win_w, win_h) = self.logical_window_size();
        if !self.inspect_mode {
            self.hovered_node = None;
            self.inspector_state.set_hovered_id(None);
            self.inspector_state.inspect_cursor_active = false;
            self.inspector_state.resize_border_hovered = false;
            self.inspector_state.is_resizing_panel = false;
        } else {
            self.panel_component.set_width_clamped(self.panel_component.width, win_w);
        }
        self.update_layout_for_size(win_w, win_h);
        self.clamp_scroll();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Returns whether inspect mode is currently active.
    pub fn inspect_mode(&self) -> bool {
        self.inspect_mode
    }

    /// Returns the current width of the DOM inspector panel in logical pixels.
    pub fn inspector_panel_width(&self) -> f64 {
        self.panel_component.width
    }

    /// Sets the width of the DOM inspector panel in logical pixels, clamped to valid bounds,
    /// and updates the main panel layout and scroll offsets if inspect mode is active.
    pub fn set_inspector_panel_width(&mut self, width: f64) {
        let (win_w, win_h) = self.logical_window_size();
        if !self.panel_component.set_width_clamped(width, win_w) {
            return;
        }
        // Clamp inspector horizontal scroll offsets to the new panel width
        let layout = current_layout(&self.compiled, &self.static_layout);
        let tree_items = crate::inspector::build_tree_items_from_layout(layout, &self.inspector_state);
        let max_tree_x = self.panel_component.max_tree_scroll_x(&tree_items);
        self.inspector_state.scroll_offset_x = self.inspector_state.scroll_offset_x.clamp(0.0, max_tree_x);
        let max_detail_x = self.panel_component.max_detail_scroll_x(
            self.selected_node,
            layout,
            Some(&self.inspector_state),
        );
        self.inspector_state.detail_scroll_offset_x = self.inspector_state.detail_scroll_offset_x.clamp(0.0, max_detail_x);

        if self.inspect_mode {
            self.update_layout_for_size(win_w, win_h);
            self.clamp_scroll();
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
    }

    /// Returns the currently selected node in inspector mode, if any.
    pub fn selected_node(&self) -> Option<NodeId> {
        self.selected_node
    }

    /// Returns the currently hovered visual node, if any.
    pub fn hovered_node(&self) -> Option<NodeId> {
        self.hovered_node
    }

    /// Returns the currently captured node, if any.
    pub fn captured_node(&self) -> Option<NodeId> {
        self.captured_node
    }

    /// Explicitly sets or clears the captured pointer node.
    pub fn set_captured_node(&mut self, node: Option<NodeId>) {
        self.captured_node = node;
    }

    /// Releases any active pointer capture.
    pub fn release_pointer_capture(&mut self) {
        self.captured_node = None;
    }

    /// Returns whether the spatial element picker cursor is actively picking elements.
    pub fn inspect_cursor_active(&self) -> bool {
        self.inspector_state.inspect_cursor_active
    }

    /// Sets whether the spatial element picker cursor is actively picking elements.
    pub fn set_inspect_cursor_active(&mut self, active: bool) {
        self.inspector_state.inspect_cursor_active = active;
        if !active {
            self.inspector_state.set_hovered_id(None);
        }
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Returns a reference to the internal inspector state.
    pub fn inspector_state(&self) -> &crate::inspector::InspectorState {
        &self.inspector_state
    }

    /// Returns a mutable reference to the internal inspector state.
    pub fn inspector_state_mut(&mut self) -> &mut crate::inspector::InspectorState {
        &mut self.inspector_state
    }

    /// Returns the current vertical scroll offset.
    pub fn scroll_y(&self) -> f64 {
        self.scroll_y
    }

    /// Sets the vertical scroll offset directly.
    pub fn set_scroll_y(&mut self, y: f64) {
        self.pending_scroll = None;
        if !self.is_vscroll_active() {
            self.scroll_y = 0.0;
            return;
        }
        self.scroll_y = y.max(0.0);
        self.clamp_scroll();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Returns the current horizontal scroll offset.
    pub fn scroll_x(&self) -> f64 {
        self.scroll_x
    }

    /// Sets the horizontal scroll offset directly.
    pub fn set_scroll_x(&mut self, x: f64) {
        self.pending_scroll = None;
        if !self.is_hscroll_active() {
            self.scroll_x = 0.0;
            return;
        }
        self.scroll_x = x.max(0.0);
        self.clamp_scroll();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Returns the current scroll offset `(scroll_x, scroll_y)`.
    pub fn scroll_offset(&self) -> (f64, f64) {
        (self.scroll_x, self.scroll_y)
    }

    /// Sets the scroll offset directly.
    pub fn set_scroll_offset(&mut self, x: f64, y: f64) {
        self.pending_scroll = None;
        self.scroll_x = x.max(0.0);
        self.scroll_y = y.max(0.0);
        self.clamp_scroll();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Returns the current canvas zoom factor (`1.0` = 100%).
    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    /// Sets the canvas zoom factor directly, clamped to `[0.1, 20.0]`.
    pub fn set_zoom(&mut self, zoom: f64) {
        self.set_zoom_at(zoom, self.cursor_pos);
    }

    /// Sets the canvas zoom factor around an optional window coordinate `anchor` (keeping the document
    /// point under `anchor` stationary), clamped to `[0.1, 20.0]`.
    pub fn set_zoom_at(&mut self, zoom: f64, anchor: Option<Point>) {
        let new_zoom = zoom.clamp(0.1, 20.0);
        let old_zoom = self.zoom.max(0.01);
        if (new_zoom - old_zoom).abs() < 1e-6 {
            return;
        }

        let (vp_w, vp_h) = self.viewport_size();
        let nav_bar_h = self.nav_bar_height();
        let (canvas_x, canvas_y) = match anchor {
            Some(pt) if pt.y >= nav_bar_h && pt.x <= vp_w => (
                pt.x.clamp(0.0, vp_w),
                (pt.y - nav_bar_h).clamp(0.0, vp_h),
            ),
            _ => (vp_w * 0.5, vp_h * 0.5),
        };

        let doc_x = self.scroll_x + canvas_x / old_zoom;
        let doc_y = self.scroll_y + canvas_y / old_zoom;

        self.zoom = new_zoom;
        self.scroll_x = (doc_x - canvas_x / new_zoom).max(0.0);
        self.scroll_y = (doc_y - canvas_y / new_zoom).max(0.0);
        self.clamp_scroll();

        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Adjusts the current canvas zoom factor by a trackpad pinch magnification `delta`
    /// around the current cursor position (or viewport center if no cursor is present).
    pub fn zoom_by(&mut self, delta: f64) {
        let factor = (1.0 + delta).max(0.05);
        let target_zoom = (self.zoom * factor).clamp(0.1, 20.0);
        self.set_zoom_at(target_zoom, self.cursor_pos);
    }

    /// Resets the canvas zoom factor to `1.0` (100%) and clamps scroll offsets.
    pub fn reset_zoom(&mut self) {
        self.pending_scroll = None;
        self.zoom = 1.0;
        self.clamp_scroll();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Converts a logical window coordinate `(x, y)` into logical document coordinates,
    /// accounting for the navigation bar offset, canvas zoom factor, and scroll offset.
    #[inline]
    pub fn window_to_doc_point(&self, point: Point) -> Point {
        let nav_bar_h = self.nav_bar_height();
        let z = self.zoom.max(0.01);
        Point::new(
            point.x / z + self.scroll_x,
            (point.y - nav_bar_h) / z + self.scroll_y,
        )
    }

    /// Returns whether the vertical scrollbar is currently being dragged.
    pub fn is_dragging_v_scrollbar(&self) -> bool {
        self.is_dragging_scrollbar
    }

    /// Returns whether the horizontal scrollbar is currently being dragged.
    pub fn is_dragging_h_scrollbar(&self) -> bool {
        self.is_dragging_h_scrollbar
    }

    /// Returns the accumulated pending scroll deltas awaiting dispatch, if any.
    pub fn pending_scroll(&self) -> Option<PendingScroll> {
        self.pending_scroll
    }

    /// Returns the current cursor position in logical window coordinates, if any.
    pub fn cursor_pos(&self) -> Option<Point> {
        self.cursor_pos
    }

    /// Sets or clears the current cursor position in logical window coordinates.
    pub fn set_cursor_pos(&mut self, pos: Option<Point>) {
        self.cursor_pos = pos;
    }

    /// Queues a scroll delta for event coalescing.
    ///
    /// Accumulates raw mouse wheel / trackpad deltas during a frame turn without
    /// triggering DAG re-evaluation, then schedules a redraw. The accumulated
    /// delta will be dispatched once before rendering in [`flush_pending_scroll`](Self::flush_pending_scroll).
    pub fn queue_scroll(&mut self, delta_x: f64, delta_y: f64) {
        let pending = self.pending_scroll.get_or_insert_with(PendingScroll::default);
        pending.delta_x += delta_x;
        pending.delta_y += delta_y;
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Flushes any pending accumulated scroll delta, dispatching it to the hit component
    /// or outer window layout. Returns `true` if a scroll event was flushed.
    pub fn flush_pending_scroll(&mut self) -> bool {
        if let Some(pending) = self.pending_scroll.take() {
            if !pending.is_empty() {
                self.dispatch_scroll(pending.delta_x, pending.delta_y);
                return true;
            }
        }
        false
    }

    /// Dispatches a scroll delta to either the inspector panel, the targeted component
    /// under the cursor (e.g. ScrollView), or the window document.
    pub fn dispatch_scroll(&mut self, delta_x: f64, delta_y: f64) {
        let scale = self.window.as_ref().map(|w| w.scale_factor()).unwrap_or(1.0);
        let (win_w, win_h) = if let Some(w) = &self.window {
            let size = w.inner_size();
            (size.width as f64 / scale, size.height as f64 / scale)
        } else {
            (self.config.width as f64, self.config.height as f64)
        };
        let nav_bar_h = self.nav_bar_height();
        let viewport_h = (win_h - nav_bar_h).max(1.0);
        let canvas_w = if self.inspect_mode {
            (win_w - self.panel_component.width).max(100.0)
        } else {
            win_w
        };
        let z = self.zoom.max(0.01);
        let doc_delta_x = delta_x / z;
        let doc_delta_y = delta_y / z;

        if let Some(point) = self.cursor_pos {
            // Ignore scroll gestures on the navigation bar itself
            if point.y < nav_bar_h {
                return;
            }

            let panel_x = win_w - self.panel_component.width;

            if self.inspect_mode && point.x >= panel_x {
                let panel_y = point.y - nav_bar_h;
                let divider_y = self.panel_component.divider_y(viewport_h);
                if panel_y < divider_y {
                    let tree_items = crate::inspector::build_tree_items_from_layout(
                        self.layout(),
                        &self.inspector_state,
                    );
                    let max_scroll_y = self.panel_component.max_scroll(tree_items.len(), viewport_h);
                    let max_scroll_x = self.panel_component.max_tree_scroll_x(&tree_items);
                    if delta_y.abs() > 0.0 {
                        self.inspector_state.scroll_by(-delta_y, max_scroll_y);
                    }
                    if delta_x.abs() > 0.0 {
                        self.inspector_state.scroll_x_by(-delta_x, max_scroll_x);
                    }
                } else {
                    let max_detail_scroll_y = self.panel_component.max_detail_scroll_with_state(
                        self.selected_node,
                        self.layout(),
                        Some(&self.inspector_state),
                        viewport_h,
                    );
                    let max_detail_scroll_x = self.panel_component.max_detail_scroll_x(
                        self.selected_node,
                        self.layout(),
                        Some(&self.inspector_state),
                    );
                    if delta_y.abs() > 0.0 {
                        self.inspector_state.scroll_detail_by(-delta_y, max_detail_scroll_y);
                    }
                    if delta_x.abs() > 0.0 {
                        self.inspector_state.scroll_detail_x_by(-delta_x, max_detail_scroll_x);
                    }
                }
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
                return;
            }

            let doc_point = self.window_to_doc_point(point);
            let mut handled = false;
            if let Some(ref hit_res) = self.layout().hit_test(doc_point) {
                let scroll_event = Event::new(
                    EventKind::Scroll {
                        delta_x: doc_delta_x,
                        delta_y: doc_delta_y,
                    },
                    doc_point,
                    hit_res.local_point,
                    self.modifiers,
                    hit_res.target,
                );
                handled = self.dispatch_event_with_bubble(scroll_event, &hit_res.bubble_path);
            }

            // Window document scrolling occurs only if not handled by an inner container:
            if !handled {
                let mut changed = false;
                if self.is_vscroll_active() {
                    let max_scroll = self.max_scroll_y(viewport_h);
                    let old_scroll = self.scroll_y;
                    self.scroll_y = (self.scroll_y - doc_delta_y).clamp(0.0, max_scroll);
                    if (self.scroll_y - old_scroll).abs() > 0.001 {
                        changed = true;
                    }
                }
                if self.is_hscroll_active() {
                    let max_scroll_x = self.max_scroll_x(canvas_w);
                    let old_scroll_x = self.scroll_x;
                    self.scroll_x = (self.scroll_x - doc_delta_x).clamp(0.0, max_scroll_x);
                    if (self.scroll_x - old_scroll_x).abs() > 0.001 {
                        changed = true;
                    }
                }
                if changed {
                    self.sync_window_scroll();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
        } else {
            // No cursor position known; fall back to scrolling window document
            let mut changed = false;
            if self.is_vscroll_active() {
                let max_scroll = self.max_scroll_y(viewport_h);
                let old_scroll = self.scroll_y;
                self.scroll_y = (self.scroll_y - doc_delta_y).clamp(0.0, max_scroll);
                if (self.scroll_y - old_scroll).abs() > 0.001 {
                    changed = true;
                }
            }
            if self.is_hscroll_active() {
                let max_scroll_x = self.max_scroll_x(canvas_w);
                let old_scroll_x = self.scroll_x;
                self.scroll_x = (self.scroll_x - doc_delta_x).clamp(0.0, max_scroll_x);
                if (self.scroll_x - old_scroll_x).abs() > 0.001 {
                    changed = true;
                }
            }
            if changed {
                self.sync_window_scroll();
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
        }
    }

    /// Dispatches a cursor movement in logical window coordinates `(x, y)`.
    /// Respects active pointer capture if set, routing moves directly to the captured node.
    pub fn dispatch_cursor_moved(&mut self, point: Point) -> bool {
        self.cursor_pos = Some(point);

        if let Some(target_id) = self.captured_node {
            let doc_point = self.window_to_doc_point(point);
            if let Some(target_node) = self.layout().get_node(target_id) {
                let (sx, sy) = self.layout().clip_scroll_offset(target_node.clip);
                let local_point = Point::new(
                    doc_point.x + sx - target_node.rect.x,
                    doc_point.y + sy - target_node.rect.y,
                );
                let bubble = self.layout().bubble_path_for_node(target_id);
                let move_event = Event::new(
                    EventKind::PointerMove,
                    doc_point,
                    local_point,
                    self.modifiers,
                    target_id,
                );
                return self.dispatch_event_with_bubble(move_event, &bubble);
            } else {
                self.captured_node = None;
            }
        }

        let doc_point = self.window_to_doc_point(point);
        let hit = self.layout().hit_test(doc_point);
        let new_hovered = hit.as_ref().map(|h| h.target);

        let mut handled = false;
        if new_hovered != self.hovered_node {
            let old_bubble = self
                .hovered_node
                .map(|old_id| self.layout().bubble_path_for_node(old_id))
                .unwrap_or_default();
            let new_bubble = hit
                .as_ref()
                .map(|h| h.bubble_path.as_slice())
                .unwrap_or(&[]);

            if let Some(old_id) = self.hovered_node {
                let leave_path: Vec<NodeId> = old_bubble
                    .iter()
                    .copied()
                    .filter(|id| !new_bubble.contains(id))
                    .collect();
                if !leave_path.is_empty() {
                    let leave_event = Event::new(
                        EventKind::PointerLeave,
                        doc_point,
                        Point::new(0.0, 0.0),
                        self.modifiers,
                        old_id,
                    );
                    handled |= self.dispatch_event_with_bubble(leave_event, &leave_path);
                }
            }

            if let Some(ref hit_res) = hit {
                let enter_path: Vec<NodeId> = hit_res
                    .bubble_path
                    .iter()
                    .copied()
                    .filter(|id| !old_bubble.contains(id))
                    .collect();
                if !enter_path.is_empty() {
                    let enter_event = Event::new(
                        EventKind::PointerEnter,
                        doc_point,
                        hit_res.local_point,
                        self.modifiers,
                        hit_res.target,
                    );
                    handled |= self.dispatch_event_with_bubble(enter_event, &enter_path);
                }
            }

            self.hovered_node = new_hovered;
        }

        if let Some(ref hit_res) = hit {
            let move_event = Event::new(
                EventKind::PointerMove,
                doc_point,
                hit_res.local_point,
                self.modifiers,
                hit_res.target,
            );
            handled |= self.dispatch_event_with_bubble(move_event, &hit_res.bubble_path);
        }

        handled
    }

    /// Dispatches a mouse input event (Pressed / Released) at logical window coordinates `(x, y)`.
    /// Respects active pointer capture if set.
    pub fn dispatch_mouse_input(
        &mut self,
        state: winit::event::ElementState,
        button: MouseButton,
        point: Point,
    ) -> bool {
        self.cursor_pos = Some(point);
        let doc_point = self.window_to_doc_point(point);
        let hit = self.layout().hit_test(doc_point);

        match state {
            winit::event::ElementState::Pressed => {
                let focus_target = hit.as_ref().and_then(|h| {
                    h.bubble_path.iter().copied().find(|&id| {
                        self.layout().get_node(id).is_some_and(|n| {
                            if let Some(v) = n.properties.get("tabindex").and_then(|t| t.as_f64()) {
                                return v >= 0.0;
                            }
                            n.event_handlers.contains_key("on_focus")
                        })
                    })
                });
                self.set_focused_node(focus_target);

                if let Some(ref hit_res) = hit {
                    self.pressed_node = Some((hit_res.target, button));
                    let down_event = Event::new(
                        EventKind::PointerDown { button },
                        doc_point,
                        hit_res.local_point,
                        self.modifiers,
                        hit_res.target,
                    );
                    self.dispatch_event_with_bubble(down_event, &hit_res.bubble_path)
                } else {
                    self.pressed_node = None;
                    false
                }
            }
            winit::event::ElementState::Released => {
                if let Some(captured_id) = self.captured_node.take() {
                    self.pressed_node = None;
                    if let Some(captured_node) = self.layout().get_node(captured_id) {
                        let (sx, sy) = self.layout().clip_scroll_offset(captured_node.clip);
                        let local_point = Point::new(
                            doc_point.x + sx - captured_node.rect.x,
                            doc_point.y + sy - captured_node.rect.y,
                        );
                        let bubble = self.layout().bubble_path_for_node(captured_id);
                        let up_event = Event::new(
                            EventKind::PointerUp { button },
                            doc_point,
                            local_point,
                            self.modifiers,
                            captured_id,
                        );
                        let mut handled = self.dispatch_event_with_bubble(up_event, &bubble);

                        if let Some(ref hit_res) = hit {
                            if hit_res.bubble_path.contains(&captured_id) {
                                let click_event = Event::new(
                                    EventKind::Click { button },
                                    doc_point,
                                    local_point,
                                    self.modifiers,
                                    captured_id,
                                );
                                handled |= self.dispatch_event_with_bubble(click_event, &bubble);
                            }
                        }
                        return handled;
                    }
                    false
                } else if let Some((pressed_id, pressed_btn)) = self.pressed_node.take() {
                    if let Some(ref hit_res) = hit {
                        let up_event = Event::new(
                            EventKind::PointerUp { button },
                            doc_point,
                            hit_res.local_point,
                            self.modifiers,
                            hit_res.target,
                        );
                        let mut handled = self.dispatch_event_with_bubble(up_event, &hit_res.bubble_path);

                        if pressed_btn == button {
                            let pressed_bubble = self.layout().bubble_path_for_node(pressed_id);
                            if let Some(common_idx) = hit_res
                                .bubble_path
                                .iter()
                                .position(|id| !id.is_window() && pressed_bubble.contains(id))
                            {
                                let click_bubble = &hit_res.bubble_path[common_idx..];
                                let click_event = Event::new(
                                    EventKind::Click { button },
                                    doc_point,
                                    hit_res.local_point,
                                    self.modifiers,
                                    click_bubble[0],
                                );
                                handled |= self.dispatch_event_with_bubble(click_event, click_bubble);
                            }
                        }
                        handled
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
        }
    }

    /// Computes the total content width across all active unclipped layout nodes
    /// (excluding nodes whose horizontal geometry depends on `window.scroll_x`).
    pub fn content_width(&self) -> f64 {
        let mut max_x: f64 = 0.0;
        for node in &self.layout().nodes {
            if node.active && node.clip.is_none() && !node.scroll_x_dependent {
                max_x = max_x.max(node.rect.x + node.rect.width);
            }
        }
        max_x
    }

    /// Computes the total content height across all active unclipped layout nodes
    /// (excluding nodes whose vertical geometry depends on `window.scroll_y`).
    pub fn content_height(&self) -> f64 {
        let mut max_y: f64 = 0.0;
        for node in &self.layout().nodes {
            if node.active && node.clip.is_none() && !node.scroll_y_dependent {
                max_y = max_y.max(node.rect.y + node.rect.height);
            }
        }
        max_y
    }

    /// Computes the maximum vertical scroll offset for a given viewport height.
    pub fn max_scroll_y(&self, viewport_h: f64) -> f64 {
        let z = self.zoom.max(0.01);
        let visible_h = viewport_h / z;
        let base_h = self.content_height().max(self.window_min_height());
        let content_h = if z > 1.001 {
            base_h.max(viewport_h)
        } else {
            base_h
        };
        (content_h - visible_h).max(0.0)
    }

    /// Computes the maximum horizontal scroll offset for a given viewport width.
    pub fn max_scroll_x(&self, viewport_w: f64) -> f64 {
        let z = self.zoom.max(0.01);
        let visible_w = viewport_w / z;
        let base_w = self.content_width().max(self.window_min_width());
        let content_w = if z > 1.001 {
            base_w.max(viewport_w)
        } else {
            base_w
        };
        (content_w - visible_w).max(0.0)
    }

    /// Returns the total logical window dimensions: `(width, height)`.
    fn logical_window_size(&self) -> (f64, f64) {
        let scale = self.window.as_ref().map(|w| w.scale_factor()).unwrap_or(1.0);
        if let Some(w) = &self.window {
            let size = w.inner_size();
            let w_logical = if size.width > 0 {
                size.width as f64 / scale
            } else {
                self.config.width as f64
            };
            let h_logical = if size.height > 0 {
                size.height as f64 / scale
            } else {
                self.config.height as f64
            };
            (w_logical, h_logical)
        } else if let Some(surface) = &self.surface {
            (
                surface.config.width as f64 / scale,
                surface.config.height as f64 / scale,
            )
        } else {
            (self.config.width as f64, self.config.height as f64)
        }
    }

    /// Returns the logical viewport dimensions available for document content: `(width, height)`.
    pub fn viewport_size(&self) -> (f64, f64) {
        let (win_w, win_h) = self.logical_window_size();
        let nav_bar_h = self.nav_bar_height();
        let vp_w = if self.inspect_mode {
            (win_w - self.panel_component.width).max(100.0)
        } else {
            win_w
        };
        let vp_h = (win_h - nav_bar_h).max(1.0);
        (vp_w, vp_h)
    }

    /// Returns whether vertical scrolling is enabled on the ambient window.
    #[inline]
    pub fn is_vscroll_enabled(&self) -> bool {
        let default = crate::compiler::expand::builtins::DEFAULT_WINDOW_VSCROLL;
        if let Some(val) = self.layout().values.get(&VarId::new(NodeId::WINDOW, "vscroll")) {
            val.as_bool().unwrap_or(default)
        } else {
            default
        }
    }

    /// Returns whether horizontal scrolling is enabled on the ambient window.
    #[inline]
    pub fn is_hscroll_enabled(&self) -> bool {
        let default = crate::compiler::expand::builtins::DEFAULT_WINDOW_HSCROLL;
        if let Some(val) = self.layout().values.get(&VarId::new(NodeId::WINDOW, "hscroll")) {
            val.as_bool().unwrap_or(default)
        } else {
            default
        }
    }

    /// Returns the declared `\Window(min_width: ...)` floor in logical pixels (`0.0` if unset).
    #[inline]
    pub fn window_min_width(&self) -> f64 {
        self.layout()
            .values
            .get(&VarId::new(NodeId::WINDOW, "min_width"))
            .and_then(|v| v.as_f64())
            .unwrap_or(crate::compiler::expand::builtins::DEFAULT_WINDOW_MIN_WIDTH)
            .max(0.0)
    }

    /// Returns the declared `\Window(min_height: ...)` floor in logical pixels (`0.0` if unset).
    #[inline]
    pub fn window_min_height(&self) -> f64 {
        self.layout()
            .values
            .get(&VarId::new(NodeId::WINDOW, "min_height"))
            .and_then(|v| v.as_f64())
            .unwrap_or(crate::compiler::expand::builtins::DEFAULT_WINDOW_MIN_HEIGHT)
            .max(0.0)
    }

    /// Returns whether vertical scrolling is currently active (explicit `vscroll: true`,
    /// zoomed in, or viewport height below `\Window(min_height: ...)`).
    #[inline]
    pub fn is_vscroll_active(&self) -> bool {
        let (_, vp_h) = self.viewport_size();
        self.is_vscroll_enabled() || self.zoom > 1.001 || vp_h + 0.5 < self.window_min_height()
    }

    /// Returns whether horizontal scrolling is currently active (explicit `hscroll: true`,
    /// zoomed in, or viewport width below `\Window(min_width: ...)`).
    #[inline]
    pub fn is_hscroll_active(&self) -> bool {
        let (vp_w, _) = self.viewport_size();
        self.is_hscroll_enabled() || self.zoom > 1.001 || vp_w + 0.5 < self.window_min_width()
    }

    /// Computes the optional OS window minimum inner size hint `(min_w, min_h)` in logical pixels.
    ///
    /// Applies `min_width` when `hscroll` is disabled and `min_height` (+ nav bar height) when
    /// `vscroll` is disabled, while still preserving forced-scroll fallback if the OS or inspector
    /// panel shrinks the viewport below the declared floor.
    pub fn os_min_inner_size(&self) -> Option<(f64, f64)> {
        let min_w = if !self.is_hscroll_enabled() && self.window_min_width() > 0.0 {
            self.window_min_width()
        } else {
            0.0
        };
        let min_h = if !self.is_vscroll_enabled() && self.window_min_height() > 0.0 {
            self.window_min_height() + self.nav_bar_height()
        } else {
            0.0
        };
        if min_w > 0.0 || min_h > 0.0 {
            Some((min_w.max(1.0), min_h.max(1.0)))
        } else {
            None
        }
    }

    /// Updates the OS window minimum inner size hint from `\Window(min_width, min_height)` and scroll flags.
    pub fn update_window_min_size(&self) {
        if let Some(window) = &self.window {
            let min_size = self
                .os_min_inner_size()
                .map(|(w, h)| LogicalSize::new(w, h));
            window.set_min_inner_size(min_size);
        }
    }

    /// Updates the OS window title using ambient `window.title` if set,
    /// or falling back to the document filename or config title.
    pub fn update_window_title(&self) {
        if let Some(window) = &self.window {
            if let Some(title_val) = self.layout().values.get(&VarId::new(NodeId::WINDOW, "title")) {
                if let Some(title_str) = title_val.as_str() {
                    window.set_title(title_str);
                    return;
                }
            }
            if let Some(ref path) = self.watch_path {
                let filename = path.file_name().unwrap_or_default().to_string_lossy();
                window.set_title(&format!("DirectedType - {filename}"));
            } else {
                window.set_title(&self.config.title);
            }
        }
    }

    /// Pushes the viewer's current `(scroll_x, scroll_y)` into `CompiledDocument`'s ambient
    /// `window.scroll_x` / `window.scroll_y` DAG ports (no-op if unchanged).
    fn sync_window_scroll(&mut self) {
        let sx = self.scroll_x;
        let sy = self.scroll_y;
        if let Some(compiled) = self.compiled.as_mut() {
            let _ = compiled.set_window_scroll(sx, sy);
        }
    }

    /// Clamps the vertical and horizontal scroll positions so that the viewport
    /// does not scroll past the boundaries of the document content.
    pub fn clamp_scroll(&mut self) {
        let (vp_w, vp_h) = self.viewport_size();
        if !self.is_vscroll_active() {
            self.scroll_y = 0.0;
        } else {
            let content_h = self.content_height().max(self.window_min_height());
            if content_h > 0.0 || self.zoom > 1.001 {
                let max_scroll_y = self.max_scroll_y(vp_h);
                self.scroll_y = self.scroll_y.clamp(0.0, max_scroll_y);
            }
        }
        if !self.is_hscroll_active() {
            self.scroll_x = 0.0;
        } else {
            let content_w = self.content_width().max(self.window_min_width());
            if content_w > 0.0 || self.zoom > 1.001 {
                let max_scroll_x = self.max_scroll_x(vp_w);
                self.scroll_x = self.scroll_x.clamp(0.0, max_scroll_x);
            }
        }
        self.sync_window_scroll();
    }

    /// Scrolls vertically to a target Y position, clamping to valid scroll range.
    pub fn scroll_to_y(&mut self, target_y: f64) {
        self.pending_scroll = None;
        if !self.is_vscroll_active() {
            self.scroll_y = 0.0;
            self.sync_window_scroll();
            return;
        }
        let (_vp_w, vp_h) = self.viewport_size();
        let max_scroll = self.max_scroll_y(vp_h);
        self.scroll_y = target_y.clamp(0.0, max_scroll);
        self.sync_window_scroll();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Scrolls horizontally to a target X position, clamping to valid scroll range.
    pub fn scroll_to_x(&mut self, target_x: f64) {
        self.pending_scroll = None;
        if !self.is_hscroll_active() {
            self.scroll_x = 0.0;
            self.sync_window_scroll();
            return;
        }
        let (vp_w, _vp_h) = self.viewport_size();
        let max_scroll = self.max_scroll_x(vp_w);
        self.scroll_x = target_x.clamp(0.0, max_scroll);
        self.sync_window_scroll();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Scrolls to bring a specific node into view at the top of the viewport.
    pub fn scroll_to_node(&mut self, node_id: NodeId) -> bool {
        let target_y = if let Some(node) = self.layout().get_node(node_id) {
            if !node.fragments.is_empty() {
                node.fragments[0].y
            } else {
                node.rect.y
            }
        } else {
            return false;
        };
        self.scroll_to_y(target_y);
        true
    }

    /// Resolves an anchor link (e.g. `"#section"` or `"#/scope/target"`) and scrolls the window to it.
    pub fn scroll_to_anchor(&mut self, source_node: Option<NodeId>, url: &str) -> bool {
        let from_node = source_node.unwrap_or(NodeId(0));
        if let Some((target_id, _scope_id)) = self.layout().resolve_anchor(from_node, url) {
            self.target_node = Some(target_id);
            self.set_focused_node(Some(target_id));
            let scrolled = self.scroll_to_node(target_id);
            if scrolled {
                self.update_url_with_anchor(url);
            }
            scrolled
        } else {
            false
        }
    }

    /// Returns the currently focused node ID, if any.
    pub fn focused_node(&self) -> Option<NodeId> {
        self.focused_node
    }

    /// Returns the active in-page navigation target node ID, if any.
    pub fn target_node(&self) -> Option<NodeId> {
        self.target_node
    }

    /// Sets the active in-page navigation target node ID.
    pub fn set_target_node(&mut self, target: Option<NodeId>) {
        self.target_node = target;
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Sets the currently focused node, dispatching `Blur` to the previous node and `Focus` to the new node.
    pub fn set_focused_node(&mut self, new_focus: Option<NodeId>) {
        if self.focused_node == new_focus {
            return;
        }

        let old_focus = self.focused_node;
        self.focused_node = new_focus;

        if let Some(compiled) = &mut self.compiled {
            compiled.focused_node = new_focus;
        }

        if let Some(old_id) = old_focus {
            let blur_event = Event::new(
                EventKind::Blur,
                Point::default(),
                Point::default(),
                self.modifiers,
                old_id,
            );
            let bubble = self.layout().bubble_path_for_node(old_id);
            self.dispatch_event_with_bubble(blur_event, &bubble);
        }

        if let Some(new_id) = new_focus {
            let focus_event = Event::new(
                EventKind::Focus,
                Point::default(),
                Point::default(),
                self.modifiers,
                new_id,
            );
            let bubble = self.layout().bubble_path_for_node(new_id);
            self.dispatch_event_with_bubble(focus_event, &bubble);
        }

        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Returns all focusable nodes in reading order (top-to-bottom, left-to-right).
    pub fn focusable_nodes(&self) -> Vec<NodeId> {
        let mut focusable = Vec::new();
        let layout = self.layout();
        for node in &layout.nodes {
            if !node.active || node.id.is_window() {
                continue;
            }

            // Check tabindex override
            if let Some(val) = node.properties.get("tabindex").and_then(|v| v.as_f64()) {
                if val >= 0.0 {
                    focusable.push(node);
                }
                continue;
            }

            if node.event_handlers.contains_key("on_focus") {
                focusable.push(node);
            }
        }

        focusable.sort_by(|a, b| {
            let ay = if !a.fragments.is_empty() { a.fragments[0].y } else { a.rect.y };
            let by = if !b.fragments.is_empty() { b.fragments[0].y } else { b.rect.y };
            ay.partial_cmp(&by).unwrap_or(std::cmp::Ordering::Equal).then_with(|| {
                let ax = if !a.fragments.is_empty() { a.fragments[0].x } else { a.rect.x };
                let bx = if !b.fragments.is_empty() { b.fragments[0].x } else { b.rect.x };
                ax.partial_cmp(&bx).unwrap_or(std::cmp::Ordering::Equal)
            })
        });

        focusable.into_iter().map(|n| n.id).collect()
    }

    /// Advances focus to the next focusable node in reading order.
    pub fn focus_next(&mut self) -> Option<NodeId> {
        let focusable = self.focusable_nodes();
        if focusable.is_empty() {
            return None;
        }

        let next_idx = match self.focused_node {
            Some(curr) => {
                if let Some(pos) = focusable.iter().position(|&id| id == curr) {
                    (pos + 1) % focusable.len()
                } else {
                    // curr is not in focusable list (e.g. an in-page navigation Anchor target or container).
                    // Advance to the first focusable node whose reading position is after curr:
                    let curr_node = self.layout().get_node(curr);
                    let (curr_y, curr_x) = if let Some(n) = curr_node {
                        let y = if !n.fragments.is_empty() { n.fragments[0].y } else { n.rect.y };
                        let x = if !n.fragments.is_empty() { n.fragments[0].x } else { n.rect.x };
                        (y, x)
                    } else {
                        (0.0, 0.0)
                    };

                    let pos_after = focusable.iter().position(|&id| {
                        if let Some(n) = self.layout().get_node(id) {
                            let y = if !n.fragments.is_empty() { n.fragments[0].y } else { n.rect.y };
                            let x = if !n.fragments.is_empty() { n.fragments[0].x } else { n.rect.x };
                            y > curr_y || ((y - curr_y).abs() < 1.0 && x > curr_x)
                        } else {
                            false
                        }
                    });
                    pos_after.unwrap_or(0)
                }
            }
            None => 0,
        };

        let next_id = focusable[next_idx];
        self.set_focused_node(Some(next_id));
        self.scroll_into_view(next_id);
        Some(next_id)
    }

    /// Moves focus to the previous focusable node in reading order.
    pub fn focus_previous(&mut self) -> Option<NodeId> {
        let focusable = self.focusable_nodes();
        if focusable.is_empty() {
            return None;
        }

        let prev_idx = match self.focused_node {
            Some(curr) => {
                if let Some(pos) = focusable.iter().position(|&id| id == curr) {
                    if pos == 0 {
                        focusable.len() - 1
                    } else {
                        pos - 1
                    }
                } else {
                    // curr is not in focusable list (e.g. an in-page navigation Anchor target).
                    // Move to the last focusable node whose reading position is before curr:
                    let curr_node = self.layout().get_node(curr);
                    let (curr_y, curr_x) = if let Some(n) = curr_node {
                        let y = if !n.fragments.is_empty() { n.fragments[0].y } else { n.rect.y };
                        let x = if !n.fragments.is_empty() { n.fragments[0].x } else { n.rect.x };
                        (y, x)
                    } else {
                        (0.0, 0.0)
                    };

                    let pos_before = focusable.iter().rposition(|&id| {
                        if let Some(n) = self.layout().get_node(id) {
                            let y = if !n.fragments.is_empty() { n.fragments[0].y } else { n.rect.y };
                            let x = if !n.fragments.is_empty() { n.fragments[0].x } else { n.rect.x };
                            y < curr_y || ((y - curr_y).abs() < 1.0 && x < curr_x)
                        } else {
                            false
                        }
                    });
                    pos_before.unwrap_or(focusable.len() - 1)
                }
            }
            None => focusable.len() - 1,
        };

        let prev_id = focusable[prev_idx];
        self.set_focused_node(Some(prev_id));
        self.scroll_into_view(prev_id);
        Some(prev_id)
    }

    /// Ensures that the given node is visible within the viewport, scrolling vertically if necessary.
    pub fn scroll_into_view(&mut self, node_id: NodeId) -> bool {
        let node = match self.layout().get_node(node_id) {
            Some(n) => n,
            None => return false,
        };

        let (node_y, node_h) = if !node.fragments.is_empty() {
            let f = &node.fragments[0];
            (f.y, f.height)
        } else {
            (node.rect.y, node.rect.height)
        };

        let (_vp_w, win_h) = self.viewport_size();

        let max_scroll = self.max_scroll_y(win_h);
        let padding = 20.0;

        let node_top = node_y;
        let node_bottom = node_y + node_h;

        let view_top = self.scroll_y;
        let view_bottom = self.scroll_y + win_h;

        let new_scroll_y = if node_top < view_top + padding {
            (node_top - padding).clamp(0.0, max_scroll)
        } else if node_bottom > view_bottom - padding {
            (node_bottom + padding - win_h).clamp(0.0, max_scroll)
        } else {
            return false;
        };

        if (new_scroll_y - self.scroll_y).abs() > 0.001 {
            self.scroll_y = new_scroll_y;
            self.sync_window_scroll();
            if let Some(w) = &self.window {
                w.request_redraw();
            }
            true
        } else {
            false
        }
    }

    /// Activates the currently focused node (e.g. triggering click and link navigation).
    pub fn activate_focused_node(&mut self) -> bool {
        let target_id = match self.focused_node {
            Some(id) => id,
            None => return false,
        };

        let bubble_path = self.layout().bubble_path_for_node(target_id);
        let node = match self.layout().get_node(target_id) {
            Some(n) => n,
            None => return false,
        };

        let (px, py) = if !node.fragments.is_empty() {
            (node.fragments[0].x, node.fragments[0].y)
        } else {
            (node.rect.x, node.rect.y)
        };
        let doc_point = Point::new(px, py);

        let click_event = Event::new(
            EventKind::Click { button: MouseButton::Left },
            doc_point,
            Point::default(),
            self.modifiers,
            target_id,
        );
        self.dispatch_event_with_bubble(click_event, &bubble_path);

        true
    }

    /// Executes a high-level context action emitted during component interaction.
    pub fn execute_action(&mut self, action: ContextAction) {
        self.execute_action_with_context(action, None);
    }

    /// Executes a high-level context action with optional link anchor context.
    pub fn execute_action_with_context(&mut self, action: ContextAction, link_anchor: Option<&str>) {
        match action {
            ContextAction::ScrollToNode { target, container } => {
                if let Some(pane_id) = container {
                    if let Some(compiled) = &mut self.compiled {
                        if let Ok(changed) = compiled.scroll_container_to_node(pane_id, target) {
                            if !changed.is_empty() {
                                if let Some(window) = &self.window {
                                    window.request_redraw();
                                }
                            }
                        }
                    }
                    self.target_node = Some(target);
                    self.set_focused_node(Some(target));
                } else {
                    self.target_node = Some(target);
                    self.set_focused_node(Some(target));
                    self.scroll_to_node(target);
                }

                // If this scroll was triggered by an anchor link or target node has an anchor name, update the URL bar
                let anchor_str = link_anchor.map(|s| s.to_string()).or_else(|| {
                    self.layout()
                        .get_node(target)
                        .and_then(|n| n.anchor_name.clone().map(|a| format!("#{a}")))
                });
                if let Some(a) = anchor_str {
                    self.update_url_with_anchor(&a);
                }
            }
            ContextAction::OpenUrl { url } => {
                println!("[Viewer] Opening link: {}", url);
                let is_dt_target = url.ends_with(".dt")
                    || url.contains(".dt#")
                    || url.starts_with('#')
                    || (!url.contains("://") && !url.starts_with("mailto:"));
                if is_dt_target && self.navigate_to(&url).is_ok() {
                    return;
                }
                #[cfg(target_os = "macos")]
                let _ = std::process::Command::new("open").arg(&url).spawn();
                #[cfg(target_os = "linux")]
                let _ = std::process::Command::new("xdg-open").arg(&url).spawn();
                #[cfg(target_os = "windows")]
                let _ = std::process::Command::new("cmd").args(["/C", "start", "", &url]).spawn();
            }
            ContextAction::SetFocus { target } => {
                self.set_focused_node(target);
            }
            ContextAction::CapturePointer(target) => {
                self.captured_node = Some(target);
            }
            ContextAction::ReleasePointer => {
                self.captured_node = None;
            }
            ContextAction::InvokeCallback {
                target,
                method,
                payload,
            } => {
                let mut need_redraw = false;
                if let Some(compiled) = &mut self.compiled {
                    if let Ok(changed) = compiled.dispatch_callback(target, &method, payload) {
                        if !changed.is_empty() {
                            need_redraw = true;
                        }
                    }
                }
                if need_redraw {
                    self.clamp_scroll();
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            }
        }
    }

    fn dispatch_event_with_bubble(&mut self, mut event: Event, bubble_path: &[NodeId]) -> bool {
        event.bubble_path = bubble_path.to_vec();

        // Extract clicked anchor url if any node in bubble_path is a link with url containing '#'
        let clicked_anchor = bubble_path.iter().find_map(|&id| {
            self.layout().get_node(id).and_then(|n| {
                n.properties.get("url").and_then(|v| match v {
                    Value::String(s) if s.contains('#') => Some(s.clone()),
                    _ => None,
                })
            })
        });

        let mut actions = Vec::new();
        let mut handled = false;
        let mut need_redraw = false;
        if let Some(compiled) = &mut self.compiled {
            if let Ok(changed_vars) = compiled.dispatch_event(&mut event) {
                if !changed_vars.is_empty() {
                    handled = true;
                    need_redraw = true;
                }
            }
            actions = compiled.take_actions();
        }
        if need_redraw {
            self.clamp_scroll();
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }

        if let Some(handler) = &mut self.event_handler {
            let layout = current_layout(&self.compiled, &self.static_layout);
            for &ancestor_id in bubble_path {
                event.current_target = ancestor_id;
                event.propagation_continued = false;
                handler(&mut event, layout);
                handled = true;
                if !event.propagation_continued {
                    break;
                }
            }
        }

        for action in actions {
            self.execute_action_with_context(action, clicked_anchor.as_deref());
        }

        handled
    }

    /// Attaches the source AST `Document` to enable dynamic layout re-evaluation on window resize.
    pub fn with_document(mut self, doc: Document) -> Self {
        self.doc = Some(doc);
        self
    }

    /// Attaches an active `CompiledDocument` to power reactive state mutations and event dispatching.
    pub fn with_compiled(mut self, mut compiled: CompiledDocument) -> Self {
        if compiled.instances.is_empty() {
            let _ = compiled.attach_registry(&self.component_registry);
        }
        self.focused_node = compiled.focused_node;
        self.compiled = Some(compiled);
        self
    }

    /// Attaches a `ComponentRegistry` for companion component lifecycle and dispatching.
    pub fn with_registry(mut self, registry: ComponentRegistry) -> Self {
        self.component_registry = registry;
        if let Some(compiled) = &mut self.compiled {
            let _ = compiled.attach_registry(&self.component_registry);
        }
        self
    }

    /// Returns a reference to the active `CompiledDocument`, if present.
    pub fn compiled(&self) -> Option<&CompiledDocument> {
        self.compiled.as_ref()
    }

    /// Returns a mutable reference to the active `CompiledDocument`, if present.
    pub fn compiled_mut(&mut self) -> Option<&mut CompiledDocument> {
        self.compiled.as_mut()
    }

    /// Returns a reference to the current resolved layout.
    #[inline]
    pub fn layout(&self) -> &ResolvedLayout {
        current_layout(&self.compiled, &self.static_layout)
    }

    /// Returns a reference to the current AST document, if available.
    pub fn doc(&self) -> Option<&Document> {
        self.doc.as_ref()
    }

    /// Returns a reference to the browser navigation bar, if enabled.
    pub fn browser_bar(&self) -> Option<&BrowserBar> {
        self.browser_bar.as_ref()
    }

    /// Returns a mutable reference to the browser navigation bar, if enabled.
    pub fn browser_bar_mut(&mut self) -> Option<&mut BrowserBar> {
        self.browser_bar.as_mut()
    }

    /// Returns the current navigation bar height (0.0 if disabled, 42.0 if enabled).
    #[inline]
    pub fn nav_bar_height(&self) -> f64 {
        if self.config.show_nav_bar {
            self.browser_bar.as_ref().map(|b| b.height).unwrap_or(42.0)
        } else {
            0.0
        }
    }

    /// Enables or disables the browser navigation bar.
    pub fn with_browser_bar(mut self, enabled: bool) -> Self {
        self.config.show_nav_bar = enabled;
        if enabled && self.browser_bar.is_none() {
            let initial_url = self
                .watch_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            self.browser_bar = Some(BrowserBar::new(initial_url));
        } else if !enabled {
            self.browser_bar = None;
        }
        self
    }

    /// Attaches a file path to watch for live changes.
    pub fn with_watch_path(mut self, path: PathBuf) -> Self {
        if let Some(bar) = &mut self.browser_bar {
            let url_str = path.display().to_string();
            bar.history = NavigationHistory::new(url_str.clone());
            bar.url_bar.set_text(&url_str);
        }
        self.watch_path = Some(path);
        self
    }

    /// Updates the browser bar and navigation history with an anchor on the current document.
    pub fn update_url_with_anchor(&mut self, anchor: &str) {
        let anchor_name = if let Some(idx) = anchor.rfind('#') {
            &anchor[idx + 1..]
        } else {
            anchor
        };
        if anchor_name.is_empty() {
            return;
        }

        let base_url = if let Some(bar) = &self.browser_bar {
            if let Some(cur) = bar.history.current() {
                cur.split('#').next().unwrap_or(cur).to_string()
            } else {
                self.watch_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()
            }
        } else {
            self.watch_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        };

        let new_url = if base_url.is_empty() {
            format!("#{anchor_name}")
        } else {
            format!("{base_url}#{anchor_name}")
        };

        if let Some(bar) = &mut self.browser_bar {
            if bar.history.current() != Some(&new_url) {
                bar.history.push(new_url.clone());
            }
            bar.url_bar.set_text(&new_url);
            bar.url_bar.blur();
        }

        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Navigates the viewer browser to the target file path or document URL.
    pub fn navigate_to(&mut self, target: &str) -> Result<(), String> {
        let trimmed = target.trim();
        if trimmed.is_empty() {
            return Err("Target path is empty".into());
        }

        let trimmed = trimmed.strip_prefix("file://").unwrap_or(trimmed);

        let (file_part, anchor_part) = match trimmed.split_once('#') {
            Some((f, a)) => (f.trim(), Some(a.trim())),
            None => (trimmed, None),
        };

        // If file_part is empty, scroll to anchor in current document
        if file_part.is_empty() {
            if let Some(anchor) = anchor_part {
                let anchor_str = format!("#{anchor}");
                if self.scroll_to_anchor(None, &anchor_str) {
                    return Ok(());
                } else {
                    return Err(format!("Anchor not found: '{anchor_str}'"));
                }
            } else {
                return Ok(());
            }
        }

        let base_dir = self
            .watch_path
            .as_deref()
            .and_then(|p| p.parent())
            .unwrap_or_else(|| std::path::Path::new("."));

        let candidate = PathBuf::from(file_part);
        let resolved = if candidate.exists() {
            candidate
        } else if base_dir.join(&candidate).exists() {
            base_dir.join(&candidate)
        } else if !file_part.ends_with(".dt") && base_dir.join(format!("{file_part}.dt")).exists() {
            base_dir.join(format!("{file_part}.dt"))
        } else if !file_part.ends_with(".dt") && PathBuf::from(format!("{file_part}.dt")).exists() {
            PathBuf::from(format!("{file_part}.dt"))
        } else {
            return Err(format!("File not found: '{}'", file_part));
        };

        // If this is the currently loaded document, just scroll to anchor or top
        let is_same_doc = self.watch_path.as_ref().map_or(false, |p| p == &resolved);
        if is_same_doc {
            if let Some(anchor) = anchor_part {
                let anchor_str = format!("#{anchor}");
                if self.scroll_to_anchor(None, &anchor_str) {
                    return Ok(());
                } else {
                    return Err(format!("Anchor not found: '{anchor_str}'"));
                }
            } else {
                self.scroll_to_y(0.0);
                let display_str = resolved.display().to_string();
                if let Some(bar) = &mut self.browser_bar {
                    bar.history.push(display_str.clone());
                    bar.url_bar.set_text(&display_str);
                    bar.url_bar.blur();
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
                return Ok(());
            }
        }

        let source = std::fs::read_to_string(&resolved)
            .map_err(|e| format!("Failed to read '{}': {e}", resolved.display()))?;

        let doc = parse_document_with_file(&source, &resolved)
            .map_err(|e| format!("Parse error in '{}': {e}", resolved.display()))?;

        let (vp_w, vp_h) = self.viewport_size();
        let (logical_w, logical_h) = (vp_w, vp_h.max(50.0));

        let new_base_dir = resolved.parent().unwrap_or_else(|| std::path::Path::new("."));
        let resolver = FsResolver;
        let compiled = CompiledDocument::compile_with_registry(
            &doc,
            logical_w,
            logical_h,
            new_base_dir,
            &resolver,
            &self.component_registry,
        )
        .map_err(|e| format!("Layout evaluation error in '{}': {e}", resolved.display()))?;

        self.doc = Some(doc);
        self.inspector_state.console_warnings =
            compiled.warnings().iter().map(|w| w.to_string()).collect();
        self.compiled = Some(compiled);
        self.watch_path = Some(resolved.clone());
        self.scroll_x = 0.0;
        self.scroll_y = 0.0;
        self.pending_scroll = None;
        self.hovered_node = None;
        self.selected_node = None;
        self.focused_node = None;
        self.target_node = None;
        self.active_text_selection = None;
        self.is_selecting_text = false;
        self.find_matches.clear();
        self.find_active_index = None;
        self.text_cache.clear();

        let display_str = if let Some(anchor) = anchor_part {
            format!("{}#{}", resolved.display(), anchor)
        } else {
            resolved.display().to_string()
        };
        if let Some(bar) = &mut self.browser_bar {
            bar.history.push(display_str.clone());
            bar.url_bar.set_text(&display_str);
            bar.url_bar.blur();
        }

        if let Some(window) = &self.window {
            self.update_window_title();
            self.update_window_min_size();
            window.request_redraw();
        }

        if let Some(anchor) = anchor_part {
            let anchor_str = format!("#{anchor}");
            self.scroll_to_anchor(None, &anchor_str);
        }

        self.rewatch_current_path();
        println!("[Viewer] Navigated to: {}", display_str);
        Ok(())
    }

    /// Navigates back one step in browser history.
    pub fn go_back(&mut self) -> bool {
        let prev = if let Some(bar) = &mut self.browser_bar {
            bar.history.go_back().map(|s| s.to_string())
        } else {
            None
        };

        if let Some(url) = prev {
            if let Err(e) = self.load_history_document(&url) {
                eprintln!("[Viewer] Error navigating back to '{url}': {e}");
                return false;
            }
            if let Some(bar) = &mut self.browser_bar {
                bar.url_bar.set_text(&url);
                bar.url_bar.blur();
            }
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            println!("[Viewer] Navigated Back to: {url}");
            return true;
        }
        false
    }

    /// Navigates forward one step in browser history.
    pub fn go_forward(&mut self) -> bool {
        let next = if let Some(bar) = &mut self.browser_bar {
            bar.history.go_forward().map(|s| s.to_string())
        } else {
            None
        };

        if let Some(url) = next {
            if let Err(e) = self.load_history_document(&url) {
                eprintln!("[Viewer] Error navigating forward to '{url}': {e}");
                return false;
            }
            if let Some(bar) = &mut self.browser_bar {
                bar.url_bar.set_text(&url);
                bar.url_bar.blur();
            }
            if let Some(window) = &self.window {
                window.request_redraw();
            }
            println!("[Viewer] Navigated Forward to: {url}");
            return true;
        }
        false
    }

    fn load_history_document(&mut self, url: &str) -> Result<(), String> {
        let (file_part, anchor_opt) = match url.split_once('#') {
            Some((f, a)) => (f, Some(a)),
            None => (url, None),
        };

        let is_same_doc = self.watch_path.as_ref().map_or(false, |p| {
            file_part.is_empty()
                || p == &PathBuf::from(file_part)
                || p.ends_with(file_part)
                || PathBuf::from(file_part).ends_with(p.file_name().unwrap_or_default())
        });

        if is_same_doc {
            if let Some(anchor) = anchor_opt {
                self.scroll_to_anchor(None, &format!("#{anchor}"));
            } else {
                self.scroll_to_y(0.0);
            }
            return Ok(());
        }

        let path = PathBuf::from(file_part);
        let source = std::fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read '{}': {e}", path.display()))?;

        let doc = parse_document_with_file(&source, &path)
            .map_err(|e| format!("Parse error in '{}': {e}", path.display()))?;

        let (vp_w, vp_h) = self.viewport_size();
        let (logical_w, logical_h) = (vp_w, vp_h.max(50.0));

        let base_dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
        let resolver = FsResolver;
        let compiled = CompiledDocument::compile_with_registry(
            &doc,
            logical_w,
            logical_h,
            base_dir,
            &resolver,
            &self.component_registry,
        )
        .map_err(|e| format!("Layout evaluation error in '{}': {e}", path.display()))?;

        self.doc = Some(doc);
        self.inspector_state.console_warnings =
            compiled.warnings().iter().map(|w| w.to_string()).collect();
        self.compiled = Some(compiled);
        self.watch_path = Some(path.clone());
        self.scroll_x = 0.0;
        self.scroll_y = 0.0;
        self.pending_scroll = None;
        self.hovered_node = None;
        self.selected_node = None;
        self.focused_node = None;
        self.target_node = None;
        self.active_text_selection = None;
        self.is_selecting_text = false;
        self.find_matches.clear();
        self.find_active_index = None;
        self.text_cache.clear();

        if let Some(_) = &self.window {
            self.update_window_title();
            self.update_window_min_size();
        }

        if let Some(anchor) = anchor_opt {
            self.scroll_to_anchor(None, &format!("#{anchor}"));
        }

        self.rewatch_current_path();
        Ok(())
    }

    /// Re-binds the filesystem hot-reload watcher to the directory of the current file path.
    pub fn rewatch_current_path(&mut self) {
        let path = match &self.watch_path {
            Some(p) => p.clone(),
            None => return,
        };
        let tx = match &self.watch_tx {
            Some(t) => t.clone(),
            None => return,
        };

        let target_filename = path.file_name().map(|n| n.to_os_string());
        let parent_dir = path
            .parent()
            .and_then(|p| if p.as_os_str().is_empty() { None } else { Some(p) })
            .unwrap_or_else(|| std::path::Path::new("."));

        if let Ok(mut watcher) = RecommendedWatcher::new(
            move |res: Result<NotifyEvent, notify::Error>| {
                if let Ok(event) = res {
                    if !event.kind.is_access() {
                        let mut is_image_change = false;
                        for p in &event.paths {
                            if p.extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|ext| {
                                    matches!(
                                        ext.to_ascii_lowercase().as_str(),
                                        "png" | "jpg" | "jpeg" | "svg"
                                    )
                                })
                            {
                                crate::compiler::image::invalidate_cached_image_path(p);
                                crate::render::image::invalidate_vello_svg_cache(p);
                                is_image_change = true;
                            }
                        }
                        let matches = is_image_change
                            || if let Some(target) = &target_filename {
                                event.paths.is_empty()
                                    || event
                                        .paths
                                        .iter()
                                        .any(|p| p.file_name() == Some(target.as_os_str()))
                            } else {
                                true
                            };
                        if matches {
                            let _ = tx.send(());
                        }
                    }
                }
            },
            notify::Config::default(),
        ) {
            if watcher.watch(parent_dir, RecursiveMode::Recursive).is_ok() {
                self._watcher = Some(watcher);
                println!("[HotReload] Watching for live changes in: {}", path.display());
            }
        }
    }

    fn update_layout_for_size(&mut self, logical_w: f64, logical_h: f64) {
        let nav_bar_h = self.nav_bar_height();
        let doc_w = if self.inspect_mode {
            self.panel_component
                .set_width_clamped(self.panel_component.width, logical_w);
            (logical_w - self.panel_component.width).max(100.0)
        } else {
            logical_w
        };
        let doc_h = (logical_h - nav_bar_h).max(50.0);
        if let Some(compiled) = &mut self.compiled {
            let _ = compiled.resize_window(doc_w, doc_h);
        } else if let Some(doc) = &self.doc {
            if let Ok(new_layout) = evaluate_document_with_window(doc, doc_w, doc_h) {
                self.static_layout = new_layout;
            }
        }
    }

    /// Reloads the document from disk and re-renders if parsing and layout evaluation succeed.
    pub fn reload_document(&mut self) {
        self.pending_scroll = None;
        let path = match &self.watch_path {
            Some(p) => p.clone(),
            None => return,
        };

        let source = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("[HotReload] Error reading file '{}': {e}", path.display());
                return;
            }
        };

        let new_doc = match parse_document_with_file(&source, &path) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("[HotReload] Parse error in '{}':\n{e}", path.display());
                return;
            }
        };

        let (vp_w, vp_h) = self.viewport_size();
        let (logical_w, logical_h) = (vp_w, vp_h.max(50.0));

        if let Some(compiled) = &mut self.compiled {
            let base_dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
            let resolver = FsResolver;
            self.component_registry.auto_discover_wasm(&path, &resolver);
            self.component_registry.auto_discover_wasm_for_document(&new_doc, &path, &resolver);
            match CompiledDocument::compile_with_registry(
                &new_doc,
                logical_w,
                logical_h,
                base_dir,
                &resolver,
                &self.component_registry,
            ) {
                Ok(mut new_compiled) => {
                    for (var_id, val) in &compiled.state_overrides {
                        let _ = new_compiled.set_state(var_id.node, &var_id.port, val.clone());
                    }
                    println!(
                        "[HotReload] Successfully reloaded '{}' ({} resolved nodes)",
                        path.display(),
                        new_compiled.layout().nodes.len()
                    );
                    self.doc = Some(new_doc);
                    self.inspector_state.console_warnings =
                        new_compiled.warnings().iter().map(|w| w.to_string()).collect();
                    *compiled = new_compiled;
                    self.active_text_selection = None;
                    self.is_selecting_text = false;
                    self.find_matches.clear();
                    self.find_active_index = None;
                    self.text_cache.clear();
                    self.render_frame();
                    if self.find_open && !self.find_query.is_empty() {
                        self.update_find(false);
                    }
                    if let Some(window) = &self.window {
                        self.update_window_title();
                        self.update_window_min_size();
                        window.request_redraw();
                    }
                }
                Err(e) => {
                    eprintln!("[HotReload] Compile error in '{}':\n{e}", path.display());
                }
            }
        } else {
            match evaluate_document_with_window(&new_doc, logical_w, logical_h) {
                Ok(new_layout) => {
                    println!(
                        "[HotReload] Successfully reloaded '{}' ({} resolved nodes)",
                        path.display(),
                        new_layout.nodes.len()
                    );
                    self.doc = Some(new_doc);
                    self.static_layout = new_layout;
                    self.active_text_selection = None;
                    self.is_selecting_text = false;
                    self.find_matches.clear();
                    self.find_active_index = None;
                    self.text_cache.clear();
                    self.render_frame();
                    if self.find_open && !self.find_query.is_empty() {
                        self.update_find(false);
                    }
                    if let Some(window) = &self.window {
                        self.update_window_title();
                        self.update_window_min_size();
                        window.request_redraw();
                    }
                }
                Err(e) => {
                    eprintln!("[HotReload] Layout evaluation error in '{}':\n{e}", path.display());
                }
            }
        }
    }

    /// Synchronously renders a frame to the current swapchain texture and presents it.
    pub fn render_frame(&mut self) {
        self.flush_pending_scroll();
        self.clamp_scroll();
        let nav_bar_h = self.nav_bar_height();
        let (surface, renderer, window) = match (
            &mut self.surface,
            &mut self.renderer,
            &self.window,
        ) {
            (Some(s), Some(r), Some(w)) => (s, r, w),
            _ => return,
        };

        let width = surface.config.width;
        let height = surface.config.height;
        if width == 0 || height == 0 {
            return;
        }

        // 1. Acquire current surface texture first, handling Occluded and Outdated gracefully
        let surface_texture = match surface.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(st)
            | wgpu::CurrentSurfaceTexture::Suboptimal(st) => st,
            wgpu::CurrentSurfaceTexture::Occluded => {
                // Window is occluded on macOS startup; schedule redraw to present as soon as Cocoa maps it
                window.request_redraw();
                return;
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.render_cx.configure_surface(surface);
                match surface.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(st)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(st) => st,
                    _ => {
                        window.request_redraw();
                        return;
                    }
                }
            }
            wgpu::CurrentSurfaceTexture::Timeout => {
                // Transient timeout during rapid live resize drag; defer to next frame
                window.request_redraw();
                return;
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                self.render_cx.configure_surface(surface);
                window.request_redraw();
                return;
            }
            _ => return,
        };

        let device_handle = &self.render_cx.devices[surface.dev_id];

        let mut scene_opts = self.config.scene_options.clone();
        scene_opts.scale_factor = window.scale_factor() * self.zoom;
        scene_opts.scroll_offset = (self.scroll_x, self.scroll_y);

        let layout = current_layout(&self.compiled, &self.static_layout);

        let doc_scene = build_scene(
            layout,
            &mut self.font_cx,
            &mut self.layout_cx,
            &mut self.text_cache,
            &mut self.clip_cache,
            &scene_opts,
        );

        let scale = window.scale_factor();
        let size = window.inner_size();
        let win_w = if size.width > 0 {
            size.width as f64 / scale
        } else {
            self.config.width as f64
        };
        let win_h = if size.height > 0 {
            size.height as f64 / scale
        } else {
            self.config.height as f64
        };
        let canvas_h = (win_h - nav_bar_h).max(1.0);

        let canvas_w = if self.inspect_mode {
            (win_w - self.panel_component.width).max(100.0)
        } else {
            win_w
        };

        let mut scene = Scene::new();
        let canvas_clip = vello::kurbo::Rect::new(
            0.0,
            nav_bar_h * scale,
            canvas_w * scale,
            (nav_bar_h + canvas_h) * scale,
        );
        scene.push_clip_layer(
            vello::peniko::Fill::NonZero,
            vello::kurbo::Affine::IDENTITY,
            &canvas_clip,
        );
        if nav_bar_h > 0.0 {
            scene.append(
                &doc_scene,
                Some(vello::kurbo::Affine::translate((0.0, nav_bar_h * scale))),
            );
        } else {
            scene.append(&doc_scene, None);
        }
        if !self.find_matches.is_empty() {
            let find_transform = vello::kurbo::Affine::translate((0.0, nav_bar_h * scale))
                * vello::kurbo::Affine::scale(scale * self.zoom)
                * vello::kurbo::Affine::translate((-self.scroll_x, -self.scroll_y));
            let match_brush = vello::peniko::Brush::Solid(Color::from_rgba8(250, 204, 21, 92));
            let active_brush = vello::peniko::Brush::Solid(Color::from_rgba8(249, 115, 22, 132));
            let active_stroke = vello::peniko::Brush::Solid(Color::from_rgba8(234, 88, 12, 220));
            let stroke_style = vello::kurbo::Stroke::new(1.25 / self.zoom.max(0.1));
            for (idx, &m) in self.find_matches.iter().enumerate() {
                let is_active = self.find_active_index == Some(idx);
                for r in self.text_cache.shaped_texts().match_rects(m, layout) {
                    let krect = vello::kurbo::Rect::new(r.x, r.y, r.x + r.width, r.y + r.height);
                    scene.fill(
                        vello::peniko::Fill::NonZero,
                        find_transform,
                        if is_active { &active_brush } else { &match_brush },
                        None,
                        &krect,
                    );
                    if is_active {
                        scene.stroke(
                            &stroke_style,
                            find_transform,
                            &active_stroke,
                            None,
                            &krect,
                        );
                    }
                }
            }
        }
        if let Some(sel) = self.active_text_selection {
            let rects = self.text_cache.shaped_texts().selection_rects(sel, layout);
            if !rects.is_empty() {
                let sel_transform = vello::kurbo::Affine::translate((0.0, nav_bar_h * scale))
                    * vello::kurbo::Affine::scale(scale * self.zoom)
                    * vello::kurbo::Affine::translate((-self.scroll_x, -self.scroll_y));
                let sel_brush = vello::peniko::Brush::Solid(Color::from_rgba8(59, 130, 246, 72));
                for r in rects {
                    let krect = vello::kurbo::Rect::new(r.x, r.y, r.x + r.width, r.y + r.height);
                    scene.fill(
                        vello::peniko::Fill::NonZero,
                        sel_transform,
                        &sel_brush,
                        None,
                        &krect,
                    );
                }
            }
        }
        scene.pop_layer();

        if self.find_open {
            let bar = compute_find_bar_rect(canvas_w, nav_bar_h);
            let mut bar_scene = Scene::new();
            let bg_rr = vello::kurbo::RoundedRect::from_rect(bar, 8.0);
            bar_scene.fill(
                vello::peniko::Fill::NonZero,
                vello::kurbo::Affine::IDENTITY,
                vello::peniko::Brush::Solid(Color::from_rgba8(30, 41, 59, 245)),
                None,
                &bg_rr,
            );
            bar_scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                vello::kurbo::Affine::IDENTITY,
                vello::peniko::Brush::Solid(Color::from_rgba8(51, 65, 85, 255)),
                None,
                &bg_rr,
            );

            let btn_w = 22.0;
            let gap = 4.0;
            let close_x0 = bar.x1 - 6.0 - btn_w;
            let next_x0 = close_x0 - gap - btn_w;
            let prev_x0 = next_x0 - gap - btn_w;
            let case_x0 = prev_x0 - gap - btn_w;
            let count_w = 42.0;
            let input_rect = vello::kurbo::Rect::new(
                bar.x0 + 7.0,
                bar.y0 + 5.0,
                (case_x0 - count_w - 6.0).max(bar.x0 + 60.0),
                bar.y1 - 5.0,
            );
            let input_rr = vello::kurbo::RoundedRect::from_rect(input_rect, 5.0);
            bar_scene.fill(
                vello::peniko::Fill::NonZero,
                vello::kurbo::Affine::IDENTITY,
                vello::peniko::Brush::Solid(Color::from_rgba8(15, 23, 42, 255)),
                None,
                &input_rr,
            );
            let no_matches = !self.find_query.is_empty() && self.find_matches.is_empty();
            let input_border = if no_matches {
                Color::from_rgba8(239, 68, 68, 200)
            } else {
                Color::from_rgba8(56, 189, 248, 200)
            };
            bar_scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                vello::kurbo::Affine::IDENTITY,
                vello::peniko::Brush::Solid(input_border),
                None,
                &input_rr,
            );

            let baseline_y = bar.y0 + 21.5;
            if self.find_query.is_empty() {
                draw_find_bar_text(
                    &mut bar_scene,
                    &mut self.font_cx,
                    &mut self.layout_cx,
                    "Find...",
                    12.0,
                    Color::from_rgba8(148, 163, 184, 180),
                    input_rect.x0 + 6.0,
                    baseline_y,
                );
            } else {
                let text_w = draw_find_bar_text(
                    &mut bar_scene,
                    &mut self.font_cx,
                    &mut self.layout_cx,
                    &self.find_query,
                    12.0,
                    Color::from_rgba8(226, 232, 240, 255),
                    input_rect.x0 + 6.0,
                    baseline_y,
                );
                let caret_x = (input_rect.x0 + 6.0 + text_w + 1.0).min(input_rect.x1 - 4.0);
                let caret = vello::kurbo::Rect::new(
                    caret_x,
                    input_rect.y0 + 4.0,
                    caret_x + 1.2,
                    input_rect.y1 - 4.0,
                );
                bar_scene.fill(
                    vello::peniko::Fill::NonZero,
                    vello::kurbo::Affine::IDENTITY,
                    vello::peniko::Brush::Solid(Color::from_rgba8(56, 189, 248, 255)),
                    None,
                    &caret,
                );
            }

            if !self.find_query.is_empty() {
                let count_label = if self.find_matches.is_empty() {
                    "0/0".to_string()
                } else {
                    format!(
                        "{}/{}",
                        self.find_active_index.unwrap_or(0) + 1,
                        self.find_matches.len()
                    )
                };
                let count_color = if no_matches {
                    Color::from_rgba8(252, 165, 165, 255)
                } else {
                    Color::from_rgba8(148, 163, 184, 255)
                };
                draw_find_bar_text(
                    &mut bar_scene,
                    &mut self.font_cx,
                    &mut self.layout_cx,
                    &count_label,
                    11.0,
                    count_color,
                    input_rect.x1 + 6.0,
                    baseline_y,
                );
            }

            if self.find_case_sensitive {
                let case_rr = vello::kurbo::RoundedRect::new(
                    case_x0,
                    bar.y0 + 6.0,
                    case_x0 + btn_w,
                    bar.y1 - 6.0,
                    4.0,
                );
                bar_scene.fill(
                    vello::peniko::Fill::NonZero,
                    vello::kurbo::Affine::IDENTITY,
                    vello::peniko::Brush::Solid(Color::from_rgba8(56, 189, 248, 55)),
                    None,
                    &case_rr,
                );
            }
            let muted = Color::from_rgba8(148, 163, 184, 255);
            let active_c = Color::from_rgba8(224, 242, 254, 255);
            draw_find_bar_text(
                &mut bar_scene,
                &mut self.font_cx,
                &mut self.layout_cx,
                "Aa",
                11.0,
                if self.find_case_sensitive { active_c } else { muted },
                case_x0 + 4.0,
                baseline_y,
            );
            draw_find_bar_text(
                &mut bar_scene,
                &mut self.font_cx,
                &mut self.layout_cx,
                "↑",
                12.0,
                muted,
                prev_x0 + 7.0,
                baseline_y,
            );
            draw_find_bar_text(
                &mut bar_scene,
                &mut self.font_cx,
                &mut self.layout_cx,
                "↓",
                12.0,
                muted,
                next_x0 + 7.0,
                baseline_y,
            );
            draw_find_bar_text(
                &mut bar_scene,
                &mut self.font_cx,
                &mut self.layout_cx,
                "×",
                13.0,
                muted,
                close_x0 + 6.5,
                baseline_y,
            );

            let bar_affine = if (scale - 1.0).abs() > 0.001 {
                Some(vello::kurbo::Affine::scale(scale))
            } else {
                None
            };
            scene.append(&bar_scene, bar_affine);
        }

        if self.inspect_mode {
            let overlay = crate::inspector::InspectOverlayComponent::default();
            let overlay_transform = vello::kurbo::Affine::translate((0.0, nav_bar_h))
                * vello::kurbo::Affine::scale(self.zoom)
                * vello::kurbo::Affine::translate((-self.scroll_x, -self.scroll_y));
            let panel_w = self.panel_component.width;
            let panel_x = win_w - panel_w;

            let mut overlay_scene = Scene::new();

            // Render selected node (if distinct from hovered)
            if let Some(selected_id) = self.selected_node {
                if self.inspector_state.hovered_id != Some(selected_id) {
                    if let Some(info) = crate::inspector::InspectTargetInfo::from_layout(layout, selected_id) {
                        overlay.render_to_scene(
                            &mut overlay_scene,
                            overlay_transform,
                            &info,
                            true,
                            &mut self.font_cx,
                            &mut self.layout_cx,
                            canvas_w,
                            canvas_h,
                        );
                    }
                }
            }

            // Render hovered node
            if let Some(hovered_id) = self.inspector_state.hovered_id {
                if let Some(info) = crate::inspector::InspectTargetInfo::from_layout(layout, hovered_id) {
                    let is_selected = self.selected_node == Some(hovered_id);
                    overlay.render_to_scene(
                        &mut overlay_scene,
                        overlay_transform,
                        &info,
                        is_selected,
                        &mut self.font_cx,
                        &mut self.layout_cx,
                        canvas_w,
                        canvas_h,
                    );
                }
            }

            // Build and render docked DOM inspector side panel
            let tree_items = crate::inspector::build_tree_items_from_layout(
                layout,
                &self.inspector_state,
            );
            let mut panel_scene = Scene::new();
            self.panel_component.render_to_scene(
                &mut panel_scene,
                panel_x,
                canvas_h,
                &tree_items,
                &self.inspector_state,
                layout,
                &mut self.font_cx,
                &mut self.layout_cx,
            );

            let panel_affine = if (scale - 1.0).abs() > 0.001 {
                Some(
                    vello::kurbo::Affine::scale(scale)
                        * vello::kurbo::Affine::translate((0.0, nav_bar_h)),
                )
            } else {
                Some(vello::kurbo::Affine::translate((0.0, nav_bar_h)))
            };

            if (scale - 1.0).abs() > 0.001 {
                scene.append(&overlay_scene, Some(vello::kurbo::Affine::scale(scale)));
            } else {
                scene.append(&overlay_scene, None);
            }
            scene.append(&panel_scene, panel_affine);
        }

        // Render subtle scrollbar thumbs if document content exceeds viewport
        let raw_content_h = layout
            .nodes
            .iter()
            .filter(|n| n.active && n.clip.is_none() && !n.scroll_y_dependent)
            .fold(0.0f64, |acc, n| acc.max(n.rect.y + n.rect.height));
        let vscroll_enabled = layout
            .values
            .get(&VarId::new(NodeId::WINDOW, "vscroll"))
            .and_then(|v| v.as_bool())
            .unwrap_or(crate::compiler::expand::builtins::DEFAULT_WINDOW_VSCROLL);

        let raw_content_w = layout
            .nodes
            .iter()
            .filter(|n| n.active && n.clip.is_none() && !n.scroll_x_dependent)
            .fold(0.0f64, |acc, n| acc.max(n.rect.x + n.rect.width));
        let hscroll_enabled = layout
            .values
            .get(&VarId::new(NodeId::WINDOW, "hscroll"))
            .and_then(|v| v.as_bool())
            .unwrap_or(crate::compiler::expand::builtins::DEFAULT_WINDOW_HSCROLL);

        let min_h = layout
            .values
            .get(&VarId::new(NodeId::WINDOW, "min_height"))
            .and_then(|v| v.as_f64())
            .unwrap_or(crate::compiler::expand::builtins::DEFAULT_WINDOW_MIN_HEIGHT)
            .max(0.0);
        let min_w = layout
            .values
            .get(&VarId::new(NodeId::WINDOW, "min_width"))
            .and_then(|v| v.as_f64())
            .unwrap_or(crate::compiler::expand::builtins::DEFAULT_WINDOW_MIN_WIDTH)
            .max(0.0);

        let z = self.zoom.max(0.01);
        let eff_canvas_h = canvas_h / z;
        let eff_canvas_w = canvas_w / z;
        let base_h = raw_content_h.max(min_h);
        let base_w = raw_content_w.max(min_w);
        let content_h = if z > 1.001 { base_h.max(canvas_h) } else { base_h };
        let content_w = if z > 1.001 { base_w.max(canvas_w) } else { base_w };

        let show_v_scrollbar =
            (vscroll_enabled || z > 1.001 || canvas_h + 0.5 < min_h) && content_h > eff_canvas_h + 0.5;
        let show_h_scrollbar =
            (hscroll_enabled || z > 1.001 || canvas_w + 0.5 < min_w) && content_w > eff_canvas_w + 0.5;

        if show_v_scrollbar {
            let max_scroll = (content_h - eff_canvas_h).max(1.0);
            let track_h = if show_h_scrollbar {
                (canvas_h - 14.0).max(24.0)
            } else {
                canvas_h
            };
            let thumb_h = ((eff_canvas_h / content_h) * track_h).max(24.0).min(track_h);
            let scroll_ratio = (self.scroll_y / max_scroll).clamp(0.0, 1.0);
            let thumb_y = nav_bar_h + scroll_ratio * (track_h - thumb_h);
            let thumb_w = 6.0;
            let thumb_x = canvas_w - thumb_w - 3.0;

            let mut scrollbar_scene = Scene::new();
            let thumb_rrect = vello::kurbo::RoundedRect::new(
                thumb_x,
                thumb_y,
                thumb_x + thumb_w,
                thumb_y + thumb_h,
                3.0,
            );
            let thumb_color = Color::from_rgba8(120, 120, 128, 140);
            scrollbar_scene.fill(
                vello::peniko::Fill::NonZero,
                vello::kurbo::Affine::IDENTITY,
                vello::peniko::Brush::Solid(thumb_color),
                None,
                &thumb_rrect,
            );

            if (scale - 1.0).abs() > 0.001 {
                scene.append(&scrollbar_scene, Some(vello::kurbo::Affine::scale(scale)));
            } else {
                scene.append(&scrollbar_scene, None);
            }
        }

        if show_h_scrollbar {
            let max_scroll = (content_w - eff_canvas_w).max(1.0);
            let track_w = if show_v_scrollbar {
                (canvas_w - 14.0).max(24.0)
            } else {
                canvas_w
            };
            let thumb_w = ((eff_canvas_w / content_w) * track_w).max(24.0).min(track_w);
            let scroll_ratio = (self.scroll_x / max_scroll).clamp(0.0, 1.0);
            let thumb_x = scroll_ratio * (track_w - thumb_w);
            let thumb_h = 6.0;
            let thumb_y = nav_bar_h + canvas_h - thumb_h - 3.0;

            let mut scrollbar_scene = Scene::new();
            let thumb_rrect = vello::kurbo::RoundedRect::new(
                thumb_x,
                thumb_y,
                thumb_x + thumb_w,
                thumb_y + thumb_h,
                3.0,
            );
            let thumb_color = Color::from_rgba8(120, 120, 128, 140);
            scrollbar_scene.fill(
                vello::peniko::Fill::NonZero,
                vello::kurbo::Affine::IDENTITY,
                vello::peniko::Brush::Solid(thumb_color),
                None,
                &thumb_rrect,
            );

            if (scale - 1.0).abs() > 0.001 {
                scene.append(&scrollbar_scene, Some(vello::kurbo::Affine::scale(scale)));
            } else {
                scene.append(&scrollbar_scene, None);
            }
        }

        // Render browser navigation bar (URL bar, Back/Forward buttons, Reload, Inspect) on top
        if let Some(browser_bar) = &self.browser_bar {
            let mut bar_scene = Scene::new();
            browser_bar.render_to_scene(
                &mut bar_scene,
                win_w,
                self.inspect_mode,
                &mut self.font_cx,
                &mut self.layout_cx,
            );
            if (scale - 1.0).abs() > 0.001 {
                scene.append(&bar_scene, Some(vello::kurbo::Affine::scale(scale)));
            } else {
                scene.append(&bar_scene, None);
            }
        }

        let base_color = self
            .config
            .scene_options
            .background
            .unwrap_or(Color::WHITE);

        let render_result = renderer.render_to_texture(
            &device_handle.device,
            &device_handle.queue,
            &scene,
            &surface.target_view,
            &RenderParams {
                base_color,
                width,
                height,
                antialiasing_method: AaConfig::Area,
            },
        );

        if let Err(e) = render_result {
            eprintln!("Render error: {e}");
            return;
        }

        let surface_view = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = device_handle
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("DirectedType Blitter Encoder"),
            });

        surface.blitter.copy(
            &device_handle.device,
            &mut encoder,
            &surface.target_view,
            &surface_view,
        );

        device_handle.queue.submit(Some(encoder.finish()));
        surface_texture.present();
        flush_metal_transaction();
        self.frame_count += 1;

        if self
            .compiled
            .as_ref()
            .is_some_and(|c| c.has_active_timers())
        {
            let now = std::time::Instant::now();
            let dt = self
                .last_frame_instant
                .map(|prev| now.saturating_duration_since(prev))
                .unwrap_or_default();
            self.last_frame_instant = Some(now);
            let dt_us = dt.as_micros() as i64;
            if dt_us > 0 {
                if let Some(compiled) = &mut self.compiled {
                    let _ = compiled.advance_timers(dt_us);
                }
                self.clamp_scroll();
            }
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        } else {
            self.last_frame_instant = None;
        }
    }
}

impl ApplicationHandler<ViewerUserEvent> for ViewerApp {
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: ViewerUserEvent) {
        match event {
            ViewerUserEvent::FileModified => {
                self.reload_document();
            }
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let initial_title = if let Some(title_val) = self.layout().values.get(&VarId::new(NodeId::WINDOW, "title")) {
            title_val.as_str().map(|s| s.to_string()).unwrap_or_else(|| self.config.title.clone())
        } else {
            self.config.title.clone()
        };

        let os_min = self.os_min_inner_size();
        let init_w = match os_min {
            Some((min_w, _)) => (self.config.width as f64).max(min_w),
            None => self.config.width as f64,
        };
        let init_h = match os_min {
            Some((_, min_h)) => (self.config.height as f64).max(min_h),
            None => self.config.height as f64,
        };
        let mut window_attrs = Window::default_attributes()
            .with_title(&initial_title)
            .with_inner_size(LogicalSize::new(init_w, init_h));
        if let Some((min_w, min_h)) = os_min {
            window_attrs = window_attrs.with_min_inner_size(LogicalSize::new(min_w, min_h));
        }

        let window = match event_loop.create_window(window_attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("Failed to create window: {e}");
                event_loop.exit();
                return;
            }
        };

        // On macOS, inner_size() right after creation can return 0 before the window is mapped.
        // Fall back to config dimensions scaled by scale_factor so surface is never 1x1.
        let scale_factor = window.scale_factor();
        let inner_size = window.inner_size();
        let width = if inner_size.width > 0 {
            inner_size.width
        } else {
            (self.config.width as f64 * scale_factor).round() as u32
        }.max(1);
        let height = if inner_size.height > 0 {
            inner_size.height
        } else {
            (self.config.height as f64 * scale_factor).round() as u32
        }.max(1);

        let surface = match pollster::block_on(self.render_cx.create_surface(
            window.clone(),
            width,
            height,
            wgpu::PresentMode::AutoNoVsync,
        )) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Failed to create render surface: {e}");
                event_loop.exit();
                return;
            }
        };

        let device_handle = &self.render_cx.devices[surface.dev_id];
        let renderer = match Renderer::new(
            &device_handle.device,
            RendererOptions {
                use_cpu: false,
                antialiasing_support: AaSupport::all(),
                num_init_threads: NonZeroUsize::new(1),
                pipeline_cache: None,
            },
        ) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("Failed to initialize Vello renderer: {e}");
                event_loop.exit();
                return;
            }
        };

        // Configure CAMetalLayer: presentsWithTransaction = true, contentsGravity = topLeft, contentsScale
        configure_metal_layer(&window);

        let logical_w = width as f64 / scale_factor;
        let logical_h = height as f64 / scale_factor;
        self.update_layout_for_size(logical_w, logical_h);

        self.renderer = Some(renderer);
        self.surface = Some(surface);
        self.window = Some(window);

        // Attempt initial frame
        self.render_frame();
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        self.flush_pending_scroll();

        // Keep requesting redraw on startup until window un-occludes and renders initial frame
        if self.frame_count == 0 {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::Occluded(is_occluded) => {
                if !is_occluded {
                    self.render_frame();
                }
            }
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    self.flush_pending_scroll();
                    if let Some(surface) = &mut self.surface {
                        self.render_cx
                            .resize_surface(surface, size.width, size.height);
                    }
                    if let Some(window) = &self.window {
                        let scale = window.scale_factor();
                        let logical_w = size.width as f64 / scale;
                        let logical_h = size.height as f64 / scale;
                        self.update_layout_for_size(logical_w, logical_h);
                        self.clamp_scroll();
                    }
                    // Immediately render frame synchronously on resize!
                    // This prevents macOS CAMetalLayer from stretching the previous frame's texture.
                    self.render_frame();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.flush_pending_scroll();
                if let Some(window) = &self.window {
                    configure_metal_layer(window);
                    let size = window.inner_size();
                    if size.width > 0 && size.height > 0 {
                        if let Some(surface) = &mut self.surface {
                            self.render_cx
                                .resize_surface(surface, size.width, size.height);
                        }
                        let scale = window.scale_factor();
                        let logical_w = size.width as f64 / scale;
                        let logical_h = size.height as f64 / scale;
                        self.update_layout_for_size(logical_w, logical_h);
                        self.clamp_scroll();
                        self.render_frame();
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.flush_pending_scroll();
                let scale = self.window.as_ref().map(|w| w.scale_factor()).unwrap_or(1.0);
                let point = Point::new(position.x / scale, position.y / scale);
                self.cursor_pos = Some(point);

                let nav_bar_h = self.nav_bar_height();

                // Active text drag selection: extend smoothly without firing element hover events
                if self.is_selecting_text {
                    let doc_point = self.window_to_doc_point(point);
                    if let Some(sel) = self.active_text_selection {
                        let layout = current_layout(&self.compiled, &self.static_layout);
                        let next_sel = self
                            .text_cache
                            .shaped_texts()
                            .extend_document_selection(sel, doc_point, layout);
                        if next_sel != sel {
                            self.active_text_selection = Some(next_sel);
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }
                    }
                    if let Some(w) = &self.window {
                        w.set_cursor(winit::window::CursorIcon::Text);
                    }
                    return;
                }

                // If pointer is captured by a node, route all movements directly to that node
                if let Some(target_id) = self.captured_node {
                    let doc_point = self.window_to_doc_point(point);
                    if let Some(target_node) = self.layout().get_node(target_id) {
                        let (sx, sy) = self.layout().clip_scroll_offset(target_node.clip);
                        let local_point = Point::new(
                            doc_point.x + sx - target_node.rect.x,
                            doc_point.y + sy - target_node.rect.y,
                        );
                        let bubble = self.layout().bubble_path_for_node(target_id);
                        let move_event = Event::new(
                            EventKind::PointerMove,
                            doc_point,
                            local_point,
                            self.modifiers,
                            target_id,
                        );
                        self.dispatch_event_with_bubble(move_event, &bubble);
                        return;
                    } else {
                        self.captured_node = None;
                    }
                }
                let (win_w, win_h) = if let Some(w) = &self.window {
                    let size = w.inner_size();
                    (size.width as f64 / scale, size.height as f64 / scale)
                } else {
                    (self.config.width as f64, self.config.height as f64)
                };

                if self.inspect_mode && self.inspector_state.is_resizing_panel {
                    let target_width = win_w - point.x;
                    self.set_inspector_panel_width(target_width);
                    if let Some(w) = &self.window {
                        w.set_cursor(winit::window::CursorIcon::EwResize);
                        w.request_redraw();
                    }
                    return;
                }

                if point.y < nav_bar_h {
                    if self.inspector_state.resize_border_hovered {
                        self.inspector_state.resize_border_hovered = false;
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                    if let Some(bar) = &mut self.browser_bar {
                        if bar.handle_mouse_move(point.x, point.y, win_w) {
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }
                        if let Some(w) = &self.window {
                            if bar.url_bar_hovered {
                                w.set_cursor(winit::window::CursorIcon::Text);
                            } else if bar.back_hovered || bar.forward_hovered || bar.reload_hovered || bar.inspect_hovered {
                                w.set_cursor(winit::window::CursorIcon::Pointer);
                            } else {
                                w.set_cursor(winit::window::CursorIcon::Default);
                            }
                        }
                    }
                    if let Some(old_id) = self.hovered_node.take() {
                        let doc_point = self.window_to_doc_point(point);
                        let leave_event = Event::new(
                            EventKind::PointerLeave,
                            doc_point,
                            Point::new(0.0, 0.0),
                            self.modifiers,
                            old_id,
                        );
                        let bubble = self.layout().bubble_path_for_node(old_id);
                        self.dispatch_event_with_bubble(leave_event, &bubble);
                    }
                    return;
                } else if let Some(bar) = &mut self.browser_bar {
                    if bar.handle_mouse_move(-1.0, -1.0, win_w) {
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                }

                let canvas_h = (win_h - nav_bar_h).max(1.0);
                let canvas_w = if self.inspect_mode {
                    (win_w - self.panel_component.width).max(100.0)
                } else {
                    win_w
                };
                let z = self.zoom.max(0.1);
                let eff_canvas_h = canvas_h / z;
                let eff_canvas_w = canvas_w / z;
                let base_h = self.content_height().max(self.window_min_height());
                let base_w = self.content_width().max(self.window_min_width());
                let content_h = if z > 1.001 {
                    base_h.max(canvas_h)
                } else {
                    base_h
                };
                let content_w = if z > 1.001 {
                    base_w.max(canvas_w)
                } else {
                    base_w
                };
                let show_v = self.is_vscroll_active() && content_h > eff_canvas_h + 0.5;
                let show_h = self.is_hscroll_active() && content_w > eff_canvas_w + 0.5;

                if self.is_vscroll_active() && self.is_dragging_scrollbar {
                    if content_h > eff_canvas_h {
                        let track_h = if show_h {
                            (canvas_h - 14.0).max(24.0)
                        } else {
                            canvas_h
                        };
                        let thumb_h = ((eff_canvas_h / content_h) * track_h).max(24.0).min(track_h);
                        let available_track = (track_h - thumb_h).max(1.0);
                        let max_scroll = (content_h - eff_canvas_h).max(0.0);
                        let dy = (point.y - nav_bar_h) - self.scrollbar_drag_start_y;
                        let scroll_delta = (dy / available_track) * max_scroll;
                        self.scroll_y = (self.scrollbar_start_scroll_y + scroll_delta).clamp(0.0, max_scroll);
                        self.sync_window_scroll();
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                    return;
                }

                if self.is_hscroll_active() && self.is_dragging_h_scrollbar {
                    if content_w > eff_canvas_w {
                        let track_w = if show_v {
                            (canvas_w - 14.0).max(24.0)
                        } else {
                            canvas_w
                        };
                        let thumb_w = ((eff_canvas_w / content_w) * track_w).max(24.0).min(track_w);
                        let available_track = (track_w - thumb_w).max(1.0);
                        let max_scroll = (content_w - eff_canvas_w).max(0.0);
                        let dx = point.x - self.scrollbar_drag_start_x;
                        let scroll_delta = (dx / available_track) * max_scroll;
                        self.scroll_x = (self.scrollbar_start_scroll_x + scroll_delta).clamp(0.0, max_scroll);
                        self.sync_window_scroll();
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                    return;
                }

                if self.inspect_mode {
                    if let Some((kind, start_pos, start_offset)) = self.inspector_scrollbar_drag {
                        let canvas_h = (win_h - nav_bar_h).max(1.0);
                        let layout = current_layout(&self.compiled, &self.static_layout);
                        match kind {
                            crate::inspector::InspectorScrollbarKind::TreeVertical => {
                                let divider_y = self.panel_component.divider_y(canvas_h);
                                let visible_h = divider_y - self.panel_component.header_height;
                                let tree_items = crate::inspector::build_tree_items_from_layout(layout, &self.inspector_state);
                                let total_h = tree_items.len() as f64 * self.panel_component.row_height;
                                if total_h > visible_h {
                                    let total_w = self.panel_component.total_tree_width(&tree_items);
                                    let has_h_bar = total_w > self.panel_component.width && visible_h > 30.0;
                                    let v_track_h = if has_h_bar { (visible_h - 8.0).max(18.0) } else { visible_h };
                                    let thumb_h = ((visible_h / total_h) * v_track_h).max(18.0).min(v_track_h);
                                    let available_track = (v_track_h - thumb_h).max(1.0);
                                    let max_scroll = (total_h - visible_h).max(0.0);
                                    let dy = (point.y - nav_bar_h) - start_pos;
                                    let scroll_delta = (dy / available_track) * max_scroll;
                                    self.inspector_state.scroll_offset = (start_offset + scroll_delta).clamp(0.0, max_scroll);
                                    if let Some(w) = &self.window {
                                        w.request_redraw();
                                    }
                                }
                            }
                            crate::inspector::InspectorScrollbarKind::TreeHorizontal => {
                                let divider_y = self.panel_component.divider_y(canvas_h);
                                let visible_h = divider_y - self.panel_component.header_height;
                                let tree_items = crate::inspector::build_tree_items_from_layout(layout, &self.inspector_state);
                                let total_w = self.panel_component.total_tree_width(&tree_items);
                                let panel_w = self.panel_component.width;
                                if total_w > panel_w {
                                    let total_h = tree_items.len() as f64 * self.panel_component.row_height;
                                    let has_v_bar = total_h > visible_h && visible_h > 30.0;
                                    let h_track_w = if has_v_bar { (panel_w - 8.0).max(18.0) } else { panel_w - 4.0 };
                                    let thumb_w = ((panel_w / total_w) * h_track_w).max(18.0).min(h_track_w);
                                    let available_track = (h_track_w - thumb_w).max(1.0);
                                    let max_scroll = (total_w - panel_w).max(0.0);
                                    let dx = point.x - start_pos;
                                    let scroll_delta = (dx / available_track) * max_scroll;
                                    self.inspector_state.scroll_offset_x = (start_offset + scroll_delta).clamp(0.0, max_scroll);
                                    if let Some(w) = &self.window {
                                        w.request_redraw();
                                    }
                                }
                            }
                            crate::inspector::InspectorScrollbarKind::DetailVertical => {
                                let divider_y = self.panel_component.divider_y(canvas_h);
                                let detail_y = divider_y + self.panel_component.divider_height;
                                let detail_h = (canvas_h - detail_y).max(0.0);
                                let total_h = self.panel_component.total_detail_content_height(self.selected_node, layout, Some(&self.inspector_state));
                                if total_h > detail_h {
                                    let total_w = self.panel_component.total_detail_content_width(self.selected_node, layout, Some(&self.inspector_state));
                                    let panel_w = self.panel_component.width;
                                    let has_h_bar = total_w > panel_w && detail_h > 30.0;
                                    let v_track_h = if has_h_bar { (detail_h - 8.0).max(18.0) } else { detail_h };
                                    let thumb_h = ((detail_h / total_h) * v_track_h).max(18.0).min(v_track_h);
                                    let available_track = (v_track_h - thumb_h).max(1.0);
                                    let max_scroll = (total_h - detail_h).max(0.0);
                                    let dy = (point.y - nav_bar_h) - start_pos;
                                    let scroll_delta = (dy / available_track) * max_scroll;
                                    self.inspector_state.detail_scroll_offset = (start_offset + scroll_delta).clamp(0.0, max_scroll);
                                    if let Some(w) = &self.window {
                                        w.request_redraw();
                                    }
                                }
                            }
                            crate::inspector::InspectorScrollbarKind::DetailHorizontal => {
                                let divider_y = self.panel_component.divider_y(canvas_h);
                                let detail_y = divider_y + self.panel_component.divider_height;
                                let detail_h = (canvas_h - detail_y).max(0.0);
                                let total_w = self.panel_component.total_detail_content_width(self.selected_node, layout, Some(&self.inspector_state));
                                let panel_w = self.panel_component.width;
                                if total_w > panel_w {
                                    let total_h = self.panel_component.total_detail_content_height(self.selected_node, layout, Some(&self.inspector_state));
                                    let has_v_bar = total_h > detail_h && detail_h > 30.0;
                                    let h_track_w = if has_v_bar { (panel_w - 8.0).max(18.0) } else { panel_w - 4.0 };
                                    let thumb_w = ((panel_w / total_w) * h_track_w).max(18.0).min(h_track_w);
                                    let available_track = (h_track_w - thumb_w).max(1.0);
                                    let max_scroll = (total_w - panel_w).max(0.0);
                                    let dx = point.x - start_pos;
                                    let scroll_delta = (dx / available_track) * max_scroll;
                                    self.inspector_state.detail_scroll_offset_x = (start_offset + scroll_delta).clamp(0.0, max_scroll);
                                    if let Some(w) = &self.window {
                                        w.request_redraw();
                                    }
                                }
                            }
                        }
                        return;
                    }

                    let panel_x = win_w - self.panel_component.width;
                    let panel_y = point.y - nav_bar_h;
                    let canvas_h = (win_h - nav_bar_h).max(1.0);
                    let border_hovered = self
                        .panel_component
                        .is_resize_border_hovered(point.x, panel_y, panel_x, canvas_h);
                    if self.inspector_state.resize_border_hovered != border_hovered {
                        self.inspector_state.resize_border_hovered = border_hovered;
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }

                    if border_hovered {
                        let mut needs_redraw = false;
                        if self.inspector_state.inspect_cursor_hovered {
                            self.inspector_state.inspect_cursor_hovered = false;
                            needs_redraw = true;
                        }
                        if self.inspector_state.set_hovered_id(None) {
                            needs_redraw = true;
                        }
                        if let Some(w) = &self.window {
                            w.set_cursor(winit::window::CursorIcon::EwResize);
                            if needs_redraw {
                                w.request_redraw();
                            }
                        }
                        if let Some(old_id) = self.hovered_node.take() {
                            let doc_point = self.window_to_doc_point(point);
                            let leave_event = Event::new(
                                EventKind::PointerLeave,
                                doc_point,
                                Point::new(0.0, 0.0),
                                self.modifiers,
                                old_id,
                            );
                            let bubble = self.layout().bubble_path_for_node(old_id);
                            self.dispatch_event_with_bubble(leave_event, &bubble);
                        }
                        return;
                    }

                    if point.x >= panel_x {
                        let btn_hovered = self.panel_component.is_cursor_btn_hovered(point.x, panel_y, panel_x);
                        let mut needs_redraw = false;

                        if self.inspector_state.inspect_cursor_hovered != btn_hovered {
                            self.inspector_state.inspect_cursor_hovered = btn_hovered;
                            needs_redraw = true;
                        }

                        if let Some(w) = &self.window {
                            if btn_hovered {
                                w.set_cursor(winit::window::CursorIcon::Pointer);
                            } else {
                                w.set_cursor(winit::window::CursorIcon::Default);
                            }
                        }

                        let tree_items = crate::inspector::build_tree_items_from_layout(
                            self.layout(),
                            &self.inspector_state,
                        );
                        let panel_hovered = self.panel_component.handle_mouse_move(
                            point.x,
                            panel_y,
                            panel_x,
                            canvas_h,
                            &tree_items,
                            &self.inspector_state,
                        );
                        if self.inspector_state.hovered_id != panel_hovered {
                            self.inspector_state.set_hovered_id(panel_hovered);
                            needs_redraw = true;
                        }

                        if needs_redraw {
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }

                        // Clear canvas hover state when moving into panel
                        if let Some(old_id) = self.hovered_node.take() {
                            let doc_point = self.window_to_doc_point(point);
                            let leave_event = Event::new(
                                EventKind::PointerLeave,
                                doc_point,
                                Point::new(0.0, 0.0),
                                self.modifiers,
                                old_id,
                            );
                            let bubble = self.layout().bubble_path_for_node(old_id);
                            self.dispatch_event_with_bubble(leave_event, &bubble);
                        }
                        return;
                    } else if self.inspector_state.inspect_cursor_hovered {
                        self.inspector_state.inspect_cursor_hovered = false;
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                }

                // Cursor is over the canvas
                let doc_point = self.window_to_doc_point(point);
                let hit = self.layout().hit_test(doc_point);
                let new_hovered = hit.as_ref().map(|h| h.target);

                if new_hovered != self.hovered_node {
                    let old_bubble = self
                        .hovered_node
                        .map(|old_id| self.layout().bubble_path_for_node(old_id))
                        .unwrap_or_default();
                    let new_bubble = hit
                        .as_ref()
                        .map(|h| h.bubble_path.as_slice())
                        .unwrap_or(&[]);

                    if let Some(old_id) = self.hovered_node {
                        let leave_path: Vec<NodeId> = old_bubble
                            .iter()
                            .copied()
                            .filter(|id| !new_bubble.contains(id))
                            .collect();
                        if !leave_path.is_empty() {
                            let leave_event = Event::new(
                                EventKind::PointerLeave,
                                doc_point,
                                Point::new(0.0, 0.0),
                                self.modifiers,
                                old_id,
                            );
                            self.dispatch_event_with_bubble(leave_event, &leave_path);
                        }
                    }

                    if let Some(ref hit_res) = hit {
                        let enter_path: Vec<NodeId> = hit_res
                            .bubble_path
                            .iter()
                            .copied()
                            .filter(|id| !old_bubble.contains(id))
                            .collect();
                        if !enter_path.is_empty() {
                            let enter_event = Event::new(
                                EventKind::PointerEnter,
                                doc_point,
                                hit_res.local_point,
                                self.modifiers,
                                hit_res.target,
                            );
                            self.dispatch_event_with_bubble(enter_event, &enter_path);
                        }
                    }

                    self.hovered_node = new_hovered;
                }

                if let Some(ref hit_res) = hit {
                    let move_event = Event::new(
                        EventKind::PointerMove,
                        doc_point,
                        hit_res.local_point,
                        self.modifiers,
                        hit_res.target,
                    );
                    self.dispatch_event_with_bubble(move_event, &hit_res.bubble_path);
                }

                // Update cursor icon on hover (Pointer for links/controls, Text I-beam for selectable Text)
                if let Some(w) = &self.window {
                    let is_pointer = hit.as_ref().map_or(false, |h| {
                        h.bubble_path.iter().any(|&nid| {
                            self.layout().get_node(nid).map_or(false, |node| {
                                node.properties.contains_key("url")
                                    || node.properties.get("cursor").and_then(|v| v.as_str()) == Some("Pointer")
                                    || node.properties.get("cursor").and_then(|v| v.as_str()) == Some("pointer")
                            })
                        })
                    });

                    if is_pointer {
                        w.set_cursor(winit::window::CursorIcon::Pointer);
                    } else if self
                        .text_cache
                        .shaped_texts()
                        .hit_test_text(doc_point, self.layout())
                        .is_some()
                    {
                        w.set_cursor(winit::window::CursorIcon::Text);
                    } else {
                        w.set_cursor(winit::window::CursorIcon::Default);
                    }
                }

                if self.inspect_mode {
                    let target_hover = if self.inspector_state.inspect_cursor_active {
                        new_hovered
                    } else {
                        None
                    };
                    if self.inspector_state.hovered_id != target_hover {
                        self.inspector_state.set_hovered_id(target_hover);
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.flush_pending_scroll();
                let btn = match button {
                    winit::event::MouseButton::Left => MouseButton::Left,
                    winit::event::MouseButton::Right => MouseButton::Right,
                    winit::event::MouseButton::Middle => MouseButton::Middle,
                    winit::event::MouseButton::Back => MouseButton::Other(1),
                    winit::event::MouseButton::Forward => MouseButton::Other(2),
                    winit::event::MouseButton::Other(c) => MouseButton::Other(c),
                };

                // If text drag selection was active and left mouse button is released, finalize it
                if state == ElementState::Released && btn == MouseButton::Left && self.is_selecting_text {
                    self.is_selecting_text = false;
                    if let Some(sel) = self.active_text_selection {
                        self.active_text_selection = Some(sel.finish_drag_gesture());
                    }
                    if self
                        .active_text_selection
                        .is_some_and(|s| s.is_collapsed())
                        || self.selected_text().is_empty()
                    {
                        self.active_text_selection = None;
                    }
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                    return;
                }

                // If a node held pointer capture and the button is released, dispatch PointerUp directly to it
                // even if cursor_pos was cleared (e.g. cursor left the window before release).
                if state == ElementState::Released {
                    if let Some(captured_id) = self.captured_node.take() {
                        self.pressed_node = None;
                        let point = self.cursor_pos.unwrap_or_default();
                        let doc_point = self.window_to_doc_point(point);
                        let hit = self.cursor_pos.and_then(|_| self.layout().hit_test(doc_point));
                        if let Some(captured_node) = self.layout().get_node(captured_id) {
                            let (sx, sy) = self.layout().clip_scroll_offset(captured_node.clip);
                            let local_point = Point::new(
                                doc_point.x + sx - captured_node.rect.x,
                                doc_point.y + sy - captured_node.rect.y,
                            );
                            let bubble = self.layout().bubble_path_for_node(captured_id);
                            let up_event = Event::new(
                                EventKind::PointerUp { button: btn },
                                doc_point,
                                local_point,
                                self.modifiers,
                                captured_id,
                            );
                            self.dispatch_event_with_bubble(up_event, &bubble);

                            if let Some(ref hit_res) = hit {
                                if hit_res.bubble_path.contains(&captured_id) {
                                    let click_event = Event::new(
                                        EventKind::Click { button: btn },
                                        doc_point,
                                        local_point,
                                        self.modifiers,
                                        captured_id,
                                    );
                                    self.dispatch_event_with_bubble(click_event, &bubble);
                                }
                            }
                        }
                        return;
                    }
                }

                if let Some(point) = self.cursor_pos {
                    let scale = self.window.as_ref().map(|w| w.scale_factor()).unwrap_or(1.0);
                    let (win_w, win_h) = if let Some(w) = &self.window {
                        let size = w.inner_size();
                        (size.width as f64 / scale, size.height as f64 / scale)
                    } else {
                        (self.config.width as f64, self.config.height as f64)
                    };
                    let nav_bar_h = self.nav_bar_height();

                    if state == ElementState::Released && self.inspector_state.is_resizing_panel {
                        self.inspector_state.is_resizing_panel = false;
                        let panel_x = win_w - self.panel_component.width;
                        let panel_y = point.y - nav_bar_h;
                        let canvas_h = (win_h - nav_bar_h).max(1.0);
                        let hovered = self.inspect_mode
                            && self
                                .panel_component
                                .is_resize_border_hovered(point.x, panel_y, panel_x, canvas_h);
                        self.inspector_state.resize_border_hovered = hovered;
                        if let Some(w) = &self.window {
                            if !hovered {
                                w.set_cursor(winit::window::CursorIcon::Default);
                            }
                            w.request_redraw();
                        }
                        return;
                    }

                    // Check click in Navigation Bar
                    if point.y < nav_bar_h {
                        if state == ElementState::Pressed {
                            if let Some(bar) = &mut self.browser_bar {
                                match bar.hit_test(point.x, point.y, win_w) {
                                    BrowserBarHitResult::Back => {
                                        self.go_back();
                                    }
                                    BrowserBarHitResult::Forward => {
                                        self.go_forward();
                                    }
                                    BrowserBarHitResult::Reload => {
                                        self.reload_document();
                                        if let Some(w) = &self.window {
                                            w.request_redraw();
                                        }
                                    }
                                    BrowserBarHitResult::ToggleInspect => {
                                        self.set_inspect_mode(!self.inspect_mode);
                                    }
                                    BrowserBarHitResult::FocusUrlBar(_) => {
                                        bar.url_bar.focus();
                                        if let Some(w) = &self.window {
                                            w.request_redraw();
                                        }
                                    }
                                    BrowserBarHitResult::Consumed | BrowserBarHitResult::None => {}
                                }
                            }
                        }
                        return;
                    }

                    // Click outside nav bar: blur URL bar if it was focused
                    if let Some(bar) = &mut self.browser_bar {
                        if bar.url_bar.is_focused {
                            bar.url_bar.blur();
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }
                    }

                    if state == ElementState::Released && self.inspector_scrollbar_drag.is_some() {
                        self.inspector_scrollbar_drag = None;
                        return;
                    }

                    if self.inspect_mode {
                        let panel_x = win_w - self.panel_component.width;
                        let panel_y = point.y - nav_bar_h;
                        let canvas_h = (win_h - nav_bar_h).max(1.0);

                        if state == ElementState::Pressed
                            && btn == MouseButton::Left
                            && self
                                .panel_component
                                .is_resize_border_hovered(point.x, panel_y, panel_x, canvas_h)
                        {
                            self.inspector_state.is_resizing_panel = true;
                            self.inspector_state.resize_border_hovered = true;
                            if let Some(w) = &self.window {
                                w.set_cursor(winit::window::CursorIcon::EwResize);
                                w.request_redraw();
                            }
                            return;
                        }

                        if point.x >= panel_x {
                            if state == ElementState::Pressed {
                                let layout = current_layout(&self.compiled, &self.static_layout);
                                let tree_items = crate::inspector::build_tree_items_from_layout(
                                    layout,
                                    &self.inspector_state,
                                );

                                if let Some(sb_kind) = self.panel_component.hit_test_scrollbar(
                                    point.x,
                                    panel_y,
                                    panel_x,
                                    canvas_h,
                                    &tree_items,
                                    &self.inspector_state,
                                    layout,
                                ) {
                                    let (start_pos, start_offset) = match sb_kind {
                                        crate::inspector::InspectorScrollbarKind::TreeVertical => (panel_y, self.inspector_state.scroll_offset),
                                        crate::inspector::InspectorScrollbarKind::TreeHorizontal => (point.x, self.inspector_state.scroll_offset_x),
                                        crate::inspector::InspectorScrollbarKind::DetailVertical => (panel_y, self.inspector_state.detail_scroll_offset),
                                        crate::inspector::InspectorScrollbarKind::DetailHorizontal => (point.x, self.inspector_state.detail_scroll_offset_x),
                                    };
                                    self.inspector_scrollbar_drag = Some((sb_kind, start_pos, start_offset));
                                    return;
                                }

                                let action = self.panel_component.handle_click(
                                    point.x,
                                    panel_y,
                                    panel_x,
                                    canvas_h,
                                    &tree_items,
                                    &self.inspector_state,
                                    Some(layout),
                                );

                                match action {
                                    crate::inspector::PanelHitResult::ToggleExpand(node_id) => {
                                        self.inspector_state.toggle_expanded_id(node_id);
                                        if let Some(w) = &self.window {
                                            w.request_redraw();
                                        }
                                    }
                                    crate::inspector::PanelHitResult::TogglePropertyRef(node_id, prop_key) => {
                                        self.inspector_state.toggle_property_ref_expanded(node_id, &prop_key);
                                        if let Some(w) = &self.window {
                                            w.request_redraw();
                                        }
                                    }
                                    crate::inspector::PanelHitResult::SelectNode(node_id) => {
                                        self.selected_node = Some(node_id);
                                        self.inspector_state.set_selected_id(Some(node_id));
                                        self.inspector_state.expand_ancestors(node_id, layout);
                                        if let Some(w) = &self.window {
                                            w.request_redraw();
                                        }
                                    }
                                    crate::inspector::PanelHitResult::ToggleInspectCursor => {
                                        let active = self.inspector_state.toggle_inspect_cursor();
                                        if !active {
                                            self.inspector_state.set_hovered_id(None);
                                        }
                                        println!(
                                            "[Inspector] Pick cursor: {}",
                                            if active {
                                                "ACTIVE (click any component on canvas to inspect)"
                                            } else {
                                                "INACTIVE (normal page interaction)"
                                            }
                                        );
                                        if let Some(w) = &self.window {
                                            w.request_redraw();
                                        }
                                    }
                                    crate::inspector::PanelHitResult::CloseInspector => {
                                        self.set_inspect_mode(false);
                                    }
                                    crate::inspector::PanelHitResult::SelectProperty(node_id, prop_key) => {
                                        if !node_id.is_window() && self.inspector_state.selected_id != Some(node_id) {
                                            self.selected_node = Some(node_id);
                                            self.inspector_state.set_selected_id(Some(node_id));
                                            self.inspector_state.expand_ancestors(node_id, layout);
                                        }
                                        self.inspector_state.select_property(node_id, &prop_key);
                                        if let Some(w) = &self.window {
                                            w.request_redraw();
                                        }
                                    }
                                    crate::inspector::PanelHitResult::PushProperty(node_id, prop_key, direction) => {
                                        self.inspector_state.push_property(node_id, &prop_key, direction);
                                        if let Some(w) = &self.window {
                                            w.request_redraw();
                                        }
                                    }
                                    crate::inspector::PanelHitResult::BackToComponentDetails => {
                                        self.inspector_state.navigate_property_back();
                                        if let Some(w) = &self.window {
                                            w.request_redraw();
                                        }
                                    }
                                    crate::inspector::PanelHitResult::ForwardPropertyHistory => {
                                        self.inspector_state.navigate_property_forward();
                                        if let Some(w) = &self.window {
                                            w.request_redraw();
                                        }
                                    }
                                    crate::inspector::PanelHitResult::None => {}
                                }
                            }
                            // Always consume mouse events over the inspector panel
                            return;
                        }
                    }

                    let canvas_h = (win_h - nav_bar_h).max(1.0);
                    let canvas_w = if self.inspect_mode {
                        (win_w - self.panel_component.width).max(100.0)
                    } else {
                        win_w
                    };
                    let z = self.zoom.max(0.1);
                    let eff_canvas_h = canvas_h / z;
                    let eff_canvas_w = canvas_w / z;
                    let base_h = self.content_height().max(self.window_min_height());
                    let base_w = self.content_width().max(self.window_min_width());
                    let content_h = if z > 1.001 {
                        base_h.max(canvas_h)
                    } else {
                        base_h
                    };
                    let content_w = if z > 1.001 {
                        base_w.max(canvas_w)
                    } else {
                        base_w
                    };

                    let show_v = self.is_vscroll_active() && content_h > eff_canvas_h + 0.5;
                    let show_h = self.is_hscroll_active() && content_w > eff_canvas_w + 0.5;

                    if state == ElementState::Pressed {
                        if btn == MouseButton::Left
                            && self.handle_find_bar_click(point, canvas_w, nav_bar_h)
                        {
                            return;
                        }
                        let v_bottom_limit = if show_h {
                            nav_bar_h + canvas_h - 14.0
                        } else {
                            nav_bar_h + canvas_h
                        };
                        let h_right_limit = if show_v {
                            canvas_w - 14.0
                        } else {
                            canvas_w
                        };

                        // Vertical scrollbar click hit-test
                        if show_v
                            && point.y >= nav_bar_h
                            && point.y <= v_bottom_limit
                            && point.x >= canvas_w - 14.0
                            && point.x <= canvas_w
                        {
                            self.is_dragging_scrollbar = true;
                            self.scrollbar_drag_start_y = point.y - nav_bar_h;
                            self.scrollbar_start_scroll_y = self.scroll_y;
                            return;
                        }

                        // Horizontal scrollbar click hit-test
                        if show_h
                            && point.y >= nav_bar_h + canvas_h - 14.0
                            && point.y <= nav_bar_h + canvas_h
                            && point.x >= 0.0
                            && point.x <= h_right_limit
                        {
                            self.is_dragging_h_scrollbar = true;
                            self.scrollbar_drag_start_x = point.x;
                            self.scrollbar_start_scroll_x = self.scroll_x;
                            return;
                        }
                    } else {
                        let mut was_dragging = false;
                        if self.is_dragging_scrollbar {
                            self.is_dragging_scrollbar = false;
                            was_dragging = true;
                        }
                        if self.is_dragging_h_scrollbar {
                            self.is_dragging_h_scrollbar = false;
                            was_dragging = true;
                        }
                        if was_dragging {
                            return;
                        }
                    }

                    // Mouse input is over canvas area
                    let doc_point = self.window_to_doc_point(point);
                    let hit = self.layout().hit_test(doc_point);
                    match state {
                        ElementState::Pressed => {
                            if self.inspect_mode && self.inspector_state.inspect_cursor_active {
                                // Inspect picker tool is ACTIVE: intercept click to select component!
                                if let Some(ref hit_res) = hit {
                                    let layout = current_layout(&self.compiled, &self.static_layout);
                                    self.selected_node = Some(hit_res.target);
                                    self.inspector_state.set_selected_id(Some(hit_res.target));
                                    self.inspector_state.expand_ancestors(hit_res.target, layout);

                                    // Turn off inspect cursor after picking (standard DevTools behavior)
                                    self.inspector_state.inspect_cursor_active = false;
                                    self.inspector_state.set_hovered_id(None);

                                    if let Some(node) = layout.get_node(hit_res.target) {
                                        println!(
                                            "[Inspector] Selected element: {} (id: {:?}) bounds: [x: {:.1}, y: {:.1}, w: {:.1}, h: {:.1}] z: {}",
                                            node.name,
                                            node.id,
                                            node.rect.x,
                                            node.rect.y,
                                            node.rect.width,
                                            node.rect.height,
                                            node.z
                                        );
                                        if let Some(text) = &node.text_content {
                                            println!("    Text: {:?}", text.trim());
                                        } else if node.name == "Text" {
                                            println!("    Text: (empty)");
                                        }

                                        let path: Vec<String> = hit_res
                                            .bubble_path
                                            .iter()
                                            .filter_map(|id| {
                                                self.layout().get_node(*id).map(|n| format!("{} ({:?})", n.name, n.id))
                                            })
                                            .collect();
                                        println!("    Hierarchy: {}", path.join(" -> "));
                                    }
                                } else {
                                    // Clicked empty canvas in picking mode
                                    self.selected_node = None;
                                    self.inspector_state.set_selected_id(None);
                                    self.inspector_state.inspect_cursor_active = false;
                                    self.inspector_state.set_hovered_id(None);
                                }
                                if let Some(w) = &self.window {
                                    w.request_redraw();
                                }
                                return; // Intercepted: DO NOT dispatch to page elements
                            }

                            // Focus management on mouse click:
                            let focus_target = hit.as_ref().and_then(|h| {
                                h.bubble_path.iter().copied().find(|&id| {
                                    self.layout().get_node(id).is_some_and(|n| {
                                        if let Some(v) = n.properties.get("tabindex").and_then(|t| t.as_f64()) {
                                            return v >= 0.0;
                                        }
                                        n.event_handlers.contains_key("on_focus")
                                    })
                                })
                            });
                            self.set_focused_node(focus_target);

                            // Normal page interaction: inspect cursor is inactive
                            let interactive_hit = hit.as_ref().is_some_and(|h| {
                                has_interactive_pointer_handler(self.layout(), &h.bubble_path)
                            });

                            if let Some(ref hit_res) = hit {
                                self.pressed_node = Some((hit_res.target, btn));
                                let down_event = Event::new(
                                    EventKind::PointerDown { button: btn },
                                    doc_point,
                                    hit_res.local_point,
                                    self.modifiers,
                                    hit_res.target,
                                );
                                self.dispatch_event_with_bubble(down_event, &hit_res.bubble_path);
                            } else {
                                self.pressed_node = None;
                            }

                            // Document text selection on left press when no interactive control owns the hit
                            if btn == MouseButton::Left {
                                let consumed = interactive_hit || self.captured_node.is_some();
                                let mut selection_changed = false;
                                if !consumed {
                                    let now = std::time::Instant::now();
                                    let is_multi = self
                                        .last_click_instant
                                        .is_some_and(|t| now.duration_since(t).as_millis() <= 450)
                                        && self.last_click_pos.is_some_and(|p| {
                                            let dx = point.x - p.x;
                                            let dy = point.y - p.y;
                                            (dx * dx + dy * dy).sqrt() <= 6.0
                                        });
                                    self.click_count = if is_multi {
                                        (self.click_count % 3) + 1
                                    } else {
                                        1
                                    };
                                    self.last_click_instant = Some(now);
                                    self.last_click_pos = Some(point);

                                    let layout = current_layout(&self.compiled, &self.static_layout);
                                    let cache = self.text_cache.shaped_texts();
                                    let granularity = match self.click_count {
                                        1 => ClickGranularity::Character,
                                        2 => ClickGranularity::Word,
                                        _ => ClickGranularity::Paragraph,
                                    };

                                    if self.click_count == 1
                                        && self.modifiers.shift
                                        && self.active_text_selection.is_some()
                                    {
                                        if let Some(existing) = self.active_text_selection {
                                            let extended = cache.extend_document_selection(
                                                existing, doc_point, layout,
                                            );
                                            self.active_text_selection = Some(extended);
                                            self.is_selecting_text = true;
                                            self.pressed_node = None;
                                            selection_changed = true;
                                        }
                                    } else if granularity != ClickGranularity::Character {
                                        if let Some(sel) =
                                            cache.selection_from_click(doc_point, granularity, layout)
                                        {
                                            self.active_text_selection = Some(sel);
                                            self.is_selecting_text = true;
                                            self.pressed_node = None;
                                            selection_changed = true;
                                        } else {
                                            selection_changed = self.clear_text_selection();
                                        }
                                    } else {
                                        let text_hit = if let Some(direct) =
                                            cache.hit_test_text(doc_point, layout)
                                        {
                                            Some(direct)
                                        } else if !cache.hits_non_selectable_text(doc_point, layout)
                                        {
                                            cache.hit_test_for_drag(doc_point, layout)
                                        } else {
                                            None
                                        };
                                        if let Some(th) = text_hit {
                                            let had_prev = self.active_text_selection.is_some();
                                            self.active_text_selection =
                                                Some(DocumentSelection::collapsed(th.into()));
                                            self.is_selecting_text = true;
                                            self.pressed_node = None;
                                            selection_changed = had_prev;
                                        } else {
                                            selection_changed = self.clear_text_selection();
                                        }
                                    }
                                } else {
                                    selection_changed = self.clear_text_selection();
                                }
                                if selection_changed {
                                    if let Some(w) = &self.window {
                                        w.request_redraw();
                                    }
                                }
                            }
                        }
                        ElementState::Released => {
                            if let Some((pressed_id, pressed_btn)) = self.pressed_node.take() {
                                if let Some(ref hit_res) = hit {
                                    let up_event = Event::new(
                                        EventKind::PointerUp { button: btn },
                                        doc_point,
                                        hit_res.local_point,
                                        self.modifiers,
                                        hit_res.target,
                                    );
                                    self.dispatch_event_with_bubble(up_event, &hit_res.bubble_path);

                                    if pressed_btn == btn {
                                        let pressed_bubble = self.layout().bubble_path_for_node(pressed_id);
                                        if let Some(common_idx) = hit_res
                                            .bubble_path
                                            .iter()
                                            .position(|id| !id.is_window() && pressed_bubble.contains(id))
                                        {
                                            let click_bubble = &hit_res.bubble_path[common_idx..];
                                            let click_event = Event::new(
                                                EventKind::Click { button: btn },
                                                doc_point,
                                                hit_res.local_point,
                                                self.modifiers,
                                                click_bubble[0],
                                            );
                                            self.dispatch_event_with_bubble(click_event, click_bubble);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            WindowEvent::PinchGesture { delta, .. } => {
                self.flush_pending_scroll();
                self.zoom_by(delta);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (delta_x, delta_y) = match delta {
                    winit::event::MouseScrollDelta::LineDelta(x, y) => (x as f64 * 20.0, y as f64 * 20.0),
                    winit::event::MouseScrollDelta::PixelDelta(pos) => (pos.x, pos.y),
                };
                self.queue_scroll(delta_x, delta_y);
            }
            WindowEvent::CursorLeft { .. } => {
                self.flush_pending_scroll();
                self.is_dragging_scrollbar = false;
                self.is_dragging_h_scrollbar = false;
                self.inspector_scrollbar_drag = None;
                if let Some(old_id) = self.hovered_node.take() {
                    let pt = self.cursor_pos.unwrap_or_default();
                    let doc_pt = self.window_to_doc_point(pt);
                    let leave_event = Event::new(
                        EventKind::PointerLeave,
                        doc_pt,
                        Point::new(0.0, 0.0),
                        self.modifiers,
                        old_id,
                    );
                    let bubble = self.layout().bubble_path_for_node(old_id);
                    self.dispatch_event_with_bubble(leave_event, &bubble);
                }
                if let Some(bar) = &mut self.browser_bar {
                    bar.handle_mouse_move(-1.0, -1.0, 1000.0);
                }
                self.inspector_state.set_hovered_id(None);
                self.inspector_state.inspect_cursor_hovered = false;
                self.inspector_state.resize_border_hovered = false;
                self.inspector_state.is_resizing_panel = false;
                if self.inspect_mode {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                self.cursor_pos = None;
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    if let Some(captured_id) = self.captured_node.take() {
                        let doc_point = self
                            .cursor_pos
                            .map(|p| self.window_to_doc_point(p))
                            .unwrap_or_default();
                        if let Some(captured_node) = self.layout().get_node(captured_id) {
                            let (sx, sy) = self.layout().clip_scroll_offset(captured_node.clip);
                            let local_point = Point::new(
                                doc_point.x + sx - captured_node.rect.x,
                                doc_point.y + sy - captured_node.rect.y,
                            );
                            let bubble = self.layout().bubble_path_for_node(captured_id);
                            let up_event = Event::new(
                                EventKind::PointerUp {
                                    button: MouseButton::Left,
                                },
                                doc_point,
                                local_point,
                                self.modifiers,
                                captured_id,
                            );
                            self.dispatch_event_with_bubble(up_event, &bubble);
                        }
                    }
                    self.pressed_node = None;
                    self.is_selecting_text = false;
                    self.is_dragging_scrollbar = false;
                    self.is_dragging_h_scrollbar = false;
                    self.inspector_scrollbar_drag = None;
                    self.inspector_state.is_resizing_panel = false;
                    self.inspector_state.resize_border_hovered = false;
                }
            }
            WindowEvent::ModifiersChanged(new_mods) => {
                self.modifiers.shift = new_mods.state().shift_key();
                self.modifiers.ctrl = new_mods.state().control_key();
                self.modifiers.alt = new_mods.state().alt_key();
                self.modifiers.meta = new_mods.state().super_key();
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key,
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                self.flush_pending_scroll();

                // 1. If URL bar is focused, dispatch all keystrokes to URL editing
                if self.browser_bar.as_ref().map_or(false, |b| b.url_bar.is_focused) {
                    match &logical_key {
                        Key::Named(NamedKey::Enter) => {
                            let text = self.browser_bar.as_ref().unwrap().url_bar.text.clone();
                            if let Err(e) = self.navigate_to(&text) {
                                eprintln!("[Viewer] Navigation error: {e}");
                                if let Some(bar) = &mut self.browser_bar {
                                    bar.url_bar.has_error = true;
                                }
                            }
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }
                        Key::Named(NamedKey::Escape) => {
                            let cur_url = self
                                .browser_bar
                                .as_ref()
                                .and_then(|b| b.history.current())
                                .unwrap_or("")
                                .to_string();
                            if let Some(bar) = &mut self.browser_bar {
                                bar.url_bar.cancel_editing(&cur_url);
                            }
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }
                        Key::Named(NamedKey::Backspace) => {
                            if let Some(bar) = &mut self.browser_bar {
                                bar.url_bar.delete_backward();
                            }
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }
                        Key::Named(NamedKey::Delete) => {
                            if let Some(bar) = &mut self.browser_bar {
                                bar.url_bar.delete_forward();
                            }
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }
                        Key::Named(NamedKey::ArrowLeft) => {
                            if let Some(bar) = &mut self.browser_bar {
                                bar.url_bar.move_cursor_left();
                            }
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }
                        Key::Named(NamedKey::ArrowRight) => {
                            if let Some(bar) = &mut self.browser_bar {
                                bar.url_bar.move_cursor_right();
                            }
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }
                        Key::Named(NamedKey::Home) => {
                            if let Some(bar) = &mut self.browser_bar {
                                bar.url_bar.move_cursor_home();
                            }
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }
                        Key::Named(NamedKey::End) => {
                            if let Some(bar) = &mut self.browser_bar {
                                bar.url_bar.move_cursor_end();
                            }
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                        }
                        Key::Character(s) => {
                            if !self.modifiers.ctrl && !self.modifiers.meta {
                                if let Some(bar) = &mut self.browser_bar {
                                    bar.url_bar.insert_str(s.as_str());
                                }
                                if let Some(w) = &self.window {
                                    w.request_redraw();
                                }
                            }
                        }
                        _ => {}
                    }
                    return;
                }

                // 2. Browser navigation and zoom shortcuts:
                if (self.modifiers.meta || self.modifiers.ctrl)
                    && logical_key == Key::Character("0".into())
                {
                    self.reset_zoom();
                    return;
                }
                if (self.modifiers.meta || self.modifiers.ctrl)
                    && (logical_key == Key::Character("=".into()) || logical_key == Key::Character("+".into()))
                {
                    self.set_zoom_at(self.zoom * 1.25, self.cursor_pos);
                    return;
                }
                if (self.modifiers.meta || self.modifiers.ctrl)
                    && (logical_key == Key::Character("-".into()) || logical_key == Key::Character("_".into()))
                {
                    self.set_zoom_at(self.zoom / 1.25, self.cursor_pos);
                    return;
                }
                if (self.modifiers.alt && logical_key == Key::Named(NamedKey::ArrowLeft))
                    || (self.modifiers.meta && logical_key == Key::Character("[".into()))
                {
                    self.go_back();
                    return;
                }
                if (self.modifiers.alt && logical_key == Key::Named(NamedKey::ArrowRight))
                    || (self.modifiers.meta && logical_key == Key::Character("]".into()))
                {
                    self.go_forward();
                    return;
                }
                if (self.modifiers.meta || self.modifiers.ctrl)
                    && (logical_key == Key::Character("l".into()) || logical_key == Key::Character("L".into()))
                {
                    if let Some(bar) = &mut self.browser_bar {
                        bar.url_bar.focus();
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                    return;
                }
                if (self.modifiers.meta || self.modifiers.ctrl)
                    && (logical_key == Key::Character("r".into()) || logical_key == Key::Character("R".into()))
                {
                    self.reload_document();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                    return;
                }

                // In-document Find shortcuts (Cmd/Ctrl+F opens Find bar, Cmd/Ctrl+G steps matches)
                if (self.modifiers.meta || self.modifiers.ctrl)
                    && (logical_key == Key::Character("f".into())
                        || logical_key == Key::Character("F".into()))
                {
                    self.open_find_bar();
                    return;
                }
                if self.find_open
                    && (self.modifiers.meta || self.modifiers.ctrl)
                    && (logical_key == Key::Character("g".into())
                        || logical_key == Key::Character("G".into()))
                {
                    self.step_find(if self.modifiers.shift { -1 } else { 1 });
                    return;
                }

                // Text selection clipboard & select-all shortcuts (Cmd/Ctrl+C, Cmd/Ctrl+A)
                if (self.modifiers.meta || self.modifiers.ctrl)
                    && (logical_key == Key::Character("c".into()) || logical_key == Key::Character("C".into()))
                {
                    let text = self.selected_text();
                    if !text.is_empty() {
                        let _ = copy_to_system_clipboard(&text);
                    }
                    return;
                }
                if (self.modifiers.meta || self.modifiers.ctrl)
                    && (logical_key == Key::Character("a".into()) || logical_key == Key::Character("A".into()))
                {
                    if let Some(all) = self.text_cache.shaped_texts().select_all_document() {
                        self.active_text_selection = Some(all);
                        self.is_selecting_text = false;
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                    return;
                }

                // When the floating Find bar is open, route typing/Enter/Escape/Backspace to it
                if self.find_open {
                    match &logical_key {
                        Key::Named(NamedKey::Escape) => {
                            self.close_find_bar();
                            return;
                        }
                        Key::Named(NamedKey::Enter) => {
                            self.step_find(if self.modifiers.shift { -1 } else { 1 });
                            return;
                        }
                        Key::Named(NamedKey::Backspace) => {
                            self.find_query.pop();
                            self.update_find(true);
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                            return;
                        }
                        Key::Named(NamedKey::Space) => {
                            self.find_query.push(' ');
                            self.update_find(true);
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                            return;
                        }
                        Key::Character(s) if !self.modifiers.ctrl && !self.modifiers.meta => {
                            self.find_query.push_str(s.as_str());
                            self.update_find(true);
                            if let Some(w) = &self.window {
                                w.request_redraw();
                            }
                            return;
                        }
                        _ => {}
                    }
                }

                // Shift+Arrow / Shift+Home / Shift+End extends active text selection
                if self.modifiers.shift && self.active_text_selection.is_some() {
                    let word_mod = self.modifiers.alt || self.modifiers.ctrl;
                    let movement = match &logical_key {
                        Key::Named(NamedKey::ArrowLeft) => Some(if self.modifiers.meta {
                            SelectionMove::LineStart
                        } else if word_mod {
                            SelectionMove::WordLeft
                        } else {
                            SelectionMove::Left
                        }),
                        Key::Named(NamedKey::ArrowRight) => Some(if self.modifiers.meta {
                            SelectionMove::LineEnd
                        } else if word_mod {
                            SelectionMove::WordRight
                        } else {
                            SelectionMove::Right
                        }),
                        Key::Named(NamedKey::ArrowUp) => Some(SelectionMove::Up),
                        Key::Named(NamedKey::ArrowDown) => Some(SelectionMove::Down),
                        Key::Named(NamedKey::Home) => Some(SelectionMove::LineStart),
                        Key::Named(NamedKey::End) => Some(SelectionMove::LineEnd),
                        _ => None,
                    };
                    if let Some(mv) = movement {
                        if let Some(sel) = self.active_text_selection {
                            let layout = current_layout(&self.compiled, &self.static_layout);
                            let next_sel = self
                                .text_cache
                                .shaped_texts()
                                .extend_selection_by_key(sel, mv, layout);
                            if next_sel != sel {
                                self.active_text_selection = Some(next_sel);
                                if let Some(w) = &self.window {
                                    w.request_redraw();
                                }
                            }
                        }
                        return;
                    }
                }

                // 3. Document interaction shortcuts:
                match logical_key {
                Key::Named(NamedKey::Tab) => {
                    if self.modifiers.shift {
                        self.focus_previous();
                    } else {
                        self.focus_next();
                    }
                }
                Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space) => {
                    if self.focused_node.is_some() {
                        self.activate_focused_node();
                    }
                }
                Key::Named(NamedKey::ArrowDown) => {
                    let (_vp_w, win_h) = self.viewport_size();
                    let max_scroll = self.max_scroll_y(win_h);
                    self.scroll_y = (self.scroll_y + 40.0).clamp(0.0, max_scroll);
                    self.sync_window_scroll();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                Key::Named(NamedKey::ArrowUp) => {
                    let (_vp_w, win_h) = self.viewport_size();
                    let max_scroll = self.max_scroll_y(win_h);
                    self.scroll_y = (self.scroll_y - 40.0).clamp(0.0, max_scroll);
                    self.sync_window_scroll();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                Key::Named(NamedKey::PageDown) => {
                    let (_vp_w, win_h) = self.viewport_size();
                    let max_scroll = self.max_scroll_y(win_h);
                    self.scroll_y = (self.scroll_y + win_h * 0.8).clamp(0.0, max_scroll);
                    self.sync_window_scroll();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                Key::Named(NamedKey::PageUp) => {
                    let (_vp_w, win_h) = self.viewport_size();
                    let max_scroll = self.max_scroll_y(win_h);
                    self.scroll_y = (self.scroll_y - win_h * 0.8).clamp(0.0, max_scroll);
                    self.sync_window_scroll();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                Key::Named(NamedKey::Home) => {
                    self.scroll_y = 0.0;
                    self.sync_window_scroll();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                Key::Named(NamedKey::End) => {
                    let (_vp_w, win_h) = self.viewport_size();
                    let max_scroll = self.max_scroll_y(win_h);
                    self.scroll_y = max_scroll;
                    self.sync_window_scroll();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                Key::Character(c) if c.eq_ignore_ascii_case("q") => {
                    event_loop.exit();
                }
                Key::Named(NamedKey::Escape) => {
                    if self.clear_text_selection() {
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    } else if self.inspect_mode && self.inspector_state.inspect_cursor_active {
                        self.inspector_state.inspect_cursor_active = false;
                        self.inspector_state.set_hovered_id(None);
                        println!("[Inspector] Pick cursor deactivated (Escape)");
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    } else {
                        event_loop.exit();
                    }
                }
                Key::Character(c) if c.eq_ignore_ascii_case("d") => {
                    self.layout().print_dom();
                }
                Key::Character(c) if c.eq_ignore_ascii_case("i") => {
                    self.set_inspect_mode(!self.inspect_mode);
                    println!(
                        "[Inspector] Mode: {}",
                        if self.inspect_mode { "ON (Docked DOM inspector active)" } else { "OFF" }
                    );
                }
                Key::Character(c) if c.eq_ignore_ascii_case("c") => {
                    if self.inspect_mode {
                        let active = self.inspector_state.toggle_inspect_cursor();
                        if !active {
                            self.inspector_state.set_hovered_id(None);
                        }
                        println!(
                            "[Inspector] Pick cursor: {}",
                            if active {
                                "ACTIVE (click any component on canvas to inspect)"
                            } else {
                                "INACTIVE (normal page interaction)"
                            }
                        );
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                }
                _ => {}
            }
            }
            _ => {}
        }
    }
}

/// Launches an interactive window viewer displaying the given `ResolvedLayout`.
pub fn run_viewer(layout: ResolvedLayout, config: ViewerConfig) -> Result<(), Box<dyn std::error::Error>> {
    let mut app = ViewerApp::new(layout, config);
    run_viewer_app(&mut app, None)
}

/// Launches an interactive window viewer displaying a live `Document`, re-evaluating the layout DAG on resize.
pub fn run_viewer_with_document(
    doc: Document,
    config: ViewerConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let initial_layout = evaluate_document_with_window(&doc, config.width as f64, config.height as f64)?;
    let mut app = ViewerApp::new(initial_layout, config).with_document(doc);
    run_viewer_app(&mut app, None)
}

/// Launches an interactive window viewer using an already-compiled `CompiledDocument`,
/// watching `file_path` on disk for live hot-reloads.
pub fn run_viewer_with_compiled_file(
    file_path: PathBuf,
    doc: Document,
    compiled: CompiledDocument,
    registry: ComponentRegistry,
    config: ViewerConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut app = ViewerApp::new_with_compiled(compiled, config)
        .with_document(doc)
        .with_watch_path(file_path.clone())
        .with_registry(registry);
    run_viewer_app(&mut app, Some(&file_path))
}

/// Launches an interactive window viewer watching a source file on disk, hot-reloading on changes,
/// and wiring a `ComponentRegistry` for companion component lifecycle and event dispatching.
pub fn run_viewer_with_file_and_registry(
    file_path: PathBuf,
    config: ViewerConfig,
    mut registry: ComponentRegistry,
) -> Result<(), Box<dyn std::error::Error>> {
    let source = std::fs::read_to_string(&file_path)
        .map_err(|e| format!("Failed to read file '{}': {e}", file_path.display()))?;
    let doc = parse_document_with_file(&source, &file_path)
        .map_err(|e| format!("Parse error in '{}': {e}", file_path.display()))?;
    let base_dir = file_path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let resolver = FsResolver;
    registry.auto_discover_wasm(&file_path, &resolver);
    registry.auto_discover_wasm_for_document(&doc, &file_path, &resolver);
    let compiled = CompiledDocument::compile_with_registry(
        &doc,
        config.width as f64,
        config.height as f64,
        base_dir,
        &resolver,
        &registry,
    )?;
    run_viewer_with_compiled_file(file_path, doc, compiled, registry, config)
}

/// Launches an interactive window viewer watching a source file on disk, hot-reloading on changes.
pub fn run_viewer_with_file(
    file_path: PathBuf,
    config: ViewerConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    run_viewer_with_file_and_registry(file_path, config, ComponentRegistry::standard())
}

fn run_viewer_app(
    app: &mut ViewerApp,
    watch_file: Option<&PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop: EventLoop<ViewerUserEvent> = EventLoop::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);

    if let Some(path) = watch_file {
        let proxy = event_loop.create_proxy();
        let target_filename = path.file_name().map(|n| n.to_os_string());
        let parent_dir = path
            .parent()
            .and_then(|p| if p.as_os_str().is_empty() { None } else { Some(p) })
            .unwrap_or_else(|| std::path::Path::new("."));

        let (tx, rx) = std::sync::mpsc::channel::<()>();

        // Debounce worker thread: coalesces rapid bursts of filesystem notifications
        // (atomic editor swapfiles, temp file renames, metadata updates) into a single reload event.
        std::thread::spawn(move || {
            while rx.recv().is_ok() {
                std::thread::sleep(std::time::Duration::from_millis(40));
                while rx.try_recv().is_ok() {}
                let _ = proxy.send_event(ViewerUserEvent::FileModified);
            }
        });

        let mut watcher = RecommendedWatcher::new(
            move |res: Result<NotifyEvent, notify::Error>| {
                if let Ok(event) = res {
                    if !event.kind.is_access() {
                        let mut is_image_change = false;
                        for p in &event.paths {
                            if p.extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|ext| {
                                    matches!(
                                        ext.to_ascii_lowercase().as_str(),
                                        "png" | "jpg" | "jpeg" | "svg"
                                    )
                                })
                            {
                                crate::compiler::image::invalidate_cached_image_path(p);
                                crate::render::image::invalidate_vello_svg_cache(p);
                                is_image_change = true;
                            }
                        }
                        let matches = is_image_change
                            || if let Some(target) = &target_filename {
                                event.paths.is_empty()
                                    || event
                                        .paths
                                        .iter()
                                        .any(|p| p.file_name() == Some(target.as_os_str()))
                            } else {
                                true
                            };
                        if matches {
                            let _ = tx.send(());
                        }
                    }
                }
            },
            notify::Config::default(),
        )?;

        watcher.watch(parent_dir, RecursiveMode::Recursive)?;
        app._watcher = Some(watcher);
        println!("[HotReload] Watching for live changes in: {}", path.display());
    }

    event_loop.run_app(app)?;
    Ok(())
}
