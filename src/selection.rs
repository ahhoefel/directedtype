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

/// A single endpoint (anchor or focus) of a document-wide text selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPosition {
    pub node_id: NodeId,
    pub cursor: Cursor,
}

impl TextPosition {
    #[inline]
    pub const fn new(node_id: NodeId, cursor: Cursor) -> Self {
        Self { node_id, cursor }
    }
}

impl From<TextHit> for TextPosition {
    #[inline]
    fn from(hit: TextHit) -> Self {
        Self {
            node_id: hit.node_id,
            cursor: hit.cursor,
        }
    }
}

/// Click-count selection granularity for pointer-down gestures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickGranularity {
    /// Single click: collapsed caret at clicked cluster.
    Character,
    /// Double click: word containing the clicked point.
    Word,
    /// Triple click: entire `\Text` paragraph block.
    Paragraph,
}

/// Directional keyboard movement for extending an active `DocumentSelection` (`Shift+Arrow`, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionMove {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    LineStart,
    LineEnd,
}

/// Options controlling in-document text search (`Find`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FindOptions {
    pub case_sensitive: bool,
}

/// A single search match inside a cached `\Text` node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindMatch {
    pub node_id: NodeId,
    /// Byte start offset in `ShapedTextEntry::shaped_text`.
    pub start_byte: usize,
    /// Byte end offset in `ShapedTextEntry::shaped_text`.
    pub end_byte: usize,
}

/// Unclipped static-layout geometry of a `FindMatch`, used to auto-scroll enclosing
/// `\ScrollView` containers and the outer viewport to reveal an off-screen match.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FindScrollTarget {
    pub node_id: NodeId,
    pub clip: Option<NodeId>,
    /// Bounding rectangle in static (pre-clip-scroll) document layout coordinates.
    pub static_rect: SelectionRect,
}

/// A document-wide text selection spanning one or more selectable `\Text` nodes
/// in canonical reading order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentSelection {
    pub anchor: TextPosition,
    pub focus: TextPosition,
    /// When initiated by a double-click (`Word`) or triple-click (`Paragraph`), pins the
    /// initial `(granularity, unit_start, unit_end)` in `anchor.node_id` so pointer jitter
    /// or dragging extends by whole words/paragraphs instead of collapsing back to the click point.
    anchor_unit: Option<(ClickGranularity, Cursor, Cursor)>,
    single_node_selection: Option<Selection>,
}

impl DocumentSelection {
    /// Creates a collapsed selection at `pos`.
    #[inline]
    pub fn collapsed(pos: TextPosition) -> Self {
        Self {
            anchor: pos,
            focus: pos,
            anchor_unit: None,
            single_node_selection: Some(Selection::from(pos.cursor)),
        }
    }

    /// Creates a selection between `anchor` and `focus` (same or different `\Text` nodes).
    #[inline]
    pub fn new(anchor: TextPosition, focus: TextPosition) -> Self {
        let single_node_selection = if anchor.node_id == focus.node_id {
            Some(Selection::new(anchor.cursor, focus.cursor))
        } else {
            None
        };
        Self {
            anchor,
            focus,
            anchor_unit: None,
            single_node_selection,
        }
    }

    /// Wraps a native Parley `Selection` within a single `\Text` node.
    #[inline]
    pub fn from_node_selection(node_id: NodeId, selection: Selection) -> Self {
        Self {
            anchor: TextPosition::new(node_id, selection.anchor()),
            focus: TextPosition::new(node_id, selection.focus()),
            anchor_unit: None,
            single_node_selection: Some(selection),
        }
    }

    /// Wraps a double-click (`Word`) or triple-click (`Paragraph`) selection, pinning the
    /// initial word/paragraph unit for the duration of the drag gesture.
    #[inline]
    pub fn from_unit_selection(
        node_id: NodeId,
        granularity: ClickGranularity,
        unit_start: Cursor,
        unit_end: Cursor,
    ) -> Self {
        let (start, end) = if unit_start.index() <= unit_end.index() {
            (unit_start, unit_end)
        } else {
            (unit_end, unit_start)
        };
        let sel = Selection::new(start, end);
        Self {
            anchor: TextPosition::new(node_id, start),
            focus: TextPosition::new(node_id, end),
            anchor_unit: match granularity {
                ClickGranularity::Character => None,
                g => Some((g, start, end)),
            },
            single_node_selection: Some(sel),
        }
    }

    /// Releases any pinned word/paragraph drag unit once the pointer button is released,
    /// so subsequent `Shift+Click` gestures extend at exact character granularity.
    #[inline]
    pub fn finish_drag_gesture(mut self) -> Self {
        self.anchor_unit = None;
        self
    }

    /// Returns `true` if `anchor` and `focus` refer to the exact same byte position in the same node.
    #[inline]
    pub fn is_collapsed(&self) -> bool {
        self.anchor.node_id == self.focus.node_id
            && self.anchor.cursor.index() == self.focus.cursor.index()
    }

    /// Returns `true` when both endpoints live within the same `\Text` node.
    #[inline]
    pub fn is_single_node(&self) -> bool {
        self.anchor.node_id == self.focus.node_id
    }

    /// Returns the single-node Parley `Selection` when both endpoints share one `\Text` node.
    #[inline]
    pub fn single_node_selection(&self) -> Option<(NodeId, Selection)> {
        if self.anchor.node_id == self.focus.node_id {
            Some((
                self.anchor.node_id,
                self.single_node_selection
                    .unwrap_or_else(|| Selection::new(self.anchor.cursor, self.focus.cursor)),
            ))
        } else {
            None
        }
    }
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

    /// Returns a cursor positioned at the start (byte 0) of this text node.
    #[inline]
    pub fn start_cursor(&self) -> Cursor {
        Cursor::from_byte_index(&self.layout, 0, Affinity::Downstream)
    }

    /// Returns a cursor positioned at the end of this text node.
    #[inline]
    pub fn end_cursor(&self) -> Cursor {
        Cursor::from_byte_index(&self.layout, self.shaped_text.len(), Affinity::Upstream)
    }

    /// Computes a full-node selection covering the entire shaped text.
    pub fn select_all(&self) -> Selection {
        Selection::new(self.start_cursor(), self.end_cursor())
    }

    /// Returns `true` if `doc_point` falls inside this node's visual text box and enclosing `\Clip` chain.
    pub fn contains_doc_point(&self, doc_point: Point, layout: &ResolvedLayout) -> bool {
        if !layout.clip_chain_contains(self.clip, doc_point) {
            return false;
        }
        let (clip_sx, clip_sy) = layout.clip_scroll_offset(self.clip);
        let static_pt = Point::new(doc_point.x + clip_sx, doc_point.y + clip_sy);

        let visual_top = self.rect.y + self.y_offset;
        let visual_bottom = visual_top + (self.layout.height() as f64);
        let min_y = self.rect.y.min(visual_top);
        let max_y = (self.rect.y + self.rect.height).max(visual_bottom);
        let visual_width = self.rect.width.max(self.layout.width() as f64);

        static_pt.x >= self.rect.x
            && static_pt.x <= self.rect.x + visual_width
            && static_pt.y >= min_y
            && static_pt.y <= max_y
    }

    /// Returns the visible document-space bounding box of this text node after applying
    /// `\Clip` scroll offsets and intersecting with every enclosing `\Clip` container.
    pub fn visible_doc_bounds(&self, layout: &ResolvedLayout) -> Option<SelectionRect> {
        let visual_top = self.rect.y + self.y_offset;
        let visual_bottom = visual_top + (self.layout.height() as f64);
        let min_y = self.rect.y.min(visual_top);
        let max_y = (self.rect.y + self.rect.height).max(visual_bottom);
        let visual_width = self.rect.width.max(self.layout.width() as f64);
        let local = SelectionRect::new(0.0, min_y - visual_top, visual_width, max_y - min_y);
        self.local_rect_to_clipped_doc(local, layout)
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
            return slice.replace('\u{2060}', "");
        }

        self.shaped_text[clamped_shaped].replace('\u{2060}', "")
    }

    /// Finds all non-overlapping matches of `query` in this text node, returning exact byte
    /// ranges in `self.shaped_text`.
    ///
    /// Normalizes Knuth–Plass forced line breaks (`\u{2060}\n`) and auto-hyphenated line
    /// breaks (`-\n`) so hyphenated words match across lines, and recovers original casing
    /// from `PreparedRichText::pdf_text` for synthetic small-caps.
    pub fn find_matches(&self, query: &str, options: FindOptions) -> Vec<Range<usize>> {
        if query.is_empty() || self.shaped_text.is_empty() {
            return Vec::new();
        }

        let (clean_chars, shaped_ranges) = self.build_searchable_chars();
        if clean_chars.is_empty() {
            return Vec::new();
        }

        // Build searchable string + per-byte mapping back into `clean_chars` indices.
        let (haystack, byte_to_char_idx, needle) = if options.case_sensitive {
            let mut hs = String::with_capacity(clean_chars.len());
            let mut b2c = Vec::with_capacity(clean_chars.len());
            for (ci, &ch) in clean_chars.iter().enumerate() {
                let mut buf = [0u8; 4];
                let s = ch.encode_utf8(&mut buf);
                hs.push_str(s);
                for _ in 0..s.len() {
                    b2c.push(ci);
                }
            }
            (hs, b2c, query.to_string())
        } else {
            let mut hs = String::with_capacity(clean_chars.len());
            let mut b2c = Vec::with_capacity(clean_chars.len());
            for (ci, &ch) in clean_chars.iter().enumerate() {
                for lch in ch.to_lowercase() {
                    let mut buf = [0u8; 4];
                    let s = lch.encode_utf8(&mut buf);
                    hs.push_str(s);
                    for _ in 0..s.len() {
                        b2c.push(ci);
                    }
                }
            }
            (hs, b2c, query.to_lowercase())
        };

        if needle.is_empty() || needle.len() > haystack.len() {
            return Vec::new();
        }

        let mut out = Vec::new();
        let mut search_from = 0usize;
        while search_from + needle.len() <= haystack.len() {
            let Some(rel) = haystack[search_from..].find(&needle) else {
                break;
            };
            let match_start = search_from + rel;
            let match_end = match_start + needle.len();
            let first_ci = byte_to_char_idx[match_start];
            let last_ci = byte_to_char_idx[match_end - 1];
            let shaped_start = shaped_ranges[first_ci].0;
            let shaped_end = shaped_ranges[last_ci].1;
            if shaped_end > shaped_start {
                out.push(shaped_start..shaped_end);
            }
            search_from = match_end;
        }
        out
    }

    /// Computes the union bounding rectangle of `selection` in static (unclipped, pre-clip-scroll)
    /// layout coordinates so callers can auto-scroll enclosing `\ScrollView`s and the viewport.
    pub fn unclipped_selection_bounds(&self, selection: Selection) -> Option<SelectionRect> {
        if selection.is_collapsed() {
            return None;
        }
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        selection.geometry_with(&self.layout, |bbox, _| {
            let x0 = bbox.x0 + self.rect.x;
            let y0 = bbox.y0 + self.rect.y + self.y_offset;
            let x1 = bbox.x1 + self.rect.x;
            let y1 = bbox.y1 + self.rect.y + self.y_offset;
            if x1 > x0 && y1 > y0 {
                min_x = min_x.min(x0);
                min_y = min_y.min(y0);
                max_x = max_x.max(x1);
                max_y = max_y.max(y1);
            }
        });
        if min_x.is_finite() && max_x > min_x && max_y > min_y {
            Some(SelectionRect::new(min_x, min_y, max_x - min_x, max_y - min_y))
        } else {
            None
        }
    }

    fn build_searchable_chars(&self) -> (Vec<char>, Vec<(usize, usize)>) {
        let has_explicit_breaks = self
            .prepared
            .as_ref()
            .is_some_and(|p| p.has_explicit_breaks);
        let raw_chars: Vec<(usize, usize, char)> = self
            .shaped_text
            .char_indices()
            .map(|(b, ch)| (b, b + ch.len_utf8(), ch))
            .collect();

        let mut clean_chars = Vec::with_capacity(raw_chars.len());
        let mut shaped_ranges = Vec::with_capacity(raw_chars.len());
        let mut i = 0;

        while i < raw_chars.len() {
            let (b_start, b_end, ch) = raw_chars[i];
            // Always ignore invisible Unicode Word Joiners (U+2060, e.g. from \InlineGlue or \=)
            if ch == '\u{2060}' {
                i += 1;
                continue;
            }
            if has_explicit_breaks {
                // Rejoin auto-hyphenated line break (`-\n` or `-\u{2060}\n`)
                if ch == '-' {
                    if i + 1 < raw_chars.len() && raw_chars[i + 1].2 == '\n' {
                        i += 2;
                        continue;
                    }
                    if i + 2 < raw_chars.len()
                        && raw_chars[i + 1].2 == '\u{2060}'
                        && raw_chars[i + 2].2 == '\n'
                    {
                        i += 3;
                        continue;
                    }
                }
                if ch == '\n' {
                    if !clean_chars.is_empty() && clean_chars.last() != Some(&' ') {
                        clean_chars.push(' ');
                        shaped_ranges.push((b_start, b_end));
                    }
                    i += 1;
                    continue;
                }
            }

            // Recover original casing for synthetic small-caps via PreparedRichText when available
            if let Some(ref prep) = self.prepared {
                let mapped = prep.map_shaped_to_pdf_range(b_start..b_end);
                let clamped = clamp_char_range(&prep.pdf_text, mapped);
                let pdf_slice = &prep.pdf_text[clamped];
                if !pdf_slice.is_empty() {
                    let mut emitted = false;
                    for pch in pdf_slice.chars() {
                        if pch == '\u{2060}' {
                            continue;
                        }
                        clean_chars.push(pch);
                        shaped_ranges.push((b_start, b_end));
                        emitted = true;
                    }
                    if emitted {
                        i += 1;
                        continue;
                    }
                }
            }

            clean_chars.push(ch);
            shaped_ranges.push((b_start, b_end));
            i += 1;
        }

        (clean_chars, shaped_ranges)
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

    /// Updates mutable per-frame coordinate/clip/selectability metadata on an already-cached
    /// `ShapedTextEntry` (used by `TextSceneCache` / `ClipSceneCache` hits to avoid re-shaping).
    pub fn update_entry_metadata(
        &mut self,
        id: NodeId,
        rect: Rect,
        clip: Option<NodeId>,
        selectable: bool,
    ) {
        if let Some(entry) = self.entries.get_mut(&id) {
            entry.rect = rect;
            entry.clip = clip;
            entry.selectable = selectable;
        }
    }

    /// Replaces the active painter's order with `active_order` (filtering to IDs currently cached).
    pub fn set_active_order(&mut self, active_order: Vec<NodeId>) {
        self.order = active_order
            .into_iter()
            .filter(|id| self.entries.contains_key(id))
            .collect();
    }

    /// Retains only cached entries whose `NodeId` is in `active_ids`.
    pub fn retain(&mut self, active_ids: &HashSet<NodeId>) {
        self.entries.retain(|id, _| active_ids.contains(id));
        self.order.retain(|id| active_ids.contains(id));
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

    /// Returns all non-empty rendered `\Text` nodes in canonical reading order
    /// (including non-selectable labels so in-document Find locates all visible text).
    pub fn all_reading_order(&self) -> Vec<NodeId> {
        let mut ids: Vec<NodeId> = self
            .order
            .iter()
            .copied()
            .filter(|id| {
                self.entries
                    .get(id)
                    .is_some_and(|e| !e.shaped_text.is_empty())
            })
            .collect();
        ids.sort_by_key(|id| id.0);
        ids
    }

    /// Searches all visible `\Text` nodes in canonical reading order for `query`.
    pub fn find_all(&self, query: &str, options: FindOptions) -> Vec<FindMatch> {
        if query.is_empty() {
            return Vec::new();
        }
        let mut matches = Vec::new();
        for node_id in self.all_reading_order() {
            let Some(entry) = self.entries.get(&node_id) else {
                continue;
            };
            for range in entry.find_matches(query, options) {
                matches.push(FindMatch {
                    node_id,
                    start_byte: range.start,
                    end_byte: range.end,
                });
            }
        }
        matches
    }

    /// Builds a Parley `Selection` covering `find_match`.
    pub fn match_selection(&self, find_match: FindMatch) -> Option<Selection> {
        let entry = self.entries.get(&find_match.node_id)?;
        let clamped = clamp_char_range(&entry.shaped_text, find_match.start_byte..find_match.end_byte);
        if clamped.is_empty() {
            return None;
        }
        let start = Cursor::from_byte_index(&entry.layout, clamped.start, Affinity::Downstream);
        let end = Cursor::from_byte_index(&entry.layout, clamped.end, Affinity::Upstream);
        Some(Selection::new(start, end))
    }

    /// Computes clipped document-space highlight rectangles for `find_match`.
    pub fn match_rects(&self, find_match: FindMatch, layout: &ResolvedLayout) -> Vec<SelectionRect> {
        if !self.order.contains(&find_match.node_id) {
            return Vec::new();
        }
        let Some(entry) = self.entries.get(&find_match.node_id) else {
            return Vec::new();
        };
        let Some(sel) = self.match_selection(find_match) else {
            return Vec::new();
        };
        entry.selection_rects(sel, layout)
    }

    /// Computes the unclipped static-layout bounding box and enclosing `\Clip` for `find_match`,
    /// enabling auto-scrolling of `\ScrollView`s and the outer viewport to reveal off-screen matches.
    pub fn match_scroll_target(&self, find_match: FindMatch) -> Option<FindScrollTarget> {
        if !self.order.contains(&find_match.node_id) {
            return None;
        }
        let entry = self.entries.get(&find_match.node_id)?;
        let sel = self.match_selection(find_match)?;
        let static_rect = entry.unclipped_selection_bounds(sel)?;
        Some(FindScrollTarget {
            node_id: find_match.node_id,
            clip: entry.clip,
            static_rect,
        })
    }

    /// Returns all selectable, non-empty cached `\Text` nodes in canonical reading order
    /// (document expansion / DOM tree order, independent of explicit `z`-index elevation).
    pub fn selectable_reading_order(&self) -> Vec<NodeId> {
        let mut ids: Vec<NodeId> = self
            .order
            .iter()
            .copied()
            .filter(|id| {
                self.entries
                    .get(id)
                    .is_some_and(|e| e.selectable && !e.shaped_text.is_empty())
            })
            .collect();
        ids.sort_by_key(|id| id.0);
        ids
    }

    /// Hit-tests `doc_point` in reverse painter's order against all selectable cached `\Text`
    /// nodes, strictly respecting enclosing `\Clip` boundaries and scroll offsets.
    pub fn hit_test_text(&self, doc_point: Point, layout: &ResolvedLayout) -> Option<TextHit> {
        for &node_id in self.order.iter().rev() {
            let Some(entry) = self.entries.get(&node_id) else {
                continue;
            };
            if !entry.selectable || entry.shaped_text.is_empty() {
                continue;
            }
            if !entry.contains_doc_point(doc_point, layout) {
                continue;
            }

            let (local_x, local_y) = entry.doc_point_to_local(doc_point, layout);
            let cursor = entry.hit_test_local(local_x, local_y);
            return Some(TextHit { node_id, cursor });
        }
        None
    }

    /// Returns `true` if `doc_point` directly hits a rendered non-selectable `\Text` node
    /// (such as a Material button/switch/tab label or `\Text(selectable: false)`).
    pub fn hits_non_selectable_text(&self, doc_point: Point, layout: &ResolvedLayout) -> bool {
        for &node_id in self.order.iter().rev() {
            let Some(entry) = self.entries.get(&node_id) else {
                continue;
            };
            if entry.shaped_text.is_empty() || !entry.contains_doc_point(doc_point, layout) {
                continue;
            }
            return !entry.selectable;
        }
        false
    }

    /// Resolves `doc_point` to a selectable `TextHit` for drag-selection, falling back to
    /// nearest-block clamping when the pointer passes through margins or whitespace gaps
    /// between `\Text` blocks.
    pub fn hit_test_for_drag(&self, doc_point: Point, layout: &ResolvedLayout) -> Option<TextHit> {
        if let Some(direct) = self.hit_test_text(doc_point, layout) {
            return Some(direct);
        }

        let order = self.selectable_reading_order();
        let mut best: Option<(NodeId, SelectionRect, f64)> = None;

        for node_id in order {
            let Some(entry) = self.entries.get(&node_id) else {
                continue;
            };
            let Some(vis) = entry.visible_doc_bounds(layout) else {
                continue;
            };

            let dx = if doc_point.x < vis.x {
                vis.x - doc_point.x
            } else if doc_point.x > vis.x + vis.width {
                doc_point.x - (vis.x + vis.width)
            } else {
                0.0
            };
            let dy = if doc_point.y < vis.y {
                vis.y - doc_point.y
            } else if doc_point.y > vis.y + vis.height {
                doc_point.y - (vis.y + vis.height)
            } else {
                0.0
            };
            let dist_sq = dx * dx + dy * dy;

            let is_better = match best {
                None => true,
                Some((_, _, best_sq)) => dist_sq < best_sq - 1e-6,
            };
            if is_better {
                best = Some((node_id, vis, dist_sq));
            }
        }

        let (node_id, vis, _) = best?;
        let entry = self.entries.get(&node_id)?;
        let cursor = if doc_point.y < vis.y {
            entry.start_cursor()
        } else if doc_point.y > vis.y + vis.height {
            entry.end_cursor()
        } else {
            let (lx, ly) = entry.doc_point_to_local(doc_point, layout);
            entry.hit_test_local(lx, ly)
        };
        Some(TextHit { node_id, cursor })
    }

    /// Extends an active `DocumentSelection` to `doc_point`, preserving pinned word/paragraph
    /// granularity for double/triple-click drags and smoothly crossing `\Text` block boundaries.
    pub fn extend_document_selection(
        &self,
        current: DocumentSelection,
        doc_point: Point,
        layout: &ResolvedLayout,
    ) -> DocumentSelection {
        let Some(target) = self.hit_test_for_drag(doc_point, layout) else {
            return current;
        };

        if let Some((granularity, unit_start, unit_end)) = current.anchor_unit {
            let order = self.selectable_reading_order();
            let Some(anchor_idx) = order.iter().position(|&id| id == current.anchor.node_id) else {
                return current;
            };
            let Some(target_idx) = order.iter().position(|&id| id == target.node_id) else {
                return current;
            };
            let Some(target_entry) = self.entries.get(&target.node_id) else {
                return current;
            };

            let (next_anchor, next_focus) = match granularity {
                ClickGranularity::Paragraph => match target_idx.cmp(&anchor_idx) {
                    std::cmp::Ordering::Equal => (
                        TextPosition::new(current.anchor.node_id, unit_start),
                        TextPosition::new(current.anchor.node_id, unit_end),
                    ),
                    std::cmp::Ordering::Greater => (
                        TextPosition::new(current.anchor.node_id, unit_start),
                        TextPosition::new(target.node_id, target_entry.end_cursor()),
                    ),
                    std::cmp::Ordering::Less => (
                        TextPosition::new(current.anchor.node_id, unit_end),
                        TextPosition::new(target.node_id, target_entry.start_cursor()),
                    ),
                },
                ClickGranularity::Word => {
                    let (tw_start, tw_end) = if target_entry.contains_doc_point(doc_point, layout)
                        || target_entry
                            .visible_doc_bounds(layout)
                            .is_some_and(|v| doc_point.y >= v.y && doc_point.y <= v.y + v.height)
                    {
                        let (lx, ly) = target_entry.doc_point_to_local(doc_point, layout);
                        let word = target_entry.word_selection_from_point_local(lx, ly);
                        if word.anchor().index() <= word.focus().index() {
                            (word.anchor(), word.focus())
                        } else {
                            (word.focus(), word.anchor())
                        }
                    } else {
                        (target.cursor, target.cursor)
                    };

                    match target_idx.cmp(&anchor_idx) {
                        std::cmp::Ordering::Equal => {
                            if tw_start.index() < unit_start.index() {
                                (
                                    TextPosition::new(current.anchor.node_id, unit_end),
                                    TextPosition::new(target.node_id, tw_start),
                                )
                            } else if tw_end.index() > unit_end.index() {
                                (
                                    TextPosition::new(current.anchor.node_id, unit_start),
                                    TextPosition::new(target.node_id, tw_end),
                                )
                            } else {
                                (
                                    TextPosition::new(current.anchor.node_id, unit_start),
                                    TextPosition::new(current.anchor.node_id, unit_end),
                                )
                            }
                        }
                        std::cmp::Ordering::Greater => (
                            TextPosition::new(current.anchor.node_id, unit_start),
                            TextPosition::new(target.node_id, tw_end),
                        ),
                        std::cmp::Ordering::Less => (
                            TextPosition::new(current.anchor.node_id, unit_end),
                            TextPosition::new(target.node_id, tw_start),
                        ),
                    }
                }
                ClickGranularity::Character => (current.anchor, target.into()),
            };

            let mut updated = DocumentSelection::new(next_anchor, next_focus);
            updated.anchor_unit = current.anchor_unit;
            return updated;
        }

        if target.node_id == current.anchor.node_id {
            if let (Some(entry), Some(single_sel)) = (
                self.entries.get(&target.node_id),
                current.single_node_selection,
            ) {
                let (lx, ly) = entry.doc_point_to_local(doc_point, layout);
                let next_sel = entry.extend_selection_to_point_local(single_sel, lx, ly);
                return DocumentSelection::from_node_selection(target.node_id, next_sel);
            }
        }
        DocumentSelection::new(current.anchor, target.into())
    }

    /// Selects all selectable text across the entire document in canonical reading order.
    pub fn select_all_document(&self) -> Option<DocumentSelection> {
        let order = self.selectable_reading_order();
        let first_id = *order.first()?;
        let last_id = *order.last()?;
        let first = self.entries.get(&first_id)?;
        let last = self.entries.get(&last_id)?;
        Some(DocumentSelection::new(
            TextPosition::new(first_id, first.start_cursor()),
            TextPosition::new(last_id, last.end_cursor()),
        ))
    }

    /// Creates a `DocumentSelection` from a pointer click at `doc_point` using the requested
    /// click granularity (character caret, word, or whole `\Text` paragraph).
    pub fn selection_from_click(
        &self,
        doc_point: Point,
        granularity: ClickGranularity,
        layout: &ResolvedLayout,
    ) -> Option<DocumentSelection> {
        let hit = self.hit_test_text(doc_point, layout)?;
        let entry = self.entries.get(&hit.node_id)?;
        match granularity {
            ClickGranularity::Character => Some(DocumentSelection::collapsed(hit.into())),
            ClickGranularity::Word => {
                let (lx, ly) = entry.doc_point_to_local(doc_point, layout);
                let word_sel = entry.word_selection_from_point_local(lx, ly);
                Some(DocumentSelection::from_unit_selection(
                    hit.node_id,
                    ClickGranularity::Word,
                    word_sel.anchor(),
                    word_sel.focus(),
                ))
            }
            ClickGranularity::Paragraph => Some(DocumentSelection::from_unit_selection(
                hit.node_id,
                ClickGranularity::Paragraph,
                entry.start_cursor(),
                entry.end_cursor(),
            )),
        }
    }

    /// Extends an active `DocumentSelection` using keyboard navigation (`Shift+Arrow`,
    /// `Option/Ctrl+Shift+Arrow`, `Shift+Home/End`), seamlessly crossing `\Text` node
    /// boundaries in canonical reading order.
    pub fn extend_selection_by_key(
        &self,
        current: DocumentSelection,
        movement: SelectionMove,
        layout: &ResolvedLayout,
    ) -> DocumentSelection {
        let order = self.selectable_reading_order();
        let Some(focus_idx) = order.iter().position(|&id| id == current.focus.node_id) else {
            return current;
        };
        let Some(entry) = self.entries.get(&current.focus.node_id) else {
            return current;
        };

        let line_count = entry.layout.len();
        let cur_line = cursor_line_index(&entry.layout, current.focus.cursor);
        let focus_doc_x = entry
            .caret_rect(current.focus.cursor, 1.0, layout)
            .map(|r| r.x)
            .unwrap_or(entry.rect.x);

        // Vertical cross-node transitions when already on the first or last visual line
        if matches!(movement, SelectionMove::Up) && cur_line == Some(0) && focus_idx > 0 {
            let prev_id = order[focus_idx - 1];
            if let Some(prev) = self.entries.get(&prev_id) {
                let prev_cursor = prev_or_next_line_cursor_at_x(prev, focus_doc_x, true, layout);
                return DocumentSelection::new(
                    current.anchor,
                    TextPosition::new(prev_id, prev_cursor),
                );
            }
        }
        if matches!(movement, SelectionMove::Down)
            && cur_line.is_some_and(|li| li + 1 >= line_count)
            && focus_idx + 1 < order.len()
        {
            let next_id = order[focus_idx + 1];
            if let Some(next) = self.entries.get(&next_id) {
                let next_cursor = prev_or_next_line_cursor_at_x(next, focus_doc_x, false, layout);
                return DocumentSelection::new(
                    current.anchor,
                    TextPosition::new(next_id, next_cursor),
                );
            }
        }

        // Intra-node Parley selection movement
        let base_sel = Selection::from(current.focus.cursor);
        let moved_sel = match movement {
            SelectionMove::Left => base_sel.previous_visual(&entry.layout, true),
            SelectionMove::Right => base_sel.next_visual(&entry.layout, true),
            SelectionMove::WordLeft => base_sel.previous_visual_word(&entry.layout, true),
            SelectionMove::WordRight => base_sel.next_visual_word(&entry.layout, true),
            SelectionMove::Up => base_sel.previous_line(&entry.layout, true),
            SelectionMove::Down => base_sel.next_line(&entry.layout, true),
            SelectionMove::LineStart => base_sel.line_start(&entry.layout, true),
            SelectionMove::LineEnd => base_sel.line_end(&entry.layout, true),
        };
        let next_cursor = moved_sel.focus();

        // Horizontal cross-node transitions when hitting byte 0 or end of current node
        if next_cursor.index() == current.focus.cursor.index() {
            match movement {
                SelectionMove::Left | SelectionMove::WordLeft if focus_idx > 0 => {
                    let prev_id = order[focus_idx - 1];
                    if let Some(prev) = self.entries.get(&prev_id) {
                        let end_sel = Selection::from(prev.end_cursor());
                        let stepped = if matches!(movement, SelectionMove::WordLeft) {
                            end_sel.previous_visual_word(&prev.layout, true).focus()
                        } else {
                            end_sel.previous_visual(&prev.layout, true).focus()
                        };
                        return DocumentSelection::new(
                            current.anchor,
                            TextPosition::new(prev_id, stepped),
                        );
                    }
                }
                SelectionMove::Right | SelectionMove::WordRight
                    if focus_idx + 1 < order.len() =>
                {
                    let next_id = order[focus_idx + 1];
                    if let Some(next) = self.entries.get(&next_id) {
                        let start_sel = Selection::from(next.start_cursor());
                        let stepped = if matches!(movement, SelectionMove::WordRight) {
                            start_sel.next_visual_word(&next.layout, true).focus()
                        } else {
                            start_sel.next_visual(&next.layout, true).focus()
                        };
                        return DocumentSelection::new(
                            current.anchor,
                            TextPosition::new(next_id, stepped),
                        );
                    }
                }
                _ => {}
            }
        }

        DocumentSelection::new(
            current.anchor,
            TextPosition::new(current.focus.node_id, next_cursor),
        )
    }

    /// Computes clipped document-space highlight rectangles for a single-node or multi-node
    /// `DocumentSelection`.
    pub fn selection_rects(
        &self,
        selection: DocumentSelection,
        layout: &ResolvedLayout,
    ) -> Vec<SelectionRect> {
        if selection.is_collapsed() {
            return Vec::new();
        }
        if let Some((node_id, single_sel)) = selection.single_node_selection() {
            if !self.order.contains(&node_id) {
                return Vec::new();
            }
            return self.selection_rects_for_node(node_id, single_sel, layout);
        }

        let order = self.selectable_reading_order();
        let Some(a_idx) = order.iter().position(|&id| id == selection.anchor.node_id) else {
            return Vec::new();
        };
        let Some(f_idx) = order.iter().position(|&id| id == selection.focus.node_id) else {
            return Vec::new();
        };

        let (start_idx, start_pos, end_idx, end_pos) = if a_idx <= f_idx {
            (a_idx, selection.anchor, f_idx, selection.focus)
        } else {
            (f_idx, selection.focus, a_idx, selection.anchor)
        };

        let mut out = Vec::new();
        for (idx, &node_id) in order.iter().enumerate().take(end_idx + 1).skip(start_idx) {
            let Some(entry) = self.entries.get(&node_id) else {
                continue;
            };
            let node_sel = if idx == start_idx {
                Selection::new(start_pos.cursor, entry.end_cursor())
            } else if idx == end_idx {
                Selection::new(entry.start_cursor(), end_pos.cursor)
            } else {
                entry.select_all()
            };
            out.extend(entry.selection_rects(node_sel, layout));
        }
        out
    }

    /// Extracts clean UTF-8 text for a single-node or multi-node `DocumentSelection`,
    /// joining distinct `\Text` blocks in canonical reading order with `\n`.
    pub fn selected_text(&self, selection: DocumentSelection) -> String {
        if selection.is_collapsed() {
            return String::new();
        }
        if let Some((node_id, single_sel)) = selection.single_node_selection() {
            if !self.order.contains(&node_id) {
                return String::new();
            }
            return self.selected_text_for_node(node_id, single_sel);
        }

        let order = self.selectable_reading_order();
        let Some(a_idx) = order.iter().position(|&id| id == selection.anchor.node_id) else {
            return String::new();
        };
        let Some(f_idx) = order.iter().position(|&id| id == selection.focus.node_id) else {
            return String::new();
        };

        let (start_idx, start_pos, end_idx, end_pos) = if a_idx <= f_idx {
            (a_idx, selection.anchor, f_idx, selection.focus)
        } else {
            (f_idx, selection.focus, a_idx, selection.anchor)
        };

        let mut parts: Vec<String> = Vec::new();
        for (idx, &node_id) in order.iter().enumerate().take(end_idx + 1).skip(start_idx) {
            let Some(entry) = self.entries.get(&node_id) else {
                continue;
            };
            let node_sel = if idx == start_idx {
                Selection::new(start_pos.cursor, entry.end_cursor())
            } else if idx == end_idx {
                Selection::new(entry.start_cursor(), end_pos.cursor)
            } else {
                entry.select_all()
            };
            let chunk = entry.selected_text(node_sel);
            if !chunk.is_empty() {
                parts.push(chunk);
            }
        }
        parts.join("\n")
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

fn prev_or_next_line_cursor_at_x(
    entry: &ShapedTextEntry,
    doc_x: f64,
    last_line: bool,
    layout: &ResolvedLayout,
) -> Cursor {
    let count = entry.layout.len();
    if count == 0 {
        return if last_line {
            entry.end_cursor()
        } else {
            entry.start_cursor()
        };
    }
    let line_ix = if last_line { count - 1 } else { 0 };
    let Some(line) = entry.layout.get(line_ix) else {
        return entry.start_cursor();
    };
    let m = line.metrics();
    let local_y = (m.block_min_coord as f64 + m.block_max_coord as f64) * 0.5;
    let (clip_sx, _) = layout.clip_scroll_offset(entry.clip);
    let local_x = (doc_x + clip_sx) - entry.rect.x;
    entry.hit_test_local(local_x, local_y)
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

    #[test]
    fn test_selectable_false_excluded_from_hit_test_and_reading_order() {
        let src = r#"
            \Text(x: 20px, y: 20px, font: \Font(size: 16px)) {
                Top Selectable
            }
            \Text(x: 20px, y: 55px, font: \Font(size: 16px), selectable: false) {
                Button Label
            }
            \Text(x: 20px, y: 90px, font: \Font(size: 16px)) {
                Bottom Selectable
            }
        "#;
        let (compiled, renderer) = compile_and_render(src, 400.0, 160.0);
        let cache = renderer.shaped_texts();
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.selectable_reading_order().len(), 2);

        // Directly over the `selectable: false` node: hit_test_text returns None, hits_non_selectable_text returns true
        let mid_pt = Point::new(50.0, 62.0);
        assert!(cache.hit_test_text(mid_pt, compiled.layout()).is_none());
        assert!(cache.hits_non_selectable_text(mid_pt, compiled.layout()));

        // Select all document skips the non-selectable node completely
        let all = cache.select_all_document().expect("select_all_document");
        let text = cache.selected_text(all);
        assert_eq!(text, "Top Selectable\nBottom Selectable");

        let rects = cache.selection_rects(all, compiled.layout());
        assert_eq!(rects.len(), 2);
        // Neither rect should cover y=55..70
        for r in &rects {
            assert!(
                r.y + r.height < 52.0 || r.y > 75.0,
                "non-selectable middle text should not be highlighted: {r:?}"
            );
        }
    }

    #[test]
    fn test_multi_node_forward_backward_drag_and_gap_clamping() {
        let src = r#"
            \Text(x: 20px, y: 20px, font: \Font(size: 16px)) {
                Alpha First
            }
            \Text(x: 20px, y: 70px, font: \Font(size: 16px)) {
                Beta Middle
            }
            \Text(x: 20px, y: 120px, font: \Font(size: 16px)) {
                Gamma Third
            }
        "#;
        let (compiled, renderer) = compile_and_render(src, 400.0, 200.0);
        let cache = renderer.shaped_texts();
        let order = cache.selectable_reading_order();
        assert_eq!(order.len(), 3);

        let e0 = cache.get(order[0]).unwrap();
        let e2 = cache.get(order[2]).unwrap();

        // Start inside First, drag forward across Middle into Third
        let hit0 = cache
            .hit_test_text(
                Point::new(e0.rect.x + e0.rect.width * 0.5, e0.rect.y + 8.0),
                compiled.layout(),
            )
            .expect("hit First");
        let sel0 = DocumentSelection::collapsed(hit0.into());

        // Drag into whitespace gap between First (y~36) and Middle (y~70) -> clamps cleanly without jumping past Middle
        let sel_gap = cache.extend_document_selection(
            sel0,
            Point::new(40.0, 48.0),
            compiled.layout(),
        );
        let gap_text = cache.selected_text(sel_gap);
        assert!(
            !gap_text.contains("Beta") && !gap_text.contains("Gamma"),
            "dragging into gap below First should not prematurely grab Middle: {gap_text:?}"
        );

        // Continue dragging down into Third
        let sel_fwd = cache.extend_document_selection(
            sel_gap,
            Point::new(e2.rect.x + e2.rect.width * 0.65, e2.rect.y + 8.0),
            compiled.layout(),
        );
        let fwd_text = cache.selected_text(sel_fwd);
        let lines: Vec<&str> = fwd_text.split('\n').collect();
        assert_eq!(lines.len(), 3, "expected 3 joined blocks, got {fwd_text:?}");
        assert_eq!(lines[1], "Beta Middle", "middle block should be fully selected");
        assert!(lines[2].starts_with("Gamma"), "third block head: {:?}", lines[2]);

        let fwd_rects = cache.selection_rects(sel_fwd, compiled.layout());
        assert_eq!(fwd_rects.len(), 3);

        // Drag backward from Third up into First -> produces canonical top-to-bottom order
        let hit2 = cache
            .hit_test_text(
                Point::new(e2.rect.x + e2.rect.width * 0.65, e2.rect.y + 8.0),
                compiled.layout(),
            )
            .expect("hit Third");
        let sel_back = cache.extend_document_selection(
            DocumentSelection::collapsed(hit2.into()),
            Point::new(e0.rect.x + e0.rect.width * 0.5, e0.rect.y + 8.0),
            compiled.layout(),
        );
        assert_eq!(
            cache.selected_text(sel_back),
            fwd_text,
            "backward drag between the same two points must match forward drag text"
        );
    }

    #[test]
    fn test_multiclick_word_paragraph_and_shift_arrow_extension() {
        let src = r#"
            \Text(x: 20px, y: 20px, font: \Font(size: 16px)) {
                Hello World
            }
            \Text(x: 20px, y: 60px, font: \Font(size: 16px)) {
                Second Line
            }
        "#;
        let (compiled, renderer) = compile_and_render(src, 400.0, 140.0);
        let cache = renderer.shaped_texts();
        let order = cache.selectable_reading_order();
        assert_eq!(order.len(), 2);

        let e0 = cache.get(order[0]).unwrap();
        let click_pt = Point::new(e0.rect.x + 12.0, e0.rect.y + 8.0);

        // Double-click selects "Hello"
        let word_sel = cache
            .selection_from_click(click_pt, ClickGranularity::Word, compiled.layout())
            .expect("word click");
        assert_eq!(cache.selected_text(word_sel).trim(), "Hello");

        // Triple-click selects whole first paragraph "Hello World"
        let para_sel = cache
            .selection_from_click(click_pt, ClickGranularity::Paragraph, compiled.layout())
            .expect("paragraph click");
        assert_eq!(cache.selected_text(para_sel), "Hello World");

        // Shift+Right at end of first node crosses into "Second Line" ("Hello World\nS")
        let crossed = cache.extend_selection_by_key(
            para_sel,
            SelectionMove::Right,
            compiled.layout(),
        );
        assert_eq!(cache.selected_text(crossed), "Hello World\nS");

        // Shift+Left shrinks back to "Hello World", and one more Shift+Left shrinks to "Hello Worl"
        let back1 = cache.extend_selection_by_key(crossed, SelectionMove::Left, compiled.layout());
        assert_eq!(cache.selected_text(back1), "Hello World");
        let back2 = cache.extend_selection_by_key(back1, SelectionMove::Left, compiled.layout());
        assert_eq!(cache.selected_text(back2), "Hello Worl");

        // Option+Shift+Right extends word-by-word from "Hello"
        let word_ext = cache.extend_selection_by_key(
            word_sel,
            SelectionMove::WordRight,
            compiled.layout(),
        );
        let word_ext_text = cache.selected_text(word_ext);
        assert!(
            word_ext_text.len() > "Hello".len(),
            "expected WordRight to extend beyond 'Hello', got {word_ext_text:?}"
        );

        // Shift+Down from first node crosses down into second node
        let down_sel = cache.extend_selection_by_key(
            word_sel,
            SelectionMove::Down,
            compiled.layout(),
        );
        let down_text = cache.selected_text(down_sel);
        assert!(
            down_text.contains('\n') && down_text.starts_with("Hello World\n"),
            "expected Shift+Down to cross into Second Line, got {down_text:?}"
        );

        // Regression test: pointer jitter after triple-click must keep the entire paragraph selected
        let para_after_jitter = cache.extend_document_selection(
            para_sel,
            Point::new(click_pt.x + 2.0, click_pt.y + 1.0),
            compiled.layout(),
        );
        assert_eq!(
            cache.selected_text(para_after_jitter),
            "Hello World",
            "triple-click followed by 2px pointer jitter must NOT shrink paragraph selection"
        );

        // Dragging down after triple-click extends whole-paragraph to include all of "Second Line"
        let e1 = cache.get(order[1]).unwrap();
        let para_drag_down = cache.extend_document_selection(
            para_after_jitter,
            Point::new(e1.rect.x + 8.0, e1.rect.y + 8.0),
            compiled.layout(),
        );
        assert_eq!(
            cache.selected_text(para_drag_down),
            "Hello World\nSecond Line",
            "triple-click drag down should select full second paragraph"
        );

        // Regression test: pointer jitter after double-click must keep the entire word selected
        let word_after_jitter = cache.extend_document_selection(
            word_sel,
            Point::new(click_pt.x - 2.0, click_pt.y),
            compiled.layout(),
        );
        assert_eq!(
            cache.selected_text(word_after_jitter).trim(),
            "Hello",
            "double-click followed by 2px pointer jitter must NOT shrink word selection"
        );
    }

    #[test]
    fn test_find_case_sensitivity_reading_order_and_knuth_plass() {
        let src = r#"
            \use std:Align
            \Text(x: 20px, y: 20px, font: \Font(size: 16px)) {
                DirectedType Overview
            }
            \Text(x: 20px, y: 55px, font: \Font(size: 16px), selectable: false) {
                directedtype button
            }
            \Text(
                x: 20px,
                y: 90px,
                width: 220px,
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
        let (compiled, renderer) = compile_and_render(src, 320.0, 280.0);
        let cache = renderer.shaped_texts();

        // Case-insensitive search finds both selectable and non-selectable visible text in reading order
        let ci = cache.find_all("directedtype", FindOptions { case_sensitive: false });
        assert_eq!(ci.len(), 2, "expected 2 case-insensitive matches");
        assert!(ci[0].node_id.0 < ci[1].node_id.0, "matches should be in reading order");

        // Case-sensitive search distinguishes "DirectedType" vs "directedtype"
        let cs = cache.find_all("DirectedType", FindOptions { case_sensitive: true });
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].node_id, ci[0].node_id);

        // Search inside Knuth-Plass justified paragraph finds phrases even across forced line breaks
        let kp_matches = cache.find_all(
            "careful spacing across justified paragraphs",
            FindOptions { case_sensitive: false },
        );
        assert_eq!(
            kp_matches.len(),
            1,
            "expected Knuth-Plass phrase match across line break"
        );
        let rects = cache.match_rects(kp_matches[0], compiled.layout());
        assert!(!rects.is_empty(), "expected non-empty highlight rects for Knuth-Plass match");
        let target = cache
            .match_scroll_target(kp_matches[0])
            .expect("expected scroll target for match");
        assert!(target.static_rect.y >= 85.0 && target.static_rect.width > 10.0);
    }

    #[test]
    fn test_selection_and_find_strip_inline_glue_word_joiners() {
        let src = r#"
            \use std:text/Code
            \Text(x: 20px, y: 20px, font: \Font(size: 16px)) {
                Call \Code { render_frame } now
            }
        "#;
        let (compiled, renderer) = compile_and_render(src, 400.0, 100.0);
        let cache = renderer.shaped_texts();

        let all = cache.select_all_document().expect("select all");
        let copied = cache.selected_text(all);
        assert_eq!(
            copied, "Call render_frame now",
            "clipboard text across \\Code must not contain U+2060 glue characters"
        );

        let matches = cache.find_all("Call render_frame now", FindOptions { case_sensitive: true });
        assert_eq!(matches.len(), 1, "Find should match across \\InlineGlue cleanly");
        assert!(!cache.match_rects(matches[0], compiled.layout()).is_empty());
    }
}
