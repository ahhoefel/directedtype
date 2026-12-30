use std::collections::HashSet;
use std::sync::Arc;

use parley::layout::{AlignmentOptions, PositionedLayoutItem};
use parley::style::{FontFamily, FontStyle, FontWeight, StyleProperty};
use parley::{Alignment, FontContext, LayoutContext};
use vello_cpu::kurbo::{
    Affine, BezPath, Cap, Dashes, Join, Line, Point, Rect, RoundedRect, RoundedRectRadii, Shape,
    Stroke,
};
use vello_cpu::peniko::{
    BlendMode, Color, ColorStop, Extend, Fill, Gradient, ImageAlphaType, ImageBrush, Mix,
};
use vello_cpu::{Glyph, ImageSource, PaintType, PixelMetadata, Pixmap, RenderContext, Resources};

use crate::compiler::expanded::NodeId;
use crate::compiler::image::{lookup_loaded_image, DecodedImageData};
use crate::compiler::layout::{extract_corner_radii, ResolvedLayout, ResolvedNode};
use crate::compiler::text::{create_font_context, font_generation};
use crate::compiler::value::Value;
use crate::render::color::{parse_color_rgba8, Rgba8};
use crate::selection::{ShapedTextCache, ShapedTextEntry};

const PATH_TOLERANCE: f64 = 0.1;

/// Options controlling a single CPU rasterization pass via `vello_cpu`.
#[derive(Debug, Clone)]
pub struct CpuRenderOptions {
    /// Optional background fill color for the viewport.
    pub background: Option<Rgba8>,
    /// Display / DPI scale factor (e.g. `window.devicePixelRatio` in browsers).
    pub scale_factor: f64,
    /// Scroll offset `(scroll_x, scroll_y)` in logical document coordinates.
    pub scroll_offset: (f64, f64),
}

impl Default for CpuRenderOptions {
    fn default() -> Self {
        Self {
            background: Some(Rgba8::from_rgba8(255, 255, 255, 255)),
            scale_factor: 1.0,
            scroll_offset: (0.0, 0.0),
        }
    }
}

/// Stateful CPU 2D vector renderer powered by `vello_cpu` and Parley.
///
/// Mirrors the geometry, text shaping, clipping, shadow, and image semantics of
/// the GPU Vello backend (`src/render/scene.rs`) without requiring a GPU or `wgpu`.
pub struct CpuRenderer {
    font_cx: FontContext,
    font_gen: u64,
    layout_cx: LayoutContext<[u8; 4]>,
    resources: Resources,
    shaped_texts: ShapedTextCache,
}

impl Default for CpuRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuRenderer {
    /// Creates a new CPU renderer initialized from the shared font context.
    pub fn new() -> Self {
        Self {
            font_cx: create_font_context(),
            font_gen: font_generation(),
            layout_cx: LayoutContext::new(),
            resources: Resources::new(),
            shaped_texts: ShapedTextCache::new(),
        }
    }

    /// Returns the shaped Parley text layouts captured during the most recent render pass.
    pub fn shaped_texts(&self) -> &ShapedTextCache {
        &self.shaped_texts
    }

    /// Synchronizes this renderer's `FontContext` if new fonts were registered globally.
    pub fn sync_fonts(&mut self) {
        let global_gen = font_generation();
        if self.font_gen != global_gen {
            self.font_cx = create_font_context();
            self.font_gen = global_gen;
        }
    }

    /// Renders `layout` into a premultiplied RGBA8 `vello_cpu::Pixmap` of physical size `width x height`.
    pub fn render_to_pixmap(
        &mut self,
        layout: &ResolvedLayout,
        width: u16,
        height: u16,
        options: &CpuRenderOptions,
    ) -> Pixmap {
        self.sync_fonts();
        self.shaped_texts.clear();

        let safe_w = width.max(1);
        let safe_h = height.max(1);
        let mut ctx = RenderContext::new(safe_w, safe_h);

        // 1. Paint canvas background in physical pixel space
        if let Some(bg) = options.background {
            if bg.a > 0 {
                ctx.set_transform(Affine::IDENTITY);
                ctx.set_paint(rgba8_to_color(bg));
                ctx.fill_rect(&Rect::new(0.0, 0.0, safe_w as f64, safe_h as f64));
            }
        }

        let scale = if options.scale_factor > 0.0 {
            options.scale_factor
        } else {
            1.0
        };
        let base_transform = Affine::scale(scale)
            * Affine::translate((-options.scroll_offset.0, -options.scroll_offset.1));

        let mut clip_stack: Vec<ActiveCpuClip> = Vec::new();
        let mut current_transform = base_transform;
        ctx.set_transform(current_transform);

        // 2. Iterate primitives in topological painter's order
        for node in layout.render_order() {
            if !node.is_paint_primitive() {
                continue;
            }

            if is_inline_descendant(node, layout) {
                continue;
            }

            // Reconcile nested \Clip stack
            let target_chain = get_clip_chain(node.clip, layout);
            let common_len = clip_stack
                .iter()
                .map(|e| e.clip_id)
                .zip(&target_chain)
                .take_while(|(a, b)| a == *b)
                .count();

            while clip_stack.len() > common_len {
                let popped = clip_stack.pop().unwrap();
                ctx.pop_layer();
                current_transform = popped.parent_transform;
                ctx.set_transform(current_transform);
            }

            for &clip_node_id in &target_chain[common_len..] {
                let (x, y, cw, ch, radius) = if let Some(box_node_id) =
                    layout.get_value(clip_node_id, "box").and_then(|v| v.as_node())
                {
                    let get_box_val = |port: &str| -> f64 {
                        layout
                            .get_value(box_node_id, port)
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0)
                    };
                    (
                        get_box_val("x"),
                        get_box_val("y"),
                        get_box_val("width"),
                        get_box_val("height"),
                        layout
                            .get_value(box_node_id, "radius")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                    )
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

                let clip_path = if radius > 0.0 {
                    RoundedRect::new(x, y, x + cw, y + ch, radius).to_path(PATH_TOLERANCE)
                } else {
                    Rect::new(x, y, x + cw, y + ch).to_path(PATH_TOLERANCE)
                };

                ctx.set_transform(current_transform);
                ctx.push_clip_layer(&clip_path);

                let parent_transform = current_transform;
                current_transform =
                    current_transform * Affine::translate((-scroll_x, -scroll_y));
                ctx.set_transform(current_transform);

                clip_stack.push(ActiveCpuClip {
                    clip_id: clip_node_id,
                    parent_transform,
                });
            }

            let node_opacity = node
                .properties
                .get("opacity")
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0)
                .clamp(0.0, 1.0) as f32;
            if node_opacity <= 0.0 {
                continue;
            }

            match node.name.as_str() {
                "Rect" => {
                    draw_rect_node(&mut ctx, node, node_opacity, current_transform);
                }
                "Line" => {
                    draw_line_node(&mut ctx, node, node_opacity, current_transform);
                }
                "Image" => {
                    draw_image_node(&mut ctx, node, layout, node_opacity, current_transform);
                }
                _ => {
                    let is_standalone_span_text = node.text_content.is_some()
                        && !node
                            .parent
                            .and_then(|pid| layout.get_node(pid))
                            .is_some_and(|p| p.text_content.is_some());
                    if node.name == "Text" || is_standalone_span_text {
                        self.draw_text_node(
                            &mut ctx,
                            node,
                            layout,
                            node_opacity,
                            current_transform,
                        );
                    }
                }
            }
        }

        while let Some(popped) = clip_stack.pop() {
            ctx.pop_layer();
            current_transform = popped.parent_transform;
            ctx.set_transform(current_transform);
        }

        let mut pixmap = Pixmap::new(safe_w, safe_h);
        ctx.flush();
        ctx.render(&mut pixmap, &mut self.resources);
        pixmap
    }

    /// Renders `layout` into an **unpremultiplied** RGBA8 byte buffer (`width * height * 4` bytes),
    /// directly compatible with HTML `<canvas>` `ImageData` and `image::RgbaImage`.
    pub fn render_to_rgba8(
        &mut self,
        layout: &ResolvedLayout,
        width: u16,
        height: u16,
        options: &CpuRenderOptions,
    ) -> Vec<u8> {
        let pixmap = self.render_to_pixmap(layout, width, height, options);
        pixmap.take_rgba8(ImageAlphaType::Alpha)
    }

    fn draw_text_node(
        &mut self,
        ctx: &mut RenderContext,
        node: &ResolvedNode,
        layout: &ResolvedLayout,
        node_opacity: f32,
        current_transform: Affine,
    ) {
        let (resolved_text_opt, resolved_spans, resolved_boxes, _) =
            crate::compiler::text::resolve_active_rich_text(node, layout);
        let Some(ref text) = resolved_text_opt else {
            return;
        };
        if text.is_empty() {
            return;
        }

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
        let text_color_rgba = fnode
            .and_then(|f| f.properties.get("color"))
            .map(|v| match v {
                Value::Color(c) | Value::String(c) => parse_color_rgba8(c),
                _ => Rgba8::from_rgba8(0, 0, 0, 255),
            })
            .unwrap_or(Rgba8::from_rgba8(0, 0, 0, 255));

        let align_str = node.properties.get("align").and_then(|v| v.as_str());
        let indent = node
            .properties
            .get("indent")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let start_at_prop = node.properties.get("start_at").and_then(|v| v.as_str());
        let line_height_prop = fnode
            .filter(|f| f.formulas.has_custom_line_height())
            .and_then(|f| f.properties.get("line_height"))
            .and_then(|v| v.as_f64())
            .filter(|&h| h > 0.0);

        let para_opts =
            crate::compiler::text::ParagraphLayoutOptions::from_node_properties(&node.properties);
        let wrap_width = (node.rect.width > 0.0 && node.formulas.has_constrained_width())
            .then_some(node.rect.width);

        let prep = crate::compiler::text::prepare_rich_text_for_shaping_with_options(
            &mut self.font_cx,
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

        let mut builder = self
            .layout_cx
            .ranged_builder(&mut self.font_cx, text, 1.0, true);
        builder.push_default(StyleProperty::FontSize(font_size));
        builder.push_default(StyleProperty::Brush(text_color_rgba.to_array()));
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
            builder.push_default(StyleProperty::LineHeight(
                parley::style::LineHeight::Absolute(lh as f32),
            ));
        }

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
                    builder.push(
                        StyleProperty::FontWeight(FontWeight::new(wt as f32)),
                        span.range.clone(),
                    );
                }
            }
            if let Some(ref fam) = span.style.font_family {
                if !fam.is_empty() {
                    builder.push(
                        StyleProperty::FontFamily(FontFamily::from(fam.as_str())),
                        span.range.clone(),
                    );
                }
            }
            if span.style.italic {
                builder.push(
                    StyleProperty::FontStyle(FontStyle::Italic),
                    span.range.clone(),
                );
            }
            if let Some(c_str) = color_str {
                let c = parse_color_rgba8(c_str);
                builder.push(StyleProperty::Brush(c.to_array()), span.range.clone());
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

        let m = crate::compiler::text::measure_font_metrics(
            font_size as f64,
            font_weight as f64,
            font_family,
        );
        let first_baseline = layout_text
            .lines()
            .next()
            .map(|l| l.metrics().baseline as f64)
            .unwrap_or(m.baseline);
        let y_offset = match start_at_prop {
            Some(s) if s.eq_ignore_ascii_case("ascender") => -(first_baseline - m.ascent),
            Some(s) if s.eq_ignore_ascii_case("emtop") || s.eq_ignore_ascii_case("em_top") => {
                -(first_baseline - m.em_top)
            }
            Some(s) if s.eq_ignore_ascii_case("capital") => -(first_baseline - m.cap_height),
            Some(s)
                if s.eq_ignore_ascii_case("lineheight")
                    || s.eq_ignore_ascii_case("line_height")
                    || s.eq_ignore_ascii_case("full") =>
            {
                0.0
            }
            _ => -(first_baseline - m.cap_height),
        };

        let text_transform =
            current_transform * Affine::translate((node.rect.x, node.rect.y + y_offset));
        let pushed_opacity = node_opacity < 1.0 - 1e-6;
        if pushed_opacity {
            ctx.set_transform(current_transform);
            ctx.push_opacity_layer(node_opacity);
        }
        ctx.set_transform(text_transform);

        // Draw span background highlights (e.g. \Code bg, focused \Link)
        let span_backgrounds = crate::compiler::text::collect_span_backgrounds(
            layout,
            &resolved_spans,
            &resolved_boxes,
        );
        for sbg in &span_backgrounds {
            if let Some(child_node) = layout.get_node(sbg.node_id) {
                let bg_rgba = parse_color_rgba8(&sbg.bg_color);
                if bg_rgba.a > 0 {
                    ctx.set_paint(rgba8_to_color(bg_rgba));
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
                        let rounded =
                            RoundedRect::from_rect(pad_rect, sbg.radius).to_path(PATH_TOLERANCE);
                        ctx.fill_path(&rounded);
                    }
                }
            }
        }

        // Draw lines & glyphs while capturing per-line manual-justify metadata for selection
        let mut line_justify = Vec::new();
        {
            let all_lines: Vec<_> = layout_text.lines().collect();
            let total_lines = all_lines.len();
            line_justify.reserve(total_lines);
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
                            .find(|s| {
                                !s.range.is_empty()
                                    && s.range.start <= run_range.start
                                    && run_range.end <= s.range.end
                            })
                            .map(|s| s.style.baseline_shift as f32)
                            .unwrap_or(0.0);

                        let font = run.font();
                        let brush_u8 = glyph_run.style().brush;
                        let run_color =
                            Color::from_rgba8(brush_u8[0], brush_u8[1], brush_u8[2], brush_u8[3]);

                        let mut positioned_vec: Vec<(Glyph, f32)> = Vec::with_capacity(glyph_count);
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
                                Glyph {
                                    id: g.id,
                                    x: gx,
                                    y: g.y + y_shift,
                                },
                                eff_adv,
                            ));
                        }

                        ctx.set_paint(run_color);
                        let _ = ctx
                            .glyph_run(&mut self.resources, font)
                            .font_size(run.font_size())
                            .normalized_coords(run.normalized_coords())
                            .fill_glyphs(positioned_vec.iter().map(|(vg, _)| *vg));

                        if glyph_run.style().underline.is_some() {
                            let mut min_gx = f32::MAX;
                            let mut max_gx = f32::MIN;
                            let mut gy = 0.0f32;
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
                                let underline_rect = Rect::new(
                                    min_gx as f64,
                                    ul_top,
                                    max_gx as f64,
                                    ul_top + ul_h,
                                );
                                ctx.fill_rect(&underline_rect);
                            }
                        }
                    }
                }
            }
        }

        let shaped_text = text.to_string();
        let selectable = node
            .properties
            .get("selectable")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        self.shaped_texts.insert(ShapedTextEntry {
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

        if pushed_opacity {
            ctx.pop_layer();
        }
        ctx.set_transform(current_transform);
    }
}

struct ActiveCpuClip {
    clip_id: NodeId,
    parent_transform: Affine,
}

#[inline]
fn rgba8_to_color(c: Rgba8) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

fn parse_color_cpu(s: &str) -> Color {
    rgba8_to_color(parse_color_rgba8(s))
}

fn is_inline_descendant(node: &ResolvedNode, layout: &ResolvedLayout) -> bool {
    let mut curr_parent = node.parent;
    while let Some(pid) = curr_parent {
        if let Some(pnode) = layout.get_node(pid) {
            if pnode.is_inline_box {
                return false;
            }
            if pnode.name == "Text" {
                return true;
            }
            curr_parent = pnode.parent;
        } else {
            return false;
        }
    }
    false
}

fn get_clip_chain(clip_id: Option<NodeId>, layout: &ResolvedLayout) -> Vec<NodeId> {
    let mut chain = Vec::new();
    let mut curr = clip_id;
    let mut visited = HashSet::new();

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

    chain.reverse();
    chain
}

fn draw_drop_shadow(
    ctx: &mut RenderContext,
    node: &ResolvedNode,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    max_radius: f64,
    opacity_mul: f32,
) {
    let Some(Value::Color(sc) | Value::String(sc)) = node.properties.get("shadow_color") else {
        return;
    };
    let mut shadow_color = parse_color_cpu(sc);
    if opacity_mul < 1.0 - 1e-6 {
        shadow_color = shadow_color.multiply_alpha(opacity_mul);
    }
    if shadow_color.components[3] <= 0.0 {
        return;
    }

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

    if blur <= 0.0 && spread == 0.0 && dx == 0.0 && dy == 0.0 {
        return;
    }

    let sx0 = x0 + dx - spread;
    let sy0 = y0 + dy - spread;
    let sx1 = x1 + dx + spread;
    let sy1 = y1 + dy + spread;
    if sx1 <= sx0 || sy1 <= sy0 {
        return;
    }

    let shadow_radius = (max_radius + spread).max(0.0);
    let std_dev = (blur * 0.5).max(0.0);
    let shadow_rect = Rect::new(sx0, sy0, sx1, sy1);

    ctx.set_paint(shadow_color);
    if std_dev > 0.0 {
        ctx.fill_blurred_rounded_rect(&shadow_rect, shadow_radius as f32, std_dev as f32);
    } else if shadow_radius > 0.0 {
        let rrect = RoundedRect::new(sx0, sy0, sx1, sy1, shadow_radius).to_path(PATH_TOLERANCE);
        ctx.fill_path(&rrect);
    } else {
        ctx.fill_rect(&shadow_rect);
    }
}

fn draw_rect_node(
    ctx: &mut RenderContext,
    node: &ResolvedNode,
    node_opacity: f32,
    current_transform: Affine,
) {
    if node.rect.width <= 0.0 || node.rect.height <= 0.0 {
        return;
    }
    ctx.set_transform(current_transform);
    ctx.set_fill_rule(Fill::NonZero);

    let mut color = match node.properties.get("color") {
        Some(Value::Color(c)) | Some(Value::String(c)) => parse_color_cpu(c),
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

    draw_drop_shadow(
        ctx,
        node,
        x0,
        y0,
        x1,
        y1,
        tl.max(tr).max(br).max(bl),
        node_opacity,
    );

    if color.components[3] > 0.0 {
        ctx.set_paint(color);
        if has_radius {
            let path = RoundedRect::new(x0, y0, x1, y1, radii).to_path(PATH_TOLERANCE);
            ctx.fill_path(&path);
        } else {
            ctx.fill_rect(&Rect::new(x0, y0, x1, y1));
        }
    }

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
                Value::Color(c) | Value::String(c) => parse_color_cpu(c),
                _ => Color::BLACK,
            })
            .unwrap_or(Color::BLACK);
        if node_opacity < 1.0 - 1e-6 {
            stroke_color = stroke_color.multiply_alpha(node_opacity);
        }

        ctx.set_paint(stroke_color);
        ctx.set_stroke(Stroke::new(stroke_width));
        if has_radius {
            let path = RoundedRect::new(x0, y0, x1, y1, radii).to_path(PATH_TOLERANCE);
            ctx.stroke_path(&path);
        } else {
            ctx.stroke_rect(&Rect::new(x0, y0, x1, y1));
        }
    }
}

fn draw_line_node(
    ctx: &mut RenderContext,
    node: &ResolvedNode,
    node_opacity: f32,
    current_transform: Affine,
) {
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
    if thickness <= 0.0 {
        return;
    }

    let mut color = match node.properties.get("color") {
        Some(Value::Color(c)) | Some(Value::String(c)) => parse_color_cpu(c),
        _ => Color::BLACK,
    };
    if node_opacity < 1.0 - 1e-6 {
        color = color.multiply_alpha(node_opacity);
    }
    if color.components[3] <= 0.0 {
        return;
    }

    let cap = match node.properties.get("cap") {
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

    ctx.set_transform(current_transform);
    ctx.set_paint(color);
    ctx.set_stroke(Stroke::new(thickness).with_caps(cap));
    let line_path = Line::new((x1, y1), (x2, y2)).to_path(PATH_TOLERANCE);
    ctx.stroke_path(&line_path);
}

fn draw_image_node(
    ctx: &mut RenderContext,
    node: &ResolvedNode,
    layout: &ResolvedLayout,
    node_opacity: f32,
    current_transform: Affine,
) {
    if node.rect.width <= 0.0 || node.rect.height <= 0.0 {
        return;
    }
    let Some(src_path) = node.properties.get("src").and_then(|v| v.as_str()) else {
        return;
    };
    if src_path.is_empty() {
        return;
    }
    let Ok(asset) = lookup_loaded_image(src_path, Some(&layout.image_assets)) else {
        return;
    };

    ctx.set_transform(current_transform);

    let x0 = node.rect.x;
    let y0 = node.rect.y;
    let x1 = x0 + node.rect.width;
    let y1 = y0 + node.rect.height;

    let (tl, tr, br, bl) = extract_corner_radii(&node.properties);
    let has_radius = tl > 0.0 || tr > 0.0 || br > 0.0 || bl > 0.0;
    let radii = RoundedRectRadii::new(tl, tr, br, bl);

    draw_drop_shadow(
        ctx,
        node,
        x0,
        y0,
        x1,
        y1,
        tl.max(tr).max(br).max(bl),
        node_opacity,
    );

    let is_svg = matches!(asset.decoded, DecodedImageData::Svg { .. });
    let needs_clip = has_radius || is_svg;
    let needs_opacity = node_opacity < 1.0 - 1e-6;

    if needs_clip || needs_opacity {
        let clip_path = if needs_clip {
            Some(if has_radius {
                RoundedRect::new(x0, y0, x1, y1, radii).to_path(PATH_TOLERANCE)
            } else {
                Rect::new(x0, y0, x1, y1).to_path(PATH_TOLERANCE)
            })
        } else {
            None
        };
        ctx.push_layer(
            clip_path.as_ref(),
            None,
            needs_opacity.then_some(node_opacity),
            None,
            None,
        );
    }

    match &asset.decoded {
        DecodedImageData::Raster {
            width,
            height,
            rgba8,
            ..
        } => {
            if *width > 0 && *height > 0 {
                if let (Ok(pw), Ok(ph)) = (u16::try_from(*width), u16::try_from(*height)) {
                    let img_pixmap = Pixmap::from_parts(
                        rgba8.as_ref().clone(),
                        pw,
                        ph,
                        PixelMetadata {
                            alpha_type: ImageAlphaType::Alpha,
                            may_have_transparency: true,
                        },
                    );
                    let sx = node.rect.width / (*width as f64);
                    let sy = node.rect.height / (*height as f64);
                    let img_transform = current_transform
                        * Affine::translate((x0, y0))
                        * Affine::scale_non_uniform(sx, sy);
                    ctx.set_transform(img_transform);
                    let brush = ImageBrush {
                        image: ImageSource::Pixmap(Arc::new(img_pixmap)),
                        sampler: Default::default(),
                    };
                    ctx.set_paint(PaintType::Image(brush));
                    ctx.fill_rect(&Rect::new(0.0, 0.0, *width as f64, *height as f64));
                    ctx.set_transform(current_transform);
                }
            }
        }
        DecodedImageData::Svg { tree, .. } => {
            let tree_size = tree.size();
            let tw = tree_size.width() as f64;
            let th = tree_size.height() as f64;
            if tw > 0.0 && th > 0.0 {
                let sx = node.rect.width / tw;
                let sy = node.rect.height / th;
                let svg_transform = current_transform
                    * Affine::translate((x0, y0))
                    * Affine::scale_non_uniform(sx, sy);
                render_usvg_group_cpu(ctx, tree.root(), svg_transform);
                ctx.set_transform(current_transform);
            }
        }
    }

    if needs_clip || needs_opacity {
        ctx.pop_layer();
    }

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
                Value::Color(c) | Value::String(c) => parse_color_cpu(c),
                _ => Color::BLACK,
            })
            .unwrap_or(Color::BLACK);
        if node_opacity < 1.0 - 1e-6 {
            stroke_color = stroke_color.multiply_alpha(node_opacity);
        }
        ctx.set_transform(current_transform);
        ctx.set_paint(stroke_color);
        ctx.set_stroke(Stroke::new(stroke_width));
        if has_radius {
            let path = RoundedRect::new(x0, y0, x1, y1, radii).to_path(PATH_TOLERANCE);
            ctx.stroke_path(&path);
        } else {
            ctx.stroke_rect(&Rect::new(x0, y0, x1, y1));
        }
    }
}

fn usvg_transform_to_affine(t: usvg::Transform) -> Affine {
    Affine::new([
        t.sx as f64,
        t.ky as f64,
        t.kx as f64,
        t.sy as f64,
        t.tx as f64,
        t.ty as f64,
    ])
}

fn usvg_path_to_bezpath(path: &usvg::tiny_skia_path::Path) -> BezPath {
    let mut bez = BezPath::new();
    for seg in path.segments() {
        match seg {
            usvg::tiny_skia_path::PathSegment::MoveTo(p) => bez.move_to((p.x as f64, p.y as f64)),
            usvg::tiny_skia_path::PathSegment::LineTo(p) => bez.line_to((p.x as f64, p.y as f64)),
            usvg::tiny_skia_path::PathSegment::QuadTo(p1, p2) => {
                bez.quad_to((p1.x as f64, p1.y as f64), (p2.x as f64, p2.y as f64));
            }
            usvg::tiny_skia_path::PathSegment::CubicTo(p1, p2, p3) => {
                bez.curve_to(
                    (p1.x as f64, p1.y as f64),
                    (p2.x as f64, p2.y as f64),
                    (p3.x as f64, p3.y as f64),
                );
            }
            usvg::tiny_skia_path::PathSegment::Close => bez.close_path(),
        }
    }
    bez
}

fn usvg_blend_to_peniko(bm: usvg::BlendMode) -> BlendMode {
    let mix = match bm {
        usvg::BlendMode::Normal => Mix::Normal,
        usvg::BlendMode::Multiply => Mix::Multiply,
        usvg::BlendMode::Screen => Mix::Screen,
        usvg::BlendMode::Overlay => Mix::Overlay,
        usvg::BlendMode::Darken => Mix::Darken,
        usvg::BlendMode::Lighten => Mix::Lighten,
        usvg::BlendMode::ColorDodge => Mix::ColorDodge,
        usvg::BlendMode::ColorBurn => Mix::ColorBurn,
        usvg::BlendMode::HardLight => Mix::HardLight,
        usvg::BlendMode::SoftLight => Mix::SoftLight,
        usvg::BlendMode::Difference => Mix::Difference,
        usvg::BlendMode::Exclusion => Mix::Exclusion,
        usvg::BlendMode::Hue => Mix::Hue,
        usvg::BlendMode::Saturation => Mix::Saturation,
        usvg::BlendMode::Color => Mix::Color,
        usvg::BlendMode::Luminosity => Mix::Luminosity,
    };
    BlendMode::from(mix)
}

fn usvg_spread_to_extend(sm: usvg::SpreadMethod) -> Extend {
    match sm {
        usvg::SpreadMethod::Pad => Extend::Pad,
        usvg::SpreadMethod::Reflect => Extend::Reflect,
        usvg::SpreadMethod::Repeat => Extend::Repeat,
    }
}

fn usvg_stops_to_peniko(stops: &[usvg::Stop], opacity_mul: f32) -> Vec<ColorStop> {
    stops
        .iter()
        .map(|s| {
            let c = s.color();
            let a = (s.opacity().get() * opacity_mul).clamp(0.0, 1.0);
            let alpha_u8 = (a * 255.0).round() as u8;
            ColorStop::from((
                s.offset().get(),
                Color::from_rgba8(c.red, c.green, c.blue, alpha_u8),
            ))
        })
        .collect()
}

fn usvg_paint_to_cpu(paint: &usvg::Paint, opacity: f32) -> Option<(PaintType, Option<Affine>)> {
    match paint {
        usvg::Paint::Color(c) => {
            let alpha_u8 = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
            Some((
                PaintType::Solid(Color::from_rgba8(c.red, c.green, c.blue, alpha_u8)),
                None,
            ))
        }
        usvg::Paint::LinearGradient(lg) => {
            let stops = usvg_stops_to_peniko(lg.stops(), opacity);
            let grad = Gradient::new_linear(
                Point::new(lg.x1() as f64, lg.y1() as f64),
                Point::new(lg.x2() as f64, lg.y2() as f64),
            )
            .with_extend(usvg_spread_to_extend(lg.spread_method()))
            .with_stops(stops.as_slice());
            Some((
                PaintType::Gradient(grad),
                Some(usvg_transform_to_affine(lg.transform())),
            ))
        }
        usvg::Paint::RadialGradient(rg) => {
            let stops = usvg_stops_to_peniko(rg.stops(), opacity);
            let grad = Gradient::new_two_point_radial(
                Point::new(rg.fx() as f64, rg.fy() as f64),
                0.0,
                Point::new(rg.cx() as f64, rg.cy() as f64),
                rg.r().get(),
            )
            .with_extend(usvg_spread_to_extend(rg.spread_method()))
            .with_stops(stops.as_slice());
            Some((
                PaintType::Gradient(grad),
                Some(usvg_transform_to_affine(rg.transform())),
            ))
        }
        usvg::Paint::Pattern(_) => None,
    }
}

fn render_usvg_group_cpu(ctx: &mut RenderContext, group: &usvg::Group, parent_transform: Affine) {
    let local = usvg_transform_to_affine(group.transform());
    let group_transform = parent_transform * local;

    let opacity = group.opacity().get();
    let blend = usvg_blend_to_peniko(group.blend_mode());
    let has_clip = group.clip_path().is_some();
    let needs_layer = opacity < 1.0 - 1e-6 || group.blend_mode() != usvg::BlendMode::Normal || has_clip;

    let mut pushed_clip = false;
    if has_clip {
        if let Some(cp) = group.clip_path() {
            let mut combined = BezPath::new();
            collect_clip_paths(cp.root(), usvg_transform_to_affine(cp.transform()), &mut combined);
            if !combined.elements().is_empty() {
                ctx.set_transform(group_transform);
                ctx.push_layer(
                    Some(&combined),
                    (group.blend_mode() != usvg::BlendMode::Normal).then_some(blend),
                    (opacity < 1.0 - 1e-6).then_some(opacity),
                    None,
                    None,
                );
                pushed_clip = true;
            }
        }
    }
    if needs_layer && !pushed_clip {
        ctx.set_transform(group_transform);
        ctx.push_layer(
            None,
            (group.blend_mode() != usvg::BlendMode::Normal).then_some(blend),
            (opacity < 1.0 - 1e-6).then_some(opacity),
            None,
            None,
        );
        pushed_clip = true;
    }

    for child in group.children() {
        match child {
            usvg::Node::Group(sub) => render_usvg_group_cpu(ctx, sub, group_transform),
            usvg::Node::Path(path) => {
                if !path.is_visible() {
                    continue;
                }
                let bez = usvg_path_to_bezpath(path.data());
                ctx.set_transform(group_transform);

                let do_fill = |ctx: &mut RenderContext| {
                    if let Some(fill) = path.fill() {
                        if let Some((paint, paint_tx)) =
                            usvg_paint_to_cpu(fill.paint(), fill.opacity().get())
                        {
                            let rule = match fill.rule() {
                                usvg::FillRule::NonZero => Fill::NonZero,
                                usvg::FillRule::EvenOdd => Fill::EvenOdd,
                            };
                            ctx.set_fill_rule(rule);
                            ctx.set_paint(paint);
                            ctx.set_paint_transform(paint_tx.unwrap_or(Affine::IDENTITY));
                            ctx.fill_path(&bez);
                            ctx.reset_paint_transform();
                        }
                    }
                };
                let do_stroke = |ctx: &mut RenderContext| {
                    if let Some(stroke) = path.stroke() {
                        if let Some((paint, paint_tx)) =
                            usvg_paint_to_cpu(stroke.paint(), stroke.opacity().get())
                        {
                            let cap = match stroke.linecap() {
                                usvg::LineCap::Butt => Cap::Butt,
                                usvg::LineCap::Round => Cap::Round,
                                usvg::LineCap::Square => Cap::Square,
                            };
                            let join = match stroke.linejoin() {
                                usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => Join::Miter,
                                usvg::LineJoin::Round => Join::Round,
                                usvg::LineJoin::Bevel => Join::Bevel,
                            };
                            let mut kurbo_stroke = Stroke::new(stroke.width().get() as f64)
                                .with_caps(cap)
                                .with_join(join)
                                .with_miter_limit(stroke.miterlimit().get() as f64);
                            if let Some(dashes) = stroke.dasharray() {
                                let d: Dashes = dashes.iter().map(|&v| v as f64).collect();
                                kurbo_stroke =
                                    kurbo_stroke.with_dashes(stroke.dashoffset() as f64, d);
                            }
                            ctx.set_stroke(kurbo_stroke);
                            ctx.set_paint(paint);
                            ctx.set_paint_transform(paint_tx.unwrap_or(Affine::IDENTITY));
                            ctx.stroke_path(&bez);
                            ctx.reset_paint_transform();
                        }
                    }
                };

                match path.paint_order() {
                    usvg::PaintOrder::FillAndStroke => {
                        do_fill(ctx);
                        do_stroke(ctx);
                    }
                    usvg::PaintOrder::StrokeAndFill => {
                        do_stroke(ctx);
                        do_fill(ctx);
                    }
                }
            }
            usvg::Node::Text(text) => {
                render_usvg_group_cpu(ctx, text.flattened(), group_transform);
            }
            usvg::Node::Image(_) => {}
        }
    }

    if pushed_clip {
        ctx.pop_layer();
    }
}

fn collect_clip_paths(group: &usvg::Group, tx: Affine, out: &mut BezPath) {
    let next_tx = tx * usvg_transform_to_affine(group.transform());
    for child in group.children() {
        match child {
            usvg::Node::Group(sub) => collect_clip_paths(sub, next_tx, out),
            usvg::Node::Path(p) => {
                let mut bez = usvg_path_to_bezpath(p.data());
                bez.apply_affine(next_tx);
                out.extend(bez.elements().iter().copied());
            }
            usvg::Node::Text(t) => collect_clip_paths(t.flattened(), next_tx, out),
            usvg::Node::Image(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::CompiledDocument;
    use crate::parser::parse_document;

    #[test]
    fn test_cpu_renderer_draws_rect_and_text() {
        let src = r#"
            \Rect(x: 10px, y: 10px, width: 120px, height: 60px, color: #2563eb, radius: 8px)
            \Text(x: 24px, y: 28px, font: \Font(size: 18px, color: #ffffff)) { Hello CPU }
        "#;
        let doc = parse_document(src).expect("parse");
        let compiled = CompiledDocument::compile_with_window(&doc, 200.0, 100.0).expect("compile");

        let mut renderer = CpuRenderer::new();
        let rgba = renderer.render_to_rgba8(
            compiled.layout(),
            200,
            100,
            &CpuRenderOptions::default(),
        );
        assert_eq!(rgba.len(), 200 * 100 * 4);

        // Background at (2, 2) should be white
        let bg_idx = (2 * 200 + 2) * 4;
        assert_eq!(&rgba[bg_idx..bg_idx + 4], &[255, 255, 255, 255]);

        // Inside blue rect at (15, 15) should be #2563eb
        let rect_idx = (15 * 200 + 15) * 4;
        assert_eq!(rgba[rect_idx], 0x25);
        assert_eq!(rgba[rect_idx + 1], 0x63);
        assert_eq!(rgba[rect_idx + 2], 0xeb);
        assert_eq!(rgba[rect_idx + 3], 0xff);
    }
}
