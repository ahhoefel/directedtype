use std::collections::{HashMap, HashSet};
use std::ops::Range;

use parley::layout::{AlignmentOptions, PositionedLayoutItem};
use parley::style::{FontFamily, FontStyle, FontWeight, StyleProperty};
use parley::{Alignment, FontContext, LayoutContext};
use vello::kurbo::{Affine, Cap, Line, Rect, RoundedRect, RoundedRectRadii, Stroke};
use vello::peniko::{BlendMode, Brush, Color, Fill};
use vello::Scene;

use crate::compiler::expanded::NodeId;
use crate::compiler::layout::{extract_corner_radii, ResolvedLayout};
use crate::compiler::value::Value;
use crate::render::color::{color_to_rgba8, parse_color};
use crate::selection::{ShapedTextCache, ShapedTextEntry};

/// Captures styling parameters for an inline rich text span to detect visual changes.
#[derive(Clone, Debug, PartialEq)]
pub struct SpanRenderKey {
    pub range: Range<usize>,
    pub color: Option<String>,
    pub underline: bool,
    pub bg_color: Option<String>,
    pub bg_outset_x: Option<u64>,
    pub bg_outset_y: Option<u64>,
    pub bg_radius: Option<u64>,
    pub font_size: Option<u64>,
    pub font_weight: Option<u64>,
    pub font_family: Option<String>,
    pub italic: bool,
    pub small_caps: Option<bool>,
    pub baseline_shift: u64,
}

/// The set of input properties that determine a text node's local glyph layout and visual presentation.
/// Crucially excludes `node.rect.x` and `node.rect.y`, allowing 100% cache hits during scrolling and translation.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRenderKey {
    pub text: String,
    pub width: f64,
    pub font_size: f32,
    pub font_weight: f32,
    pub font_family: Option<String>,
    pub font_italic: bool,
    pub font_small_caps: bool,
    pub color: [u8; 4],
    pub align: Option<String>,
    pub indent: u64,
    pub spans: Vec<SpanRenderKey>,
    pub inline_boxes: Vec<(usize, usize, u64, u64)>,
    pub start_at: Option<String>,
    pub line_height: Option<u64>,
    pub letter_spacing: u64,
    pub para_opts: crate::compiler::text::ParagraphLayoutCacheKey,
}

/// A cached local `vello::Scene` rendered at origin `(0.0, 0.0)` for a single text node.
pub struct CachedTextScene {
    pub key: TextRenderKey,
    pub scene: Scene,
    pub y_offset: f64,
}

/// 1-element cache per text node (`NodeId` -> previous call inputs and pre-recorded local `vello::Scene`).
///
/// When only `y` changes during scrolling, the cache hits, completely bypassing
/// Parley text shaping, OpenType font layout, bidi analysis, and line-breaking passes.
#[derive(Default)]
pub struct TextSceneCache {
    pub entries: HashMap<NodeId, CachedTextScene>,
    pub shaped_texts: ShapedTextCache,
}

impl TextSceneCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            shaped_texts: ShapedTextCache::new(),
        }
    }

    /// Returns the retained Parley text layouts captured for hit-testing, selection, and copy.
    pub fn shaped_texts(&self) -> &ShapedTextCache {
        &self.shaped_texts
    }

    pub fn get(&self, id: &NodeId) -> Option<&CachedTextScene> {
        self.entries.get(id)
    }

    pub fn insert(&mut self, id: NodeId, entry: CachedTextScene) {
        self.entries.insert(id, entry);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.shaped_texts.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Prunes entries for nodes that no longer exist in the active layout.
    pub fn prune(&mut self, active_nodes: &HashSet<NodeId>) {
        self.entries.retain(|id, _| active_nodes.contains(id));
        self.shaped_texts.retain(active_nodes);
    }
}

/// A cached local `vello::Scene` for a clip layer recorded at static layout coordinates.
pub struct CachedClipScene {
    pub content_hash: u64,
    pub scene: Scene,
}

/// Cache for clip sub-scenes (`NodeId` -> `CachedClipScene`).
///
/// When scrolling occurs, only `scroll_x` and `scroll_y` change. The children's static layout
/// coordinates and styles remain 100% identical. The pre-recorded clip scene is reused directly,
/// and transformed on the GPU via `Affine::translate((-scroll_x, -scroll_y))`.
#[derive(Default)]
pub struct ClipSceneCache {
    pub entries: HashMap<NodeId, CachedClipScene>,
}

impl ClipSceneCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub fn get(&self, id: &NodeId) -> Option<&CachedClipScene> {
        self.entries.get(id)
    }

    pub fn insert(&mut self, id: NodeId, entry: CachedClipScene) {
        self.entries.insert(id, entry);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Prunes entries for clip nodes that no longer exist in the active layout.
    pub fn prune(&mut self, active_nodes: &HashSet<NodeId>) {
        self.entries.retain(|id, _| active_nodes.contains(id));
    }
}

/// Computes a fast hash of all content and styling parameters for primitives within a clip container.
///
/// Crucially excludes the clip's own `scroll_x` and `scroll_y`, allowing 100% cache hits
/// during hardware layer translation.
pub fn compute_clip_content_hash(clip_id: NodeId, layout: &ResolvedLayout) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    // Include the clip's box bounds
    if let Some(box_id) = layout.get_value(clip_id, "box").and_then(|v| v.as_node()) {
        if let Some(box_node) = layout.get_node(box_id) {
            box_node.rect.x.to_bits().hash(&mut hasher);
            box_node.rect.y.to_bits().hash(&mut hasher);
            box_node.rect.width.to_bits().hash(&mut hasher);
            box_node.rect.height.to_bits().hash(&mut hasher);
        }
    }

    // Hash all primitives belonging to this clip
    for node in &layout.nodes {
        if !node.active {
            continue;
        }
        if node.clip == Some(clip_id) {
            node.id.hash(&mut hasher);
            node.rect.x.to_bits().hash(&mut hasher);
            node.rect.y.to_bits().hash(&mut hasher);
            node.rect.width.to_bits().hash(&mut hasher);
            node.rect.height.to_bits().hash(&mut hasher);
            node.z.to_bits().hash(&mut hasher);
            node.text_content.hash(&mut hasher);
            for (k, v) in &node.properties {
                k.hash(&mut hasher);
                match v {
                    Value::Integer(i) => i.hash(&mut hasher),
                    Value::Float(n) | Value::Distance(n) => n.to_bits().hash(&mut hasher),
                    Value::String(s) | Value::Path(s) => s.hash(&mut hasher),
                    Value::Bool(b) => b.hash(&mut hasher),
                    Value::Color(c) => c.hash(&mut hasher),
                    _ => {}
                }
            }
        } else if node.name == "Clip" && layout.get_value(node.id, "up").and_then(|v| v.as_node()) == Some(clip_id) {
            // Nested clip: hash its ID and its scroll state
            node.id.hash(&mut hasher);
            if let Some(sx) = layout.get_value(node.id, "scroll_x").and_then(|v| v.as_f64()) {
                sx.to_bits().hash(&mut hasher);
            }
            if let Some(sy) = layout.get_value(node.id, "scroll_y").and_then(|v| v.as_f64()) {
                sy.to_bits().hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

struct ActiveClipEntry {
    clip_id: NodeId,
    scene: Scene,
    scroll_x: f64,
    scroll_y: f64,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    radius: f64,
    is_skipped: bool,
    expected_nodes: usize,
    rendered_nodes: usize,
}

fn pop_clip_entry(
    clip_entry: ActiveClipEntry,
    parent_scene: &mut Scene,
    clip_cache: &mut ClipSceneCache,
    layout: &ResolvedLayout,
) {
    if clip_entry.is_skipped {
        return;
    }

    if clip_entry.rendered_nodes == clip_entry.expected_nodes {
        let content_hash = compute_clip_content_hash(clip_entry.clip_id, layout);
        clip_cache.insert(
            clip_entry.clip_id,
            CachedClipScene {
                content_hash,
                scene: clip_entry.scene.clone(),
            },
        );
    }

    if clip_entry.radius > 0.0 {
        let rrect = RoundedRect::new(
            clip_entry.x,
            clip_entry.y,
            clip_entry.x + clip_entry.width,
            clip_entry.y + clip_entry.height,
            clip_entry.radius,
        );
        parent_scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &rrect);
    } else {
        let rect = Rect::new(
            clip_entry.x,
            clip_entry.y,
            clip_entry.x + clip_entry.width,
            clip_entry.y + clip_entry.height,
        );
        parent_scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &rect);
    }

    parent_scene.append(
        &clip_entry.scene,
        Some(Affine::translate((-clip_entry.scroll_x, -clip_entry.scroll_y))),
    );
    parent_scene.pop_layer();
}

/// Options for building a Vello scene from a ResolvedLayout.
#[derive(Debug, Clone)]
pub struct SceneOptions {
    /// Optional background color for the viewport / canvas.
    pub background: Option<Color>,
    /// Display / DPI scale factor (e.g. 2.0 on macOS Retina displays).
    pub scale_factor: f64,
    /// Scroll offset (scroll_x, scroll_y) in logical document coordinates.
    pub scroll_offset: (f64, f64),
}

impl Default for SceneOptions {
    fn default() -> Self {
        Self {
            background: Some(Color::WHITE),
            scale_factor: 1.0,
            scroll_offset: (0.0, 0.0),
        }
    }
}

fn get_clip_chain(
    clip_id: Option<NodeId>,
    layout: &ResolvedLayout,
) -> Vec<NodeId> {
    let mut chain = Vec::new();
    let mut curr = clip_id;
    let mut visited = std::collections::HashSet::new();

    while let Some(id) = curr {
        if id.is_window() || !visited.insert(id) {
            break;
        }
        chain.push(id);
        curr = layout
            .get_value(id, "up")
            .and_then(|v| v.as_node())
            .filter(|up_id| !up_id.is_window());
    }

    chain.reverse(); // root-to-leaf order
    chain
}

/// Builds a `vello::Scene` from a `ResolvedLayout` using active `TextSceneCache` and `ClipSceneCache`.
pub fn build_scene(
    layout: &ResolvedLayout,
    font_cx: &mut FontContext,
    _layout_cx: &mut LayoutContext<()>,
    text_cache: &mut TextSceneCache,
    clip_cache: &mut ClipSceneCache,
    options: &SceneOptions,
) -> Scene {
    let mut root_scene = Scene::new();
    let mut text_layout_cx = LayoutContext::<[u8; 4]>::new();

    // 1. Draw canvas background if requested
    if let Some(bg) = options.background {
        if bg.components[3] > 0.0 {
            // Find bounding box or maximum extents (starting with window bounds if available)
            let min_x = options.scroll_offset.0.min(0.0);
            let min_y = options.scroll_offset.1.min(0.0);
            let mut max_w: f64 = layout
                .get_value(NodeId::WINDOW, "width")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let mut max_h: f64 = layout
                .get_value(NodeId::WINDOW, "height")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            for node in &layout.nodes {
                if !node.active {
                    continue;
                }
                max_w = max_w.max(node.rect.x + node.rect.width);
                max_h = max_h.max(node.rect.y + node.rect.height);
            }
            let max_x = max_w + (-min_x);
            let max_y = max_h + (-min_y);
            if max_x > min_x && max_y > min_y {
                let rect = Rect::new(min_x, min_y, max_x, max_y);
                root_scene.fill(Fill::NonZero, Affine::IDENTITY, Brush::Solid(bg), None, &rect);
            }
        }
    }

    let mut clip_stack: Vec<ActiveClipEntry> = Vec::new();
    let mut active_text_order: Vec<NodeId> = Vec::new();

    // 2. Iterate in topological painter's order
    for node in layout.render_order() {
        if !node.is_paint_primitive() {
            continue;
        }

        // Inline descendants of a Text node are rendered as styled spans by the parent Text node
        // (unless enclosed inside an \InlineBox, which renders its own internal children).
        let mut is_inline_descendant = false;
        let mut curr_parent = node.parent;
        while let Some(pid) = curr_parent {
            if let Some(pnode) = layout.get_node(pid) {
                if pnode.is_inline_box {
                    break;
                }
                if pnode.name == "Text" {
                    is_inline_descendant = true;
                    break;
                }
                curr_parent = pnode.parent;
            } else {
                break;
            }
        }
        if is_inline_descendant {
            continue;
        }

        let target_chain = get_clip_chain(node.clip, layout);
        let common_len = clip_stack
            .iter()
            .map(|e| e.clip_id)
            .zip(&target_chain)
            .take_while(|(a, b)| a == *b)
            .count();

        while clip_stack.len() > common_len {
            let clip_entry = clip_stack.pop().unwrap();
            let parent_scene = if let Some(parent) = clip_stack.last_mut() {
                &mut parent.scene
            } else {
                &mut root_scene
            };
            pop_clip_entry(clip_entry, parent_scene, clip_cache, layout);
        }

        for &clip_node_id in &target_chain[common_len..] {
            let (x, y, width, height, radius) = if let Some(box_node_id) = layout.get_value(clip_node_id, "box").and_then(|v| v.as_node()) {
                let get_box_val = |port: &str| -> f64 {
                    layout
                        .get_value(box_node_id, port)
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0)
                };
                let x = get_box_val("x");
                let y = get_box_val("y");
                let w = get_box_val("width");
                let h = get_box_val("height");
                let radius = layout
                    .get_value(box_node_id, "radius")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                (x, y, w, h, radius)
            } else {
                (0.0, 0.0, 0.0, 0.0, 0.0)
            };

            let scroll_x = layout
                .get_value(clip_node_id, "scroll_x")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let scroll_y = layout
                .get_value(clip_node_id, "scroll_y")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);

            let expected_nodes = layout
                .nodes
                .iter()
                .filter(|n| n.active && n.clip == Some(clip_node_id))
                .count();

            // If the parent clip is already skipped, this child clip is also skipped
            let parent_skipped = clip_stack.last().map_or(false, |e| e.is_skipped);
            if parent_skipped {
                clip_stack.push(ActiveClipEntry {
                    clip_id: clip_node_id,
                    scene: Scene::new(),
                    scroll_x,
                    scroll_y,
                    x,
                    y,
                    width,
                    height,
                    radius,
                    is_skipped: true,
                    expected_nodes,
                    rendered_nodes: 0,
                });
                continue;
            }

            let content_hash = compute_clip_content_hash(clip_node_id, layout);
            if let Some(cached) = clip_cache.get(&clip_node_id) {
                if cached.content_hash == content_hash {
                    // Cache Hit: Immediately append the cached clip scene transformed by GPU translate!
                    let parent_scene = if let Some(parent) = clip_stack.last_mut() {
                        &mut parent.scene
                    } else {
                        &mut root_scene
                    };

                    if radius > 0.0 {
                        let rrect = RoundedRect::new(x, y, x + width, y + height, radius);
                        parent_scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &rrect);
                    } else {
                        let rect = Rect::new(x, y, x + width, y + height);
                        parent_scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &rect);
                    }
                    parent_scene.append(&cached.scene, Some(Affine::translate((-scroll_x, -scroll_y))));
                    parent_scene.pop_layer();

                    clip_stack.push(ActiveClipEntry {
                        clip_id: clip_node_id,
                        scene: Scene::new(),
                        scroll_x,
                        scroll_y,
                        x,
                        y,
                        width,
                        height,
                        radius,
                        is_skipped: true,
                        expected_nodes,
                        rendered_nodes: 0,
                    });
                    continue;
                }
            }

            // Cache Miss:
            clip_stack.push(ActiveClipEntry {
                clip_id: clip_node_id,
                scene: Scene::new(),
                scroll_x,
                scroll_y,
                x,
                y,
                width,
                height,
                radius,
                is_skipped: false,
                expected_nodes,
                rendered_nodes: 0,
            });
        }

        // If any clip in the active stack is skipped, skip rendering this node
        if clip_stack.iter().any(|e| e.is_skipped) {
            if node.name == "Text" {
                let selectable = node
                    .properties
                    .get("selectable")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                active_text_order.push(node.id);
                text_cache
                    .shaped_texts
                    .update_entry_metadata(node.id, node.rect, node.clip, selectable);
            }
            continue;
        }

        // Count this node towards the active clip
        if let Some(entry) = clip_stack.last_mut() {
            if node.clip == Some(entry.clip_id) {
                entry.rendered_nodes += 1;
            }
        }

        let active_scene = if let Some(current) = clip_stack.last_mut() {
            &mut current.scene
        } else {
            &mut root_scene
        };

        let node_opacity = node
            .properties
            .get("opacity")
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0)
            .clamp(0.0, 1.0) as f32;
        if node_opacity <= 0.0 {
            continue;
        }

        let is_rect = node.name == "Rect";

        // Render filled rectangle (only for \Rect paint primitives)
        if is_rect && node.rect.width > 0.0 && node.rect.height > 0.0 {
            let color_val = node.properties.get("color");

            let mut color = match color_val {
                Some(Value::Color(c)) | Some(Value::String(c)) => parse_color(c),
                _ => Color::TRANSPARENT,
            };
            if node_opacity < 1.0 - 1e-6 {
                color = color.multiply_alpha(node_opacity);
            }

            let (tl, tr, br, bl) = extract_corner_radii(&node.properties);
            let has_radius = tl > 0.0 || tr > 0.0 || br > 0.0 || bl > 0.0;
            let radii = RoundedRectRadii::new(tl, tr, br, bl);

            let x0 = node.rect.x;
            let y0 = node.rect.y;
            let x1 = x0 + node.rect.width;
            let y1 = y0 + node.rect.height;

            // Drop shadow (synthesized from \Shadow bundle)
            if let Some(Value::Color(sc) | Value::String(sc)) = node.properties.get("shadow_color") {
                let mut shadow_color = parse_color(sc);
                if node_opacity < 1.0 - 1e-6 {
                    shadow_color = shadow_color.multiply_alpha(node_opacity);
                }
                if shadow_color.components[3] > 0.0 {
                    let dx = node
                        .properties
                        .get("shadow_offset_x")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    let dy = node
                        .properties
                        .get("shadow_offset_y")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    let blur = node
                        .properties
                        .get("shadow_blur")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    let spread = node
                        .properties
                        .get("shadow_spread")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);

                    if blur > 0.0 || spread != 0.0 || dx != 0.0 || dy != 0.0 {
                        let sx0 = x0 + dx - spread;
                        let sy0 = y0 + dy - spread;
                        let sx1 = x1 + dx + spread;
                        let sy1 = y1 + dy + spread;
                        if sx1 > sx0 && sy1 > sy0 {
                            let base_radius = tl.max(tr).max(br).max(bl);
                            let shadow_radius = (base_radius + spread).max(0.0);
                            let std_dev = (blur * 0.5).max(0.0);
                            let shadow_rect = Rect::new(sx0, sy0, sx1, sy1);
                            if std_dev > 0.0 {
                                active_scene.draw_blurred_rounded_rect(
                                    Affine::IDENTITY,
                                    shadow_rect,
                                    shadow_color,
                                    shadow_radius,
                                    std_dev,
                                );
                            } else if shadow_radius > 0.0 {
                                let rrect = RoundedRect::new(sx0, sy0, sx1, sy1, shadow_radius);
                                active_scene.fill(
                                    Fill::NonZero,
                                    Affine::IDENTITY,
                                    Brush::Solid(shadow_color),
                                    None,
                                    &rrect,
                                );
                            } else {
                                active_scene.fill(
                                    Fill::NonZero,
                                    Affine::IDENTITY,
                                    Brush::Solid(shadow_color),
                                    None,
                                    &shadow_rect,
                                );
                            }
                        }
                    }
                }
            }

            if color.components[3] > 0.0 {
                if has_radius {
                    let rrect = RoundedRect::new(x0, y0, x1, y1, radii);
                    active_scene.fill(Fill::NonZero, Affine::IDENTITY, Brush::Solid(color), None, &rrect);
                } else {
                    let rect = Rect::new(x0, y0, x1, y1);
                    active_scene.fill(Fill::NonZero, Affine::IDENTITY, Brush::Solid(color), None, &rect);
                }
            }

            // Stroke / border
            let stroke_width = node
                .properties
                .get("border_width")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);

            if stroke_width > 0.0 {
                let mut stroke_color = node
                    .properties
                    .get("border_color")
                    .map(|v| match v {
                        Value::Color(c) | Value::String(c) => parse_color(c),
                        _ => Color::BLACK,
                    })
                    .unwrap_or(Color::BLACK);
                if node_opacity < 1.0 - 1e-6 {
                    stroke_color = stroke_color.multiply_alpha(node_opacity);
                }

                let stroke = Stroke::new(stroke_width);
                if has_radius {
                    let rrect = RoundedRect::new(x0, y0, x1, y1, radii);
                    active_scene.stroke(&stroke, Affine::IDENTITY, Brush::Solid(stroke_color), None, &rrect);
                } else {
                    let rect = Rect::new(x0, y0, x1, y1);
                    active_scene.stroke(&stroke, Affine::IDENTITY, Brush::Solid(stroke_color), None, &rect);
                }
            }
        }

        // Render stroked line segment (for \Line paint primitives)
        if node.name == "Line" {
            let x1 = node
                .properties
                .get("x1")
                .and_then(|v| v.as_f64())
                .unwrap_or(node.rect.x);
            let y1 = node
                .properties
                .get("y1")
                .and_then(|v| v.as_f64())
                .unwrap_or(node.rect.y);
            let x2 = node
                .properties
                .get("x2")
                .and_then(|v| v.as_f64())
                .unwrap_or(node.rect.x + node.rect.width);
            let y2 = node
                .properties
                .get("y2")
                .and_then(|v| v.as_f64())
                .unwrap_or(node.rect.y + node.rect.height);

            let thickness = node
                .properties
                .get("thickness")
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0);

            if thickness > 0.0 {
                let color_val = node.properties.get("color");
                let mut color = match color_val {
                    Some(Value::Color(c)) | Some(Value::String(c)) => parse_color(c),
                    _ => Color::BLACK,
                };
                if node_opacity < 1.0 - 1e-6 {
                    color = color.multiply_alpha(node_opacity);
                }

                if color.components[3] > 0.0 {
                    let cap_val = node.properties.get("cap");
                    let cap = match cap_val {
                        Some(Value::Enum { variant, .. }) => match variant.as_str() {
                            "Round" | "round" => Cap::Round,
                            "Square" | "square" => Cap::Square,
                            _ => Cap::Butt,
                        },
                        Some(Value::String(s)) => match s.to_ascii_lowercase().as_str() {
                            "round" => Cap::Round,
                            "square" => Cap::Square,
                            _ => Cap::Butt,
                        },
                        _ => Cap::Butt,
                    };

                    let stroke = Stroke::new(thickness).with_caps(cap);
                    let line = Line::new((x1, y1), (x2, y2));
                    active_scene.stroke(
                        &stroke,
                        Affine::IDENTITY,
                        Brush::Solid(color),
                        None,
                        &line,
                    );
                }
            }
        }

        // Render image (for \Image paint primitives)
        if node.name == "Image" {
            crate::render::image::draw_image_node(active_scene, node, layout);
            continue;
        }

        // Render text
        let is_standalone_span_text = node.text_content.is_some()
            && !node
                .parent
                .and_then(|pid| layout.get_node(pid))
                .map_or(false, |p| p.text_content.is_some());
        let is_text_primitive = node.name == "Text" || is_standalone_span_text;
        if !is_text_primitive {
            continue;
        }

        let (resolved_text_opt, resolved_spans, resolved_boxes, _) =
            crate::compiler::text::resolve_active_rich_text(node, layout);
        if let Some(ref text) = resolved_text_opt {
            if !text.is_empty() {
                let fnode = node
                    .font
                    .or_else(|| node.properties.get("font").and_then(|v| v.as_node()))
                    .and_then(|fid| layout.get_node(fid));

                let font_size = fnode
                    .and_then(|f| f.properties.get("size"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(16.0) as f32;

                let font_weight = fnode
                    .and_then(|f| f.properties.get("weight"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(400.0) as f32;

                let font_family = fnode
                    .and_then(|f| f.properties.get("family"))
                    .and_then(|v| v.as_str());

                let font_italic = fnode
                    .and_then(|f| f.properties.get("italic"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);

                let font_small_caps = fnode
                    .and_then(|f| f.properties.get("small_caps"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);

                let font_letter_spacing = fnode
                    .and_then(|f| f.properties.get("letter_spacing"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0) as f32;

                let text_color = fnode
                    .and_then(|f| f.properties.get("color"))
                    .map(|v| match v {
                        Value::Color(c) | Value::String(c) => parse_color(c),
                        _ => Color::BLACK,
                    })
                    .unwrap_or(Color::BLACK);

                let align_str = node
                    .properties
                    .get("align")
                    .and_then(|v| v.as_str());
                let indent = node
                    .properties
                    .get("indent")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);

                let span_backgrounds = crate::compiler::text::collect_span_backgrounds(
                    layout,
                    &resolved_spans,
                    &resolved_boxes,
                );

                // Build span render keys to detect hover/style changes
                let mut span_keys = Vec::with_capacity(resolved_spans.len() + span_backgrounds.len());
                for span in &resolved_spans {
                    let mut color_str = span.style.color.clone();
                    let mut underline = span.style.underline;
                    let mut bg_str = span.style.bg_color.clone();

                    if let Some(child_id) = span.node_id {
                        if let Some(child_node) = layout.get_node(child_id) {
                            if let Some(bg) = child_node
                                .properties
                                .get("current_bg")
                                .or_else(|| child_node.properties.get("bg"))
                                .and_then(|v| v.as_str())
                            {
                                bg_str = Some(bg.to_string());
                            }
                            if let Some(c) = child_node
                                .properties
                                .get("current_color")
                                .or_else(|| child_node.properties.get("color"))
                                .and_then(|v| v.as_str())
                            {
                                color_str = Some(c.to_string());
                            }
                            if let Some(u) = child_node
                                .properties
                                .get("current_underline")
                                .or_else(|| child_node.properties.get("underline"))
                                .and_then(|v| v.as_bool())
                            {
                                underline = u;
                            }
                        }
                    }

                    span_keys.push(SpanRenderKey {
                        range: span.range.clone(),
                        color: color_str,
                        underline,
                        bg_color: bg_str,
                        bg_outset_x: span.style.bg_outset_x.map(|v| v.to_bits()),
                        bg_outset_y: span.style.bg_outset_y.map(|v| v.to_bits()),
                        bg_radius: span.style.bg_radius.map(|v| v.to_bits()),
                        font_size: span.style.font_size.map(|v| v.to_bits()),
                        font_weight: span.style.font_weight.map(|v| v.to_bits()),
                        font_family: span.style.font_family.clone(),
                        italic: span.style.italic,
                        small_caps: span.style.small_caps,
                        baseline_shift: span.style.baseline_shift.to_bits(),
                    });
                }
                for sbg in &span_backgrounds {
                    span_keys.push(SpanRenderKey {
                        range: sbg.node_id.0..sbg.node_id.0,
                        color: None,
                        underline: false,
                        bg_color: Some(sbg.bg_color.clone()),
                        bg_outset_x: Some(sbg.outset_x.to_bits()),
                        bg_outset_y: Some(sbg.outset_y.to_bits()),
                        bg_radius: Some(sbg.radius.to_bits()),
                        font_size: None,
                        font_weight: None,
                        font_family: None,
                        italic: false,
                        small_caps: None,
                        baseline_shift: 0,
                    });
                }

                let start_at_prop = node
                    .properties
                    .get("start_at")
                    .and_then(|v| v.as_str());

                let line_height_prop = fnode
                    .filter(|f| f.formulas.has_custom_line_height())
                    .and_then(|f| f.properties.get("line_height"))
                    .and_then(|v| v.as_f64())
                    .filter(|&h| h > 0.0);

                let inline_box_keys: Vec<(usize, usize, u64, u64)> = resolved_boxes
                    .iter()
                    .map(|ib| {
                        (
                            ib.node_id.0,
                            ib.index,
                            ib.width.to_bits(),
                            ib.baseline_offset.to_bits(),
                        )
                    })
                    .collect();

                let para_opts =
                    crate::compiler::text::ParagraphLayoutOptions::from_node_properties(
                        &node.properties,
                    );
                let current_key = TextRenderKey {
                    text: text.to_string(),
                    width: node.rect.width,
                    font_size,
                    font_weight,
                    font_family: font_family.map(|s| s.to_string()),
                    font_italic,
                    font_small_caps,
                    color: color_to_rgba8(&text_color),
                    align: align_str.map(|s| s.to_string()),
                    indent: indent.to_bits(),
                    spans: span_keys,
                    inline_boxes: inline_box_keys,
                    start_at: start_at_prop.map(|s| s.to_string()),
                    line_height: line_height_prop.map(|h| h.to_bits()),
                    letter_spacing: font_letter_spacing.to_bits() as u64,
                    para_opts: para_opts.cache_key(),
                };

                let selectable = node
                    .properties
                    .get("selectable")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                active_text_order.push(node.id);

                // Check 1-element cache:
                if let Some(cached) = text_cache.get(&node.id) {
                    if cached.key == current_key {
                        // CACHE HIT: 100% of the time during scrolling!
                        let tx = Affine::translate((node.rect.x, node.rect.y + cached.y_offset));
                        if node_opacity < 1.0 - 1e-6 {
                            let pad = font_size as f64;
                            let layer_rect = Rect::new(
                                node.rect.x - pad,
                                node.rect.y + cached.y_offset - pad,
                                node.rect.x + node.rect.width + pad,
                                node.rect.y + node.rect.height + pad,
                            );
                            active_scene.push_layer(
                                Fill::NonZero,
                                BlendMode::default(),
                                node_opacity,
                                Affine::IDENTITY,
                                &layer_rect,
                            );
                            active_scene.append(&cached.scene, Some(tx));
                            active_scene.pop_layer();
                        } else {
                            active_scene.append(&cached.scene, Some(tx));
                        }
                        text_cache.shaped_texts.update_entry_metadata(
                            node.id,
                            node.rect,
                            node.clip,
                            selectable,
                        );
                        continue;
                    }
                }

                // CACHE MISS: Build local scene at origin (0.0, 0.0)
                let mut local_scene = Scene::new();

                let wrap_width = (node.rect.width > 0.0 && node.formulas.has_constrained_width())
                    .then_some(node.rect.width);
                let prep = crate::compiler::text::prepare_rich_text_for_shaping_with_options(
                    font_cx,
                    text,
                    font_size,
                    font_weight,
                    font_family,
                    font_italic,
                    font_small_caps,
                    font_letter_spacing as f64,
                    line_height_prop,
                    wrap_width,
                    align_str,
                    indent,
                    &resolved_spans,
                    &resolved_boxes,
                    &para_opts,
                );
                let has_explicit_breaks = prep.as_ref().is_some_and(|p| p.has_explicit_breaks);
                let (text, spans_slice, boxes_slice, smcp_ranges, synth_ranges) = match &prep {
                    Some(p) => (
                        p.text.as_str(),
                        p.spans.as_slice(),
                        p.inline_boxes.as_slice(),
                        p.smcp_ranges.as_slice(),
                        p.synthetic_size_ranges.as_slice(),
                    ),
                    None => (
                        text.as_str(),
                        resolved_spans.as_slice(),
                        resolved_boxes.as_slice(),
                        &[][..],
                        &[][..],
                    ),
                };

                let mut builder = text_layout_cx.ranged_builder(font_cx, text, 1.0, true);
                builder.push_default(StyleProperty::FontSize(font_size));
                builder.push_default(StyleProperty::Brush(color_to_rgba8(&text_color)));
                if (font_weight - 400.0).abs() > 1.0 {
                    builder.push_default(StyleProperty::FontWeight(FontWeight::new(font_weight)));
                }
                if let Some(family) = font_family {
                    if !family.is_empty() {
                        builder.push_default(StyleProperty::FontFamily(FontFamily::from(family)));
                    }
                }
                if font_italic {
                    builder.push_default(StyleProperty::FontStyle(FontStyle::Italic));
                }
                if font_letter_spacing.abs() > 1e-4 {
                    builder.push_default(StyleProperty::LetterSpacing(font_letter_spacing));
                }
                if para_opts.word_spacing.abs() > 1e-4 {
                    builder.push_default(StyleProperty::WordSpacing(para_opts.word_spacing as f32));
                }
                builder.push_default(StyleProperty::OverflowWrap(
                    crate::compiler::text::parley_overflow_wrap(para_opts.overflow_wrap),
                ));
                if let Some(lh) = line_height_prop {
                    builder.push_default(StyleProperty::LineHeight(parley::style::LineHeight::Absolute(lh as f32)));
                }

                // Push span styles (fonts, colors, italic, underlines) to range builder
                for span in spans_slice {
                    let mut color_str = span.style.color.as_deref();
                    let mut underline = span.style.underline;

                    if let Some(child_id) = span.node_id {
                        if let Some(child_node) = layout.get_node(child_id) {
                            if let Some(c) = child_node
                                .properties
                                .get("current_color")
                                .or_else(|| child_node.properties.get("color"))
                                .and_then(|v| v.as_str())
                            {
                                color_str = Some(c);
                            }
                            if let Some(u) = child_node
                                .properties
                                .get("current_underline")
                                .or_else(|| child_node.properties.get("underline"))
                                .and_then(|v| v.as_bool())
                            {
                                underline = u;
                            }
                        }
                    }

                    if let Some(sz) = span.style.font_size {
                        if sz > 0.0 {
                            builder.push(StyleProperty::FontSize(sz as f32), span.range.clone());
                        }
                    }
                    if let Some(wt) = span.style.font_weight {
                        if wt > 0.0 {
                            builder.push(StyleProperty::FontWeight(FontWeight::new(wt as f32)), span.range.clone());
                        }
                    }
                    if let Some(ref fam) = span.style.font_family {
                        if !fam.is_empty() {
                            builder.push(StyleProperty::FontFamily(FontFamily::from(fam.as_str())), span.range.clone());
                        }
                    }
                    if span.style.italic {
                        builder.push(StyleProperty::FontStyle(FontStyle::Italic), span.range.clone());
                    }
                    if let Some(c_str) = color_str {
                        let c = parse_color(c_str);
                        builder.push(StyleProperty::Brush(color_to_rgba8(&c)), span.range.clone());
                    }
                    if underline {
                        builder.push(StyleProperty::Underline(true), span.range.clone());
                    }
                }

                crate::compiler::text::push_small_caps_styles(
                    &mut builder,
                    smcp_ranges,
                    synth_ranges,
                    text.len(),
                );

                crate::compiler::text::push_first_line_indent_box(
                    &mut builder,
                    indent,
                    !text.is_empty() || !boxes_slice.is_empty(),
                );

                for ib in boxes_slice {
                    builder.push_inline_box(parley::InlineBox {
                        id: ib.node_id.0 as u64,
                        kind: parley::InlineBoxKind::InFlow,
                        index: ib.index.min(text.len()),
                        width: ib.width.max(0.0) as f32,
                        height: ib.baseline_offset.max(0.0) as f32,
                    });
                }

                let mut layout_text = builder.build(text);
                crate::compiler::text::break_lines_for_layout(
                    &mut layout_text,
                    wrap_width,
                    has_explicit_breaks,
                    align_str,
                );

                let alignment = match align_str {
                    Some("center") | Some("Center") => Alignment::Center,
                    Some("right") | Some("Right") | Some("end") | Some("End") => Alignment::End,
                    Some("justify") | Some("Justify") | Some("justify_all") | Some("JustifyAll") => {
                        Alignment::Justify
                    }
                    _ => Alignment::Start,
                };
                layout_text.align(alignment, AlignmentOptions::default());

                let m = crate::compiler::text::measure_font_metrics(font_size as f64, font_weight as f64, font_family);
                let first_baseline = layout_text
                    .lines()
                    .next()
                    .map(|l| l.metrics().baseline as f64)
                    .unwrap_or(m.baseline);
                let y_offset = match start_at_prop {
                    Some(s) if s.eq_ignore_ascii_case("ascender") => -(first_baseline - m.ascent),
                    Some(s) if s.eq_ignore_ascii_case("emtop") || s.eq_ignore_ascii_case("em_top") => -(first_baseline - m.em_top),
                    Some(s) if s.eq_ignore_ascii_case("capital") => -(first_baseline - m.cap_height),
                    Some(s) if s.eq_ignore_ascii_case("lineheight") || s.eq_ignore_ascii_case("line_height") || s.eq_ignore_ascii_case("full") => 0.0,
                    _ => -(first_baseline - m.cap_height),
                };

                // Draw any span background highlights (e.g. focused_bg on links or bg on \Code) in local coordinates
                for sbg in &span_backgrounds {
                    if let Some(child_node) = layout.get_node(sbg.node_id) {
                        let bg_color = parse_color(&sbg.bg_color);
                        if bg_color.components[3] > 0.0 {
                            for frag in &child_node.fragments {
                                let local_x = frag.x - node.rect.x;
                                let local_y = frag.y - (node.rect.y + y_offset);
                                let pad_rect = Rect::new(
                                    local_x - sbg.outset_x,
                                    local_y - sbg.outset_y,
                                    local_x + frag.width + sbg.outset_x,
                                    local_y + frag.height + sbg.outset_y,
                                );
                                if pad_rect.width() <= 0.0 || pad_rect.height() <= 0.0 {
                                    continue;
                                }
                                let rounded = RoundedRect::from_rect(pad_rect, sbg.radius);
                                local_scene.fill(
                                    Fill::NonZero,
                                    Affine::IDENTITY,
                                    Brush::Solid(bg_color),
                                    None,
                                    &rounded,
                                );
                            }
                        }
                    }
                }

                // Render lines and glyphs into local_scene
                let all_lines: Vec<_> = layout_text.lines().collect();
                let total_lines = all_lines.len();
                let mut line_justify: Vec<(f32, usize)> = Vec::with_capacity(total_lines);
                for (line_idx, line) in all_lines.into_iter().enumerate() {
                    let (line_space_extra, line_space_limit) =
                        crate::compiler::text::compute_manual_justify_line_spaces(
                            &line,
                            line_idx,
                            total_lines,
                            text,
                            align_str,
                            node.rect.width,
                        );
                    line_justify.push((line_space_extra, line_space_limit));

                    let mut spaces_applied = 0usize;
                    let mut line_extra_x = 0.0f32;
                    let mut run_cursor: Option<(usize, usize)> = None;

                    for item in line.items() {
                        if let PositionedLayoutItem::GlyphRun(glyph_run) = item {
                            let run = glyph_run.run();
                            let glyph_count = glyph_run.glyphs().count();
                            let start_idx = match run_cursor {
                                Some((ri, idx)) if ri == run.index() => idx,
                                _ => 0,
                            };
                            let cluster_ranges: Vec<std::ops::Range<usize>> = run
                                .visual_clusters()
                                .flat_map(|c| {
                                    let r = c.text_range();
                                    c.glyphs().map(move |_| r.clone())
                                })
                                .skip(start_idx)
                                .take(glyph_count)
                                .collect();
                            run_cursor = Some((run.index(), start_idx + cluster_ranges.len()));

                            let run_range = run.text_range();
                            let y_shift = spans_slice
                                .iter()
                                .find(|s| !s.range.is_empty() && s.range.start <= run_range.start && run_range.end <= s.range.end)
                                .map(|s| s.style.baseline_shift as f32)
                                .unwrap_or(0.0);
                            let font = run.font();
                            let brush_u8 = glyph_run.style().brush;
                            let run_color = Color::from_rgba8(brush_u8[0], brush_u8[1], brush_u8[2], brush_u8[3]);

                            let mut positioned_vec: Vec<(vello::Glyph, f32)> =
                                Vec::with_capacity(glyph_count);
                            for (idx_g, g) in glyph_run.positioned_glyphs().enumerate() {
                                let gx = g.x + line_extra_x;
                                let is_internal_space = spaces_applied < line_space_limit
                                    && cluster_ranges
                                        .get(idx_g)
                                        .and_then(|cr| text.get(cr.clone()))
                                        .is_some_and(|s| {
                                            !s.is_empty()
                                                && s.chars().all(|ch| ch == ' ' || ch == '\u{00A0}')
                                        });
                                let eff_adv = if is_internal_space {
                                    spaces_applied += 1;
                                    line_extra_x += line_space_extra;
                                    g.advance + line_space_extra
                                } else {
                                    g.advance
                                };
                                positioned_vec.push((
                                    vello::Glyph {
                                        id: g.id,
                                        x: gx,
                                        y: g.y + y_shift,
                                    },
                                    eff_adv,
                                ));
                            }

                            local_scene
                                .draw_glyphs(font)
                                .font_size(run.font_size())
                                .transform(Affine::IDENTITY)
                                .brush(Brush::Solid(run_color))
                                .draw(Fill::NonZero, positioned_vec.iter().map(|(vg, _)| *vg));

                            // Draw underline if requested by span/style
                            if glyph_run.style().underline.is_some() {
                                let mut min_gx = f32::MAX;
                                let mut max_gx = f32::MIN;
                                let mut gy = 0.0;
                                for &(vg, adv) in &positioned_vec {
                                    if vg.x < min_gx {
                                        min_gx = vg.x;
                                    }
                                    let end_x = vg.x + adv;
                                    if end_x > max_gx {
                                        max_gx = end_x;
                                    }
                                    gy = vg.y;
                                }

                                if min_gx < max_gx {
                                    let (ul_top, ul_h) =
                                        crate::compiler::text::compute_underline_geometry(
                                            &run,
                                            gy as f64,
                                        );
                                    let underline_rect = vello::kurbo::Rect::new(
                                        min_gx as f64,
                                        ul_top,
                                        max_gx as f64,
                                        ul_top + ul_h,
                                    );
                                    local_scene.fill(
                                        Fill::NonZero,
                                        Affine::IDENTITY,
                                        Brush::Solid(run_color),
                                        None,
                                        &underline_rect,
                                    );
                                }
                            }
                        }
                    }
                }

                // Append local scene to active scene translated to node's position:
                let tx = Affine::translate((node.rect.x, node.rect.y + y_offset));
                if node_opacity < 1.0 - 1e-6 {
                    let pad = font_size as f64;
                    let layer_rect = Rect::new(
                        node.rect.x - pad,
                        node.rect.y + y_offset - pad,
                        node.rect.x + node.rect.width + pad,
                        node.rect.y + node.rect.height + pad,
                    );
                    active_scene.push_layer(
                        Fill::NonZero,
                        BlendMode::default(),
                        node_opacity,
                        Affine::IDENTITY,
                        &layer_rect,
                    );
                    active_scene.append(&local_scene, Some(tx));
                    active_scene.pop_layer();
                } else {
                    active_scene.append(&local_scene, Some(tx));
                }

                let shaped_text = text.to_string();
                text_cache.shaped_texts.insert(ShapedTextEntry {
                    node_id: node.id,
                    layout: layout_text,
                    shaped_text,
                    prepared: prep,
                    rect: node.rect,
                    y_offset,
                    clip: node.clip,
                    line_justify,
                    selectable,
                });

                // Save in 1-element cache:
                text_cache.insert(node.id, CachedTextScene {
                    key: current_key,
                    scene: local_scene,
                    y_offset,
                });
            }
        }
    }

    while let Some(clip_entry) = clip_stack.pop() {
        let parent_scene = if let Some(parent) = clip_stack.last_mut() {
            &mut parent.scene
        } else {
            &mut root_scene
        };
        pop_clip_entry(clip_entry, parent_scene, clip_cache, layout);
    }

    text_cache.shaped_texts.set_active_order(active_text_order);

    // Periodically prune dead nodes from caches if they have grown noticeably larger than active nodes
    if text_cache.len() > layout.nodes.len() + 64 {
        let active_ids: HashSet<NodeId> = layout.nodes.iter().map(|n| n.id).collect();
        text_cache.prune(&active_ids);
    }
    if clip_cache.len() > layout.nodes.len() + 16 {
        let active_ids: HashSet<NodeId> = layout.nodes.iter().map(|n| n.id).collect();
        clip_cache.prune(&active_ids);
    }

    let scale = if options.scale_factor > 0.0 {
        options.scale_factor
    } else {
        1.0
    };
    let has_scale = (scale - 1.0).abs() > 0.001;
    let has_scroll = options.scroll_offset.0.abs() > 0.001 || options.scroll_offset.1.abs() > 0.001;

    if has_scale || has_scroll {
        let transform = Affine::scale(scale) * Affine::translate((-options.scroll_offset.0, -options.scroll_offset.1));
        let mut transformed_scene = Scene::new();
        transformed_scene.append(&root_scene, Some(transform));
        transformed_scene
    } else {
        root_scene
    }
}

/// Convenience helper to build a `vello::Scene` without providing an external cache.
pub fn build_scene_without_cache(
    layout: &ResolvedLayout,
    font_cx: &mut FontContext,
    layout_cx: &mut LayoutContext<()>,
    options: &SceneOptions,
) -> Scene {
    let mut text_cache = TextSceneCache::new();
    let mut clip_cache = ClipSceneCache::new();
    build_scene(layout, font_cx, layout_cx, &mut text_cache, &mut clip_cache, options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::layout::{Rect, ResolvedNode};
    use crate::span::Span;

    #[test]
    fn test_text_scene_cache_hit_on_scroll() {
        let mut font_cx = FontContext::new();
        let mut layout_cx = LayoutContext::new();
        let mut text_cache = TextSceneCache::new();
        let mut clip_cache = ClipSceneCache::new();
        let options = SceneOptions::default();

        let node = ResolvedNode {
            id: NodeId(1),
            name: "Text".to_string(),
            key: None,
            parent: None,
            children: Vec::new(),
            rect: Rect::new(10.0, 50.0, 200.0, 30.0),
            z: 0.0,
            clip: None,
            text_content: Some("Hello World".to_string()),
            text_spans: Vec::new(),
            inline_boxes: Vec::new(),
            is_inline_box: false,
            fragments: Vec::new(),
            anchor_name: None,
            scope_id: None,
            properties: HashMap::new(),
            state_vars: Default::default(),
            env_vars: Default::default(),
            event_handlers: HashMap::new(),
            default_event_handlers: HashMap::new(),
            formulas: Default::default(),
            span: Span::default(),
            handle: None,
            font: None,
            var_name: None,
            overload_params: Default::default(),
            unfiltered_ports: HashMap::new(),
            skipped_upstream: HashMap::new(),
            active: true,
            scroll_x_dependent: false,
            scroll_y_dependent: false,
        };

        let mut layout = ResolvedLayout {
            roots: vec![NodeId(1)],
            nodes: vec![node.clone()],
            values: HashMap::new(),
            scope_tree: Default::default(),
            graph: None,
            image_assets: Default::default(),
        };

        // Frame 1: Initial render (cache miss)
        let _scene1 = build_scene(&layout, &mut font_cx, &mut layout_cx, &mut text_cache, &mut clip_cache, &options);
        assert_eq!(text_cache.len(), 1);
        let key_before = text_cache.get(&NodeId(1)).unwrap().key.clone();

        // Frame 2: Simulating vertical scroll (rect.y changes from 50.0 to 180.0)
        layout.nodes[0].rect.y = 180.0;
        let _scene2 = build_scene(&layout, &mut font_cx, &mut layout_cx, &mut text_cache, &mut clip_cache, &options);
        assert_eq!(text_cache.len(), 1);
        let key_after = text_cache.get(&NodeId(1)).unwrap().key.clone();

        // The key must match identically despite y moving, confirming a 100% cache hit!
        assert_eq!(key_before, key_after);

        // Frame 3: Mutating text content invalidates and updates cache
        layout.nodes[0].text_content = Some("Updated Text".to_string());
        let _scene3 = build_scene(&layout, &mut font_cx, &mut layout_cx, &mut text_cache, &mut clip_cache, &options);
        assert_eq!(text_cache.len(), 1);
        assert_eq!(text_cache.get(&NodeId(1)).unwrap().key.text, "Updated Text");
    }

    #[test]
    fn test_clip_scene_cache_hit_on_scroll() {
        let mut font_cx = FontContext::new();
        let mut layout_cx = LayoutContext::new();
        let mut text_cache = TextSceneCache::new();
        let mut clip_cache = ClipSceneCache::new();
        let options = SceneOptions::default();

        let box_node = ResolvedNode {
            id: NodeId(10),
            name: "Box".to_string(),
            key: None,
            parent: None,
            children: Vec::new(),
            rect: Rect::new(0.0, 0.0, 300.0, 200.0),
            z: 0.0,
            clip: None,
            text_content: None,
            text_spans: Vec::new(),
            inline_boxes: Vec::new(),
            is_inline_box: false,
            fragments: Vec::new(),
            anchor_name: None,
            scope_id: None,
            properties: HashMap::from([
                ("x".to_string(), Value::Distance(0.0)),
                ("y".to_string(), Value::Distance(0.0)),
                ("width".to_string(), Value::Distance(300.0)),
                ("height".to_string(), Value::Distance(200.0)),
            ]),
            state_vars: Default::default(),
            env_vars: Default::default(),
            event_handlers: HashMap::new(),
            default_event_handlers: HashMap::new(),
            formulas: Default::default(),
            span: Span::default(),
            handle: None,
            font: None,
            var_name: None,
            overload_params: Default::default(),
            unfiltered_ports: HashMap::new(),
            skipped_upstream: HashMap::new(),
            active: true,
            scroll_x_dependent: false,
            scroll_y_dependent: false,
        };

        let clip_node = ResolvedNode {
            id: NodeId(2),
            name: "Clip".to_string(),
            key: None,
            parent: None,
            children: vec![NodeId(3)],
            rect: Rect::new(0.0, 0.0, 300.0, 200.0),
            z: 0.0,
            clip: None,
            text_content: None,
            text_spans: Vec::new(),
            inline_boxes: Vec::new(),
            is_inline_box: false,
            fragments: Vec::new(),
            anchor_name: None,
            scope_id: None,
            properties: HashMap::from([
                ("box".to_string(), Value::Node(NodeId(10))),
                ("scroll_y".to_string(), Value::Distance(0.0)),
            ]),
            state_vars: Default::default(),
            env_vars: Default::default(),
            event_handlers: HashMap::new(),
            default_event_handlers: HashMap::new(),
            formulas: Default::default(),
            span: Span::default(),
            handle: None,
            font: None,
            var_name: None,
            overload_params: Default::default(),
            unfiltered_ports: HashMap::new(),
            skipped_upstream: HashMap::new(),
            active: true,
            scroll_x_dependent: false,
            scroll_y_dependent: false,
        };

        let child_node = ResolvedNode {
            id: NodeId(3),
            name: "Rect".to_string(),
            key: None,
            parent: Some(NodeId(2)),
            children: Vec::new(),
            rect: Rect::new(10.0, 20.0, 100.0, 50.0),
            z: 0.0,
            clip: Some(NodeId(2)),
            text_content: None,
            text_spans: Vec::new(),
            inline_boxes: Vec::new(),
            is_inline_box: false,
            fragments: Vec::new(),
            anchor_name: None,
            scope_id: None,
            properties: HashMap::from([
                ("color".to_string(), Value::Color("#3b82f6".to_string())),
            ]),
            state_vars: Default::default(),
            env_vars: Default::default(),
            event_handlers: HashMap::new(),
            default_event_handlers: HashMap::new(),
            formulas: Default::default(),
            span: Span::default(),
            handle: None,
            font: None,
            var_name: None,
            overload_params: Default::default(),
            unfiltered_ports: HashMap::new(),
            skipped_upstream: HashMap::new(),
            active: true,
            scroll_x_dependent: false,
            scroll_y_dependent: false,
        };

        let mut values = HashMap::new();
        values.insert(crate::compiler::graph::VarId::new(NodeId(2), "box"), Value::Node(NodeId(10)));
        values.insert(crate::compiler::graph::VarId::new(NodeId(2), "scroll_y"), Value::Distance(0.0));
        values.insert(crate::compiler::graph::VarId::new(NodeId(10), "x"), Value::Distance(0.0));
        values.insert(crate::compiler::graph::VarId::new(NodeId(10), "y"), Value::Distance(0.0));
        values.insert(crate::compiler::graph::VarId::new(NodeId(10), "width"), Value::Distance(300.0));
        values.insert(crate::compiler::graph::VarId::new(NodeId(10), "height"), Value::Distance(200.0));

        let mut layout = ResolvedLayout {
            roots: vec![NodeId(2)],
            nodes: vec![box_node, clip_node, child_node],
            values,
            scope_tree: Default::default(),
            graph: None,
            image_assets: Default::default(),
        };

        // Frame 1: Cache Miss
        let _scene1 = build_scene(&layout, &mut font_cx, &mut layout_cx, &mut text_cache, &mut clip_cache, &options);
        assert_eq!(clip_cache.len(), 1);
        let hash_before = clip_cache.get(&NodeId(2)).unwrap().content_hash;

        // Frame 2: Simulating vertical scroll - scroll_y changes on clip node and in values
        layout.values.insert(crate::compiler::graph::VarId::new(NodeId(2), "scroll_y"), Value::Distance(50.0));
        layout.nodes[1].properties.insert("scroll_y".to_string(), Value::Distance(50.0));

        // Child node static coordinates remain completely unchanged!
        assert_eq!(layout.nodes[2].rect.y, 20.0);

        let _scene2 = build_scene(&layout, &mut font_cx, &mut layout_cx, &mut text_cache, &mut clip_cache, &options);
        assert_eq!(clip_cache.len(), 1);
        let hash_after = clip_cache.get(&NodeId(2)).unwrap().content_hash;

        // Content hash must be 100% identical!
        assert_eq!(hash_before, hash_after, "Clip content hash must be identical when scrolling");
    }

    #[test]
    fn test_build_scene_populates_shaped_texts_across_cache_hits() {
        let src = r#"
            \Text(x: 20px, y: 20px, font: \Font(size: 16px)) {
                Native Vello Heading
            }
            \Text(x: 20px, y: 55px, font: \Font(size: 16px), selectable: false) {
                Non-Selectable Button
            }
            \Text(x: 20px, y: 90px, font: \Font(size: 16px)) {
                Body Paragraph
            }
        "#;
        let doc = crate::parser::parse_document(src).expect("parse");
        let registry = crate::component::ComponentRegistry::standard();
        let compiled = crate::compiler::CompiledDocument::compile_with_registry(
            &doc,
            400.0,
            200.0,
            std::path::Path::new("."),
            &crate::compiler::module::FsResolver,
            &registry,
        )
        .expect("compile");

        let mut font_cx = crate::compiler::text::create_font_context();
        let mut layout_cx = LayoutContext::new();
        let mut text_cache = TextSceneCache::new();
        let mut clip_cache = ClipSceneCache::new();
        let options = SceneOptions::default();

        // Frame 1: cache miss populates ShapedTextCache
        let _s1 = build_scene(
            compiled.layout(),
            &mut font_cx,
            &mut layout_cx,
            &mut text_cache,
            &mut clip_cache,
            &options,
        );
        assert_eq!(text_cache.shaped_texts().len(), 3);
        let all1 = text_cache
            .shaped_texts()
            .select_all_document()
            .expect("select_all_document on frame 1");
        assert_eq!(
            text_cache.shaped_texts().selected_text(all1),
            "Native Vello Heading\nBody Paragraph"
        );
        let rects1 = text_cache
            .shaped_texts()
            .selection_rects(all1, compiled.layout());
        assert_eq!(rects1.len(), 2);

        // Frame 2: 100% cache hit keeps ShapedTextCache intact and accurate
        let _s2 = build_scene(
            compiled.layout(),
            &mut font_cx,
            &mut layout_cx,
            &mut text_cache,
            &mut clip_cache,
            &options,
        );
        let all2 = text_cache
            .shaped_texts()
            .select_all_document()
            .expect("select_all_document on frame 2");
        assert_eq!(
            text_cache.shaped_texts().selected_text(all2),
            "Native Vello Heading\nBody Paragraph"
        );
        assert_eq!(
            text_cache
                .shaped_texts()
                .selection_rects(all2, compiled.layout()),
            rects1
        );
    }
}

