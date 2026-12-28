use std::collections::{HashMap, HashSet};
use std::ops::Range;

use parley::editing::{Cursor, Selection};
use parley::layout::{Affinity, BreakReason, PositionedLayoutItem};
use serde::Serialize;

use crate::compiler::expanded::NodeId;
use crate::compiler::layout::{Rect, ResolvedLayout};
use crate::compiler::text::PreparedRichText;
use crate::interaction::Point;

/// A logical-pixel rectangle representing a visual selection highlight or caret,
/// expressed in document coordinates (already offset by active `\Clip` scrolls and
/// intersected against enclosing `\Clip` bounds).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct SelectionRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl SelectionRect {
    #[inline]
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Returns the intersection of `self` with `bounds`, or `None` if empty.
    #[inline]
    pub fn intersect(self, bounds: Rect) -> Option<Self> {
        let x0 = self.x.max(bounds.x);
        let y0 = self.y.max(bounds.y);
        let x1 = (self.x + self.width).min(bounds.x + bounds.width);
        let y1 = (self.y + self.height).min(bounds.y + bounds.height);
        let w = x1 - x0;
        let h = y1 - y0;
        if w > 0.0 && h > 0.0 {
            Some(Self::new(x0, y0, w, h))
        } else {
            None
        }
    }

    /// Translates the rectangle by `(dx, dy)` (e.g. subtracting viewport `(scroll_x, scroll_y)`).
    #[inline]
    pub fn translate(self, dx: f64, dy: f64) -> Self {
        Self::new(self.x + dx, self.y + dy, self.width, self.height)
    }
}

/// Result of hit-testing a document-space point against selectable shaped `\Text` nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextHit {
    pub node_id: NodeId,
    pub cursor: Cursor,
}

/// Retained Parley layout and coordinate metadata for a single rendered `\Text` primitive.
///
/// Populated during painting (e.g. `CpuRenderer` or Vello `TextSceneCache`) so hit-testing,
/// selection highlight rectangles, carets, and clipboard extraction reuse the exact shaped
/// layout without re-shaping on mouse move.
pub struct ShapedTextEntry {
    pub node_id: NodeId,
    pub layout: parley::Layout<[u8; 4]>,
    /// Exact UTF-8 string passed into Parley's `LayoutBuilder::build`.
    pub shaped_text: String,
    /// Optional `PreparedRichText` mapping shaped byte indices back to clean copyable text
    /// (preserving original case for synthetic small-caps and tracking Knuth–Plass line breaks).
    pub prepared: Option<PreparedRichText>,
    /// Static document-space bounding box of the `\Text` node.
    pub rect: Rect,
    /// Vertical rendering offset applied for `start_at` (`capital`, `ascender`, `em_top`, etc.).
    pub y_offset: f64,
    /// Enclosing `\Clip` container node, if any.
    pub clip: Option<NodeId>,
    /// Per-line `(extra_px_per_space, space_limit)` from `compute_manual_justify_line_spaces`,
    /// keeping hit-testing and highlight rectangles pixel-accurate on Knuth–Plass justified lines.
    pub line_justify: Vec<(f32, usize)>,
    /// Whether this text node participates in user text selection.
    pub selectable: bool,
}

impl ShapedTextEntry {
    /// Converts a document-space point into local Parley layout coordinates `(local_x, local_y)`
    /// for this text node, accounting for enclosing `\Clip` scroll offsets and `y_offset`.
    #[inline]
    pub fn doc_point_to_local(&self, doc_point: Point, layout: &ResolvedLayout) -> (f64, f64) {
        let (clip_sx, clip_sy) = layout.clip_scroll_offset(self.clip);
        let static_x = doc_point.x + clip_sx;
        let static_y = doc_point.y + clip_sy;
        (static_x - self.rect.x, static_y - (self.rect.y + self.y_offset))
    }

    /// Maps a local Parley coordinate `(local_x, local_y)` to a `Cursor`, accounting for any
    /// manual Knuth–Plass space justification on the hit line.
    pub fn hit_test_local(&self, local_x: f64, local_y: f64) -> Cursor {
        let unstretched_x = self.unstretch_x_for_line(local_x, local_y);
        Cursor::from_point(&self.layout, unstretched_x as f32, local_y as f32)
    }

    /// Creates a collapsed `Selection` at local coordinates `(local_x, local_y)`.
    pub fn selection_from_point_local(&self, local_x: f64, local_y: f64) -> Selection {
        self.hit_test_local(local_x, local_y).into()
    }

    /// Creates a word-granularity `Selection` at local coordinates `(local_x, local_y)`.
    pub fn word_selection_from_point_local(&self, local_x: f64, local_y: f64) -> Selection {
        let unstretched_x = self.unstretch_x_for_line(local_x, local_y);
        Selection::word_from_point(&self.layout, unstretched_x as f32, local_y as f32)
    }

    /// Creates a visual-line-granularity `Selection` at local coordinates `(local_x, local_y)`.
    pub fn line_selection_from_point_local(&self, local_x: f64, local_y: f64) -> Selection {
        let unstretched_x = self.unstretch_x_for_line(local_x, local_y);
        Selection::line_from_point(&self.layout, unstretched_x as f32, local_y as f32)
    }

    /// Extends an existing `Selection` to local coordinates `(local_x, local_y)` while preserving
    /// its initial granularity (cluster, word, or line).
    pub fn extend_selection_to_point_local(
        &self,
        selection: Selection,
        local_x: f64,
        local_y: f64,
    ) -> Selection {
        let unstretched_x = self.unstretch_x_for_line(local_x, local_y);
        selection.extend_to_point(&self.layout, unstretched_x as f32, local_y as f32)
    }

    /// Computes a full-node selection covering the entire shaped text.
    pub fn select_all(&self) -> Selection {
        let start = Cursor::from_byte_index(&self.layout, 0, Affinity::Downstream);
        let end = Cursor::from_byte_index(&self.layout, self.shaped_text.len(), Affinity::Upstream);
        Selection::new(start, end)
    }

    /// Computes the caret rectangle for `cursor` in document coordinates (clipped to `\Clip`).
    pub fn caret_rect(
        &self,
        cursor: Cursor,
        caret_width: f64,
        layout: &ResolvedLayout,
    ) -> Option<SelectionRect> {
        let bbox = cursor.geometry(&self.layout, caret_width as f32);
        let mut x0 = bbox.x0;
        let line_idx = cursor_line_index(&self.layout, cursor);
        if let Some(li) = line_idx {
            if let Some(&(extra, limit)) = self.line_justify.get(li) {
                if extra.abs() > 1e-4 && limit > 0 {
                    x0 = self.stretched_x_for_byte_on_line(li, cursor.index(), extra, limit);
                }
            }
        }
        let local_rect = SelectionRect::new(
            x0,
            bbox.y0,
            (bbox.x1 - bbox.x0).max(caret_width),
            (bbox.y1 - bbox.y0).max(1.0),
        );
        self.local_rect_to_clipped_doc(local_rect, layout)
    }

    /// Computes tight per-line selection highlight rectangles in document coordinates,
    /// accurately accounting for Knuth–Plass manual justification and intersecting against
    /// every enclosing `\Clip` container.
    pub fn selection_rects(
        &self,
        selection: Selection,
        layout: &ResolvedLayout,
    ) -> Vec<SelectionRect> {
        if selection.is_collapsed() {
            return Vec::new();
        }
        let range = selection.text_range();
        if range.is_empty() {
            return Vec::new();
        }

        let has_manual_justify = self
            .line_justify
            .iter()
            .any(|&(extra, limit)| extra.abs() > 1e-4 && limit > 0);

        let mut out = Vec::new();
        if !has_manual_justify {
            selection.geometry_with(&self.layout, |bbox, _line_idx| {
                let local = SelectionRect::new(
                    bbox.x0,
                    bbox.y0,
                    (bbox.x1 - bbox.x0).max(0.0),
                    (bbox.y1 - bbox.y0).max(0.0),
                );
                if let Some(doc_rect) = self.local_rect_to_clipped_doc(local, layout) {
                    out.push(doc_rect);
                }
            });
            return out;
        }

        // Manual-justify-aware geometry pass: delegates normal lines and computes exact stretched
        // cluster spans on manually-justified Knuth–Plass lines.
        const NEWLINE_WHITESPACE_WIDTH_RATIO: f64 = 0.25;
        let line_count = self.layout.len();
        let mut last_selected_line = None;
        for line_ix in 0..line_count {
            if let Some(line) = self.layout.get(line_ix) {
                let lr = line.text_range();
                if lr.start < range.end && lr.end > range.start {
                    last_selected_line = Some(line_ix);
                }
            }
        }

        for line_ix in 0..line_count {
            let Some(line) = self.layout.get(line_ix) else {
                continue;
            };
            let lr = line.text_range();
            if lr.end <= range.start || lr.start >= range.end {
                continue;
            }
            let (extra_px, space_limit) = self
                .line_justify
                .get(line_ix)
                .copied()
                .unwrap_or((0.0, 0));

            let metrics = line.metrics();
            let line_min = metrics.block_min_coord as f64;
            let line_max = metrics.block_max_coord as f64;
            let newline_ws = if line.break_reason() == BreakReason::Explicit {
                (metrics.ascent as f64 + metrics.descent as f64) * NEWLINE_WHITESPACE_WIDTH_RATIO
            } else {
                0.0
            };

            let mut start_x = metrics.offset as f64 + metrics.inline_min_coord as f64;
            let mut cur_x = start_x;
            let mut box_advance = 0.0;
            let mut have_seen_any_runs = false;
            let mut spaces_applied = 0usize;
            let mut cluster_count = 0usize;
            let mut seen_runs: HashSet<usize> = HashSet::new();

            for item in line.items() {
                match item {
                    PositionedLayoutItem::GlyphRun(glyph_run) => {
                        let run = glyph_run.run();
                        if !seen_runs.insert(run.index()) {
                            continue;
                        }
                        have_seen_any_runs = true;
                        for cluster in run.visual_clusters() {
                            let cr = cluster.text_range();
                            let is_space = spaces_applied < space_limit
                                && extra_px.abs() > 1e-4
                                && self.shaped_text.get(cr.clone()).is_some_and(|s| {
                                    !s.is_empty()
                                        && s.chars().all(|ch| ch == ' ' || ch == '\u{00A0}')
                                });
                            let extra = if is_space {
                                spaces_applied += 1;
                                extra_px as f64
                            } else {
                                0.0
                            };
                            let advance = cluster.advance() as f64 + extra + box_advance;
                            box_advance = 0.0;

                            if range.contains(&cr.start) {
                                cluster_count += 1;
                                cur_x += advance;
                            } else {
                                if cur_x > start_x {
                                    let local = SelectionRect::new(
                                        start_x,
                                        line_min,
                                        cur_x - start_x,
                                        line_max - line_min,
                                    );
                                    if let Some(doc_rect) =
                                        self.local_rect_to_clipped_doc(local, layout)
                                    {
                                        out.push(doc_rect);
                                    }
                                }
                                cur_x += advance;
                                start_x = cur_x;
                            }
                        }
                    }
                    PositionedLayoutItem::InlineBox(inline_box) => {
                        box_advance += inline_box.width as f64;
                        if !have_seen_any_runs {
                            cur_x += box_advance;
                            box_advance = 0.0;
                            start_x = cur_x;
                        }
                    }
                }
            }

            let mut end_x = cur_x;
            let is_last_line = last_selected_line == Some(line_ix);
            if !is_last_line || (cluster_count != 0 && metrics.advance == 0.0) {
                end_x += newline_ws;
            }
            if end_x > start_x {
                let local = SelectionRect::new(
                    start_x,
                    line_min,
                    end_x - start_x,
                    line_max - line_min,
                );
                if let Some(doc_rect) = self.local_rect_to_clipped_doc(local, layout) {
                    out.push(doc_rect);
                }
            }
        }

        out
    }

    /// Extracts the clean UTF-8 substring covered by `selection`.
    ///
    /// Uses `PreparedRichText::map_shaped_to_pdf_range` when available so synthetic small-caps
    /// preserve their original casing and Knuth–Plass materialized soft-wrap line breaks are
    /// normalized cleanly for clipboard copy.
    pub fn selected_text(&self, selection: Selection) -> String {
        if selection.is_collapsed() {
            return String::new();
        }
        let raw_range = selection.text_range();
        if raw_range.is_empty() {
            return String::new();
        }
        let clamped_shaped = clamp_char_range(&self.shaped_text, raw_range);
        if clamped_shaped.is_empty() {
            return String::new();
        }

        if let Some(ref prep) = self.prepared {
            let mapped = prep.map_shaped_to_pdf_range(clamped_shaped);
            let clamped = clamp_char_range(&prep.pdf_text, mapped);
            let slice = &prep.pdf_text[clamped];
            if prep.has_explicit_breaks {
                return normalize_knuth_plass_copy_text(slice);
            }
            return slice.to_string();
        }

        self.shaped_text[clamped_shaped].to_string()
    }

    /// Maps a stretched click `local_x` on a manually-justified line back into Parley's
    /// unstretched coordinate space so `Cursor::from_point` / `Selection::word_from_point`
    /// land on the exact visually rendered cluster.
    fn unstretch_x_for_line(&self, local_x: f64, local_y: f64) -> f64 {
        let Some(line_ix) = self.find_line_at_y(local_y) else {
            return local_x;
        };
        let Some(&(extra_px, space_limit)) = self.line_justify.get(line_ix) else {
            return local_x;
        };
        if extra_px.abs() <= 1e-4 || space_limit == 0 {
            return local_x;
        }
        let Some(line) = self.layout.get(line_ix) else {
            return local_x;
        };

        let metrics = line.metrics();
        let line_start_x = metrics.offset as f64 + metrics.inline_min_coord as f64;
        if local_x <= line_start_x {
            return local_x;
        }

        let mut vis_x = line_start_x;
        let mut raw_x = line_start_x;
        let mut spaces_applied = 0usize;
        let mut box_advance = 0.0;
        let mut seen_runs: HashSet<usize> = HashSet::new();

        for item in line.items() {
            match item {
                PositionedLayoutItem::GlyphRun(glyph_run) => {
                    let run = glyph_run.run();
                    if !seen_runs.insert(run.index()) {
                        continue;
                    }
                    for cluster in run.visual_clusters() {
                        let cr = cluster.text_range();
                        let is_space = spaces_applied < space_limit
                            && self.shaped_text.get(cr.clone()).is_some_and(|s| {
                                !s.is_empty() && s.chars().all(|ch| ch == ' ' || ch == '\u{00A0}')
                            });
                        let extra = if is_space {
                            spaces_applied += 1;
                            extra_px as f64
                        } else {
                            0.0
                        };
                        let raw_adv = cluster.advance() as f64 + box_advance;
                        let vis_adv = raw_adv + extra;
                        box_advance = 0.0;

                        if local_x <= vis_x + vis_adv {
                            let frac = if vis_adv > 1e-6 {
                                ((local_x - vis_x) / vis_adv).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            return raw_x + frac * raw_adv;
                        }
                        vis_x += vis_adv;
                        raw_x += raw_adv;
                    }
                }
                PositionedLayoutItem::InlineBox(ib) => {
                    box_advance += ib.width as f64;
                }
            }
        }

        raw_x + (local_x - vis_x)
    }

    fn stretched_x_for_byte_on_line(
        &self,
        line_ix: usize,
        byte_index: usize,
        extra_px: f32,
        space_limit: usize,
    ) -> f64 {
        let Some(line) = self.layout.get(line_ix) else {
            return 0.0;
        };
        let metrics = line.metrics();
        let mut vis_x = metrics.offset as f64 + metrics.inline_min_coord as f64;
        let mut spaces_applied = 0usize;
        let mut box_advance = 0.0;
        let mut seen_runs: HashSet<usize> = HashSet::new();

        for item in line.items() {
            match item {
                PositionedLayoutItem::GlyphRun(glyph_run) => {
                    let run = glyph_run.run();
                    if !seen_runs.insert(run.index()) {
                        continue;
                    }
                    for cluster in run.visual_clusters() {
                        let cr = cluster.text_range();
                        if byte_index <= cr.start {
                            return vis_x;
                        }
                        let is_space = spaces_applied < space_limit
                            && self.shaped_text.get(cr.clone()).is_some_and(|s| {
                                !s.is_empty() && s.chars().all(|ch| ch == ' ' || ch == '\u{00A0}')
                            });
                        let extra = if is_space {
                            spaces_applied += 1;
                            extra_px as f64
                        } else {
                            0.0
                        };
                        vis_x += cluster.advance() as f64 + extra + box_advance;
                        box_advance = 0.0;
                        if byte_index <= cr.end {
                            return vis_x;
                        }
                    }
                }
                PositionedLayoutItem::InlineBox(ib) => {
                    box_advance += ib.width as f64;
                }
            }
        }
        vis_x
    }

    fn find_line_at_y(&self, local_y: f64) -> Option<usize> {
        let count = self.layout.len();
        if count == 0 {
            return None;
        }
        for ix in 0..count {
            if let Some(line) = self.layout.get(ix) {
                let m = line.metrics();
                if (local_y as f32) <= m.block_max_coord {
                    return Some(ix);
                }
            }
        }
        Some(count - 1)
    }

    fn local_rect_to_clipped_doc(
        &self,
        local: SelectionRect,
        layout: &ResolvedLayout,
    ) -> Option<SelectionRect> {
        if local.width <= 0.0 || local.height <= 0.0 {
            return None;
        }
        let (clip_sx, clip_sy) = layout.clip_scroll_offset(self.clip);
        let mut rect = SelectionRect::new(
            local.x + self.rect.x - clip_sx,
            local.y + self.rect.y + self.y_offset - clip_sy,
            local.width,
            local.height,
        );

        // Intersect against every enclosing \Clip box in root-to-leaf order
        let chain = clip_chain_root_to_leaf(self.clip, layout);
        let mut parent_sx = 0.0;
        let mut parent_sy = 0.0;
        for clip_id in chain {
            if let Some(box_id) = layout.get_value(clip_id, "box").and_then(|v| v.as_node()) {
                if !box_id.is_window() {
                    let get_box = |port: &str| {
                        layout
                            .get_value(box_id, port)
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0)
                    };
                    let clip_bounds = Rect::new(
                        get_box("x") - parent_sx,
                        get_box("y") - parent_sy,
                        get_box("width"),
                        get_box("height"),
                    );
                    rect = rect.intersect(clip_bounds)?;
                }
            }
            parent_sx += layout
                .get_value(clip_id, "scroll_x")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            parent_sy += layout
                .get_value(clip_id, "scroll_y")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
        }

        Some(rect)
    }
}

/// Renderer-neutral store of shaped Parley layouts captured during the most recent render pass.
#[derive(Default)]
pub struct ShapedTextCache {
    entries: HashMap<NodeId, ShapedTextEntry>,
    /// Render order (painter's order) of active text nodes in the current layout.
    order: Vec<NodeId>,
}

impl ShapedTextCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    pub fn insert(&mut self, entry: ShapedTextEntry) {
        let id = entry.node_id;
        if !self.entries.contains_key(&id) {
            self.order.push(id);
        }
        self.entries.insert(id, entry);
    }

    pub fn get(&self, id: NodeId) -> Option<&ShapedTextEntry> {
        self.entries.get(&id)
    }

    pub fn node_order(&self) -> &[NodeId] {
        &self.order
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Hit-tests `doc_point` in reverse painter's order against all selectable cached `\Text`
    /// nodes, strictly respecting enclosing `\Clip` boundaries and scroll offsets.
    pub fn hit_test_text(&self, doc_point: Point, layout: &ResolvedLayout) -> Option<TextHit> {
        for &node_id in self.order.iter().rev() {
            let Some(entry) = self.entries.get(&node_id) else {
                continue;
            };
            if !entry.selectable {
                continue;
            }
            if !layout.clip_chain_contains(entry.clip, doc_point) {
                continue;
            }
            let (clip_sx, clip_sy) = layout.clip_scroll_offset(entry.clip);
            let static_pt = Point::new(doc_point.x + clip_sx, doc_point.y + clip_sy);

            // Check against the visual line box bounds (which may extend slightly beyond trimmed
            // `start_at`/`end_at` box edges for ascenders/descenders).
            let visual_top = entry.rect.y + entry.y_offset;
            let visual_bottom = visual_top + (entry.layout.height() as f64);
            let min_y = entry.rect.y.min(visual_top);
            let max_y = (entry.rect.y + entry.rect.height).max(visual_bottom);
            let visual_width = entry.rect.width.max(entry.layout.width() as f64);

            if static_pt.x < entry.rect.x
                || static_pt.x > entry.rect.x + visual_width
                || static_pt.y < min_y
                || static_pt.y > max_y
            {
                continue;
            }

            let local_x = static_pt.x - entry.rect.x;
            let local_y = static_pt.y - visual_top;
            let cursor = entry.hit_test_local(local_x, local_y);
            return Some(TextHit { node_id, cursor });
        }
        None
    }

    /// Computes clipped document-space highlight rectangles for a single-node `Selection`.
    pub fn selection_rects_for_node(
        &self,
        node_id: NodeId,
        selection: Selection,
        layout: &ResolvedLayout,
    ) -> Vec<SelectionRect> {
        self.entries
            .get(&node_id)
            .map(|entry| entry.selection_rects(selection, layout))
            .unwrap_or_default()
    }

    /// Extracts the clean selected UTF-8 text for a single-node `Selection`.
    pub fn selected_text_for_node(&self, node_id: NodeId, selection: Selection) -> String {
        self.entries
            .get(&node_id)
            .map(|entry| entry.selected_text(selection))
            .unwrap_or_default()
    }
}

fn clip_chain_root_to_leaf(clip_id: Option<NodeId>, layout: &ResolvedLayout) -> Vec<NodeId> {
    let mut chain = Vec::new();
    let mut curr = clip_id;
    let mut visited = HashSet::new();
    let mut depth = 0;

    while let Some(id) = curr {
        if id.is_window() || depth >= 64 || !visited.insert(id) {
            break;
        }
        depth += 1;
        chain.push(id);
        curr = layout
            .get_value(id, "up")
            .and_then(|v| v.as_node())
            .filter(|up_id| !up_id.is_window());
    }
    chain.reverse();
    chain
}

fn cursor_line_index<B: parley::style::Brush>(
    layout: &parley::Layout<B>,
    cursor: Cursor,
) -> Option<usize> {
    let byte = cursor.index();
    let count = layout.len();
    for ix in 0..count {
        if let Some(line) = layout.get(ix) {
            let r = line.text_range();
            if byte >= r.start && byte < r.end {
                return Some(ix);
            }
            if byte == r.end && cursor.affinity() == Affinity::Upstream {
                return Some(ix);
            }
        }
    }
    count.checked_sub(1)
}

fn clamp_char_range(text: &str, range: Range<usize>) -> Range<usize> {
    let len = text.len();
    let mut s = range.start.min(len);
    let mut e = range.end.min(len);
    while s > 0 && !text.is_char_boundary(s) {
        s -= 1;
    }
    while e < len && !text.is_char_boundary(e) {
        e += 1;
    }
    if e < s {
        e = s;
    }
    s..e
}

fn normalize_knuth_plass_copy_text(slice: &str) -> String {
    // Strip invisible word-joiner markers (`\u{2060}`) used by `FORCED_JUSTIFY_BREAK`,
    // rejoin auto-hyphenated line breaks (`-\n`), and replace soft-wrap `\n` with a single space.
    let cleaned = slice.replace('\u{2060}', "");
    let mut out = String::with_capacity(cleaned.len());
    let chars: Vec<char> = cleaned.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '-' && i + 1 < chars.len() && chars[i + 1] == '\n' {
            // Skip materialized hyphen + soft line break
            i += 2;
            continue;
        }
        if chars[i] == '\n' {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
            i += 1;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

#[cfg(all(test, feature = "vello-cpu"))]
mod tests {
    use super::*;
    use crate::compiler::module::FsResolver;
    use crate::compiler::CompiledDocument;
    use crate::component::ComponentRegistry;
    use crate::interaction::{Event, EventKind, Modifiers};
    use crate::parser::parse_document;
    use crate::render::cpu::{CpuRenderOptions, CpuRenderer};
    use std::path::Path;

    fn compile_and_render(
        src: &str,
        width: f64,
        height: f64,
    ) -> (CompiledDocument, CpuRenderer) {
        let doc = parse_document(src).expect("parse document");
        let registry = ComponentRegistry::standard();
        let compiled = CompiledDocument::compile_with_registry(
            &doc,
            width,
            height,
            Path::new("."),
            &FsResolver,
            &registry,
        )
        .expect("compile document");
        let mut renderer = CpuRenderer::new();
        let _ = renderer.render_to_pixmap(
            compiled.layout(),
            width as u16,
            height as u16,
            &CpuRenderOptions::default(),
        );
        (compiled, renderer)
    }

    #[test]
    fn test_single_line_hit_test_selection_and_caret() {
        let src = r#"
            \Text(x: 20px, y: 30px, font: \Font(size: 18px)) {
                Hello DirectedType
            }
        "#;
        let (compiled, renderer) = compile_and_render(src, 400.0, 120.0);
        let cache = renderer.shaped_texts();
        assert_eq!(cache.len(), 1);

        let node_id = cache.node_order()[0];
        let entry = cache.get(node_id).unwrap();
        let mid_y = entry.rect.y + entry.rect.height * 0.5;

        // Left edge hits start of text
        let hit_start = cache
            .hit_test_text(Point::new(entry.rect.x + 1.0, mid_y), compiled.layout())
            .expect("hit left edge");
        assert_eq!(hit_start.node_id, node_id);
        assert_eq!(hit_start.cursor.index(), 0);

        // Right edge hits end of text
        let hit_end = cache
            .hit_test_text(
                Point::new(entry.rect.x + entry.rect.width - 1.0, mid_y),
                compiled.layout(),
            )
            .expect("hit right edge");
        assert_eq!(hit_end.node_id, node_id);
        assert_eq!(hit_end.cursor.index(), entry.shaped_text.len());

        // Midpoint lands strictly between start and end
        let hit_mid = cache
            .hit_test_text(
                Point::new(entry.rect.x + entry.rect.width * 0.45, mid_y),
                compiled.layout(),
            )
            .expect("hit middle");
        assert!(hit_mid.cursor.index() > 0 && hit_mid.cursor.index() < entry.shaped_text.len());

        // Full selection geometry produces 1 tight rect and exact text
        let full_sel = Selection::new(hit_start.cursor, hit_end.cursor);
        let rects = cache.selection_rects_for_node(node_id, full_sel, compiled.layout());
        assert_eq!(rects.len(), 1);
        assert!(rects[0].x >= entry.rect.x - 1.0);
        assert!(rects[0].width > 50.0);
        assert!(rects[0].height > 10.0);
        assert_eq!(
            cache.selected_text_for_node(node_id, full_sel),
            "Hello DirectedType"
        );

        // Caret geometry at middle cursor stays inside the text box
        let caret = entry
            .caret_rect(hit_mid.cursor, 1.5, compiled.layout())
            .expect("caret rect");
        assert!(caret.x > entry.rect.x && caret.x < entry.rect.x + entry.rect.width);
        assert!(caret.width >= 1.5);

        // Point outside text returns None
        assert!(cache
            .hit_test_text(Point::new(5.0, 5.0), compiled.layout())
            .is_none());
    }

    #[test]
    fn test_multiline_wrap_and_unicode_word_selection() {
        let src = r#"
            \Text(x: 20px, y: 20px, width: 160px, font: \Font(size: 16px, line_height: 24px)) {
                Café naïve résumé — alpha beta gamma delta epsilon
            }
        "#;
        let (compiled, renderer) = compile_and_render(src, 300.0, 200.0);
        let cache = renderer.shaped_texts();
        let node_id = cache.node_order()[0];
        let entry = cache.get(node_id).unwrap();

        let all = entry.select_all();
        let rects = entry.selection_rects(all, compiled.layout());
        assert!(
            rects.len() >= 2,
            "expected wrapped multi-line selection rects, got {}",
            rects.len()
        );
        // Each subsequent visual line rect should be strictly below the previous
        for pair in rects.windows(2) {
            assert!(
                pair[1].y >= pair[0].y + 10.0,
                "expected stacked line rects: {:?} vs {:?}",
                pair[0],
                pair[1]
            );
        }

        // Word selection near start selects "Café" cleanly without splitting UTF-8
        let (lx, ly) = entry.doc_point_to_local(
            Point::new(entry.rect.x + 8.0, entry.rect.y + 8.0),
            compiled.layout(),
        );
        let word_sel = entry.word_selection_from_point_local(lx, ly);
        let word_text = entry.selected_text(word_sel);
        assert_eq!(word_text.trim(), "Café");
    }

    #[test]
    fn test_start_at_line_height_alignment() {
        let src = r#"
            \Text(
                x: 30px,
                y: 40px,
                font: \Font(size: 20px, line_height: 32px),
                text_bounds: \TextBounds(start_at: TextStart.LineHeight, end_at: TextEnd.LineHeight)
            ) {
                LineHeight Aligned
            }
        "#;
        let (compiled, renderer) = compile_and_render(src, 400.0, 120.0);
        let cache = renderer.shaped_texts();
        let node_id = cache.node_order()[0];
        let entry = cache.get(node_id).unwrap();
        assert!((entry.y_offset).abs() < 1e-6);

        let rects = entry.selection_rects(entry.select_all(), compiled.layout());
        assert_eq!(rects.len(), 1);
        assert!(
            (rects[0].y - entry.rect.y).abs() < 2.0,
            "expected LineHeight selection top (~{}) near rect.y ({})",
            rects[0].y,
            entry.rect.y
        );
    }

    #[test]
    fn test_knuth_plass_justified_selection_matches_column_width_and_copies_cleanly() {
        let src = r#"
            \use std:Align
            \Text(
                x: 20px,
                y: 20px,
                width: 240px,
                font: \Font(size: 15px, line_height: 22px),
                paragraph_style: \ParagraphStyle(
                    align: Align.Justify,
                    line_break: LineBreak.Optimal,
                    hyphens: Hyphens.Auto
                )
            ) {
                Typography requires careful spacing across justified paragraphs so every visual line fills the exact column measure cleanly.
            }
        "#;
        let (compiled, renderer) = compile_and_render(src, 320.0, 240.0);
        let cache = renderer.shaped_texts();
        let node_id = cache.node_order()[0];
        let entry = cache.get(node_id).unwrap();

        let all = entry.select_all();
        let rects = entry.selection_rects(all, compiled.layout());
        assert!(rects.len() >= 3, "expected >= 3 justified lines, got {}", rects.len());

        // First justified line should stretch all the way across the 240px measure
        assert!(
            rects[0].width >= 225.0,
            "justified first line selection width ({}) should fill ~240px column",
            rects[0].width
        );

        // Clicking near the right edge of the first justified line should land near its visible end
        // (excluding any trailing `FORCED_JUSTIFY_BREAK` (`\u{2060}\n`) marker bytes)
        let first_line_range = entry.layout.get(0).unwrap().text_range();
        let first_line_visible = entry.shaped_text[first_line_range.clone()]
            .trim_end_matches(['\n', '\u{2060}', ' ']);
        let visible_line_end = first_line_range.start + first_line_visible.len();
        let hit_right = cache
            .hit_test_text(
                Point::new(entry.rect.x + 235.0, rects[0].y + rects[0].height * 0.5),
                compiled.layout(),
            )
            .expect("hit right edge of justified line");
        assert!(
            hit_right.cursor.index() + 2 >= visible_line_end,
            "right-edge click on justified line landed at {} vs visible line end {}",
            hit_right.cursor.index(),
            visible_line_end
        );

        // Copied text should have normalized soft breaks and zero `\u{2060}` word-joiner artifacts
        let copied = entry.selected_text(all);
        assert!(!copied.contains('\n'), "unexpected newline in justified copy: {copied:?}");
        assert!(
            !copied.contains('\u{2060}'),
            "unexpected word-joiner in justified copy: {copied:?}"
        );
        assert!(copied.contains("Typography") && copied.contains("cleanly."));
    }

    #[test]
    fn test_scrollview_clips_selection_rects_and_hit_testing() {
        let src = r#"
            \use std:layout/ScrollView
            \ScrollView("sv"; x: 20px, y: 20px, width: 220px, height: 60px, padding: 8px) {
                \Text(width: 180px, font: \Font(size: 16px, line_height: 24px)) {
                    Line one alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega
                }
            }
        "#;
        let (mut compiled, mut renderer) = compile_and_render(src, 300.0, 200.0);

        // Scroll down inside the ScrollView by 40px
        let hit_sv = compiled
            .layout()
            .hit_test(Point::new(80.0, 45.0))
            .expect("hit ScrollView");
        let mut scroll_ev = Event::new(
            EventKind::Scroll {
                delta_x: 0.0,
                delta_y: -40.0,
            },
            hit_sv.global_point,
            hit_sv.local_point,
            Modifiers::default(),
            hit_sv.target,
        )
        .with_bubble_path(hit_sv.bubble_path);
        let changed = compiled.dispatch_event(&mut scroll_ev).expect("scroll");
        assert!(!changed.is_empty(), "ScrollView should scroll");

        // Re-render to refresh ShapedTextCache with updated clip scroll offset
        let _ = renderer.render_to_pixmap(
            compiled.layout(),
            300,
            200,
            &CpuRenderOptions::default(),
        );
        let cache = renderer.shaped_texts();
        assert_eq!(cache.len(), 1);
        let node_id = cache.node_order()[0];
        let entry = cache.get(node_id).unwrap();

        // Point below the 60px ScrollView (y=20..80 -> test at y=105) must NOT hit clipped text
        assert!(
            cache
                .hit_test_text(Point::new(60.0, 105.0), compiled.layout())
                .is_none(),
            "clipped text below ScrollView should not be hit-testable"
        );

        // Point inside the visible ScrollView window MUST hit the scrolled text
        let inside_hit = cache
            .hit_test_text(Point::new(60.0, 50.0), compiled.layout())
            .expect("visible scrolled text should be hit-testable");
        assert!(
            inside_hit.cursor.index() > 0,
            "scrolled hit should land past start of text"
        );

        // Every selection rect must be strictly clipped within the ScrollView box (y: 20..80)
        let rects = entry.selection_rects(entry.select_all(), compiled.layout());
        assert!(!rects.is_empty());
        for r in &rects {
            assert!(
                r.y >= 20.0 - 0.5 && r.y + r.height <= 80.0 + 0.5,
                "selection rect {:?} escaped ScrollView vertical clip [20, 80]",
                r
            );
            assert!(
                r.x >= 20.0 - 0.5 && r.x + r.width <= 240.0 + 0.5,
                "selection rect {:?} escaped ScrollView horizontal clip [20, 240]",
                r
            );
        }
    }
}
