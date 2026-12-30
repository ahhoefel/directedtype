use crate::ast::{ComponentKey, Expr, Literal};
use crate::compiler::eval::eval_expr;
use crate::compiler::expanded::{ExpandedDocument, NodeId};
use crate::compiler::graph::{VarId, VariableGraph};
pub use crate::compiler::text::{CursorKind, InlineBoxSpan, SpanStyle, TextSpan};
use crate::compiler::scope::{ScopeId, ScopeTree};
use crate::compiler::value::Value;
use crate::dom::NodeHandle;
use crate::interaction::{HitTestResult, Point};
use crate::span::Span;
use std::collections::HashMap;

/// A 2D spatial rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn left(&self) -> f64 {
        self.x
    }

    pub fn top(&self) -> f64 {
        self.y
    }

    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    pub fn contains_point(&self, point: Point) -> bool {
        self.contains(point.x, point.y)
    }

    pub fn contains(&self, px: f64, py: f64) -> bool {
        self.width > 0.0
            && self.height > 0.0
            && px >= self.x
            && px <= self.x + self.width
            && py >= self.y
            && py <= self.y + self.height
    }

    /// Computes the minimal bounding box enclosing all given rectangles.
    pub fn bounding_union(rects: &[Rect]) -> Option<Rect> {
        let first = rects.first()?;
        let mut min_x = first.x;
        let mut min_y = first.y;
        let mut max_x = first.x + first.width;
        let mut max_y = first.y + first.height;

        for r in &rects[1..] {
            if r.x < min_x {
                min_x = r.x;
            }
            if r.y < min_y {
                min_y = r.y;
            }
            let right = r.x + r.width;
            let bottom = r.y + r.height;
            if right > max_x {
                max_x = right;
            }
            if bottom > max_y {
                max_y = bottom;
            }
        }

        Some(Rect::new(min_x, min_y, max_x - min_x, max_y - min_y))
    }
}

/// Extracts per-corner radii `(top_left, top_right, bottom_right, bottom_left)` from node properties.
pub fn extract_corner_radii(properties: &HashMap<String, Value>) -> (f64, f64, f64, f64) {
    let get_prop = |k: &str| -> Option<f64> { properties.get(k).and_then(|v| v.as_f64()) };
    let base = get_prop("radius").unwrap_or(0.0);
    let mut tl = base;
    let mut tr = base;
    let mut br = base;
    let mut bl = base;

    if let Some(left) = get_prop("radius_left") {
        tl = left;
        bl = left;
    }
    if let Some(right) = get_prop("radius_right") {
        tr = right;
        br = right;
    }
    if let Some(top) = get_prop("radius_top") {
        tl = top;
        tr = top;
    }
    if let Some(bottom) = get_prop("radius_bottom") {
        bl = bottom;
        br = bottom;
    }

    if let Some(v) = get_prop("radius_top_left") {
        tl = v;
    }
    if let Some(v) = get_prop("radius_top_right") {
        tr = v;
    }
    if let Some(v) = get_prop("radius_bottom_right") {
        br = v;
    }
    if let Some(v) = get_prop("radius_bottom_left") {
        bl = v;
    }

    (tl.max(0.0), tr.max(0.0), br.max(0.0), bl.max(0.0))
}

/// Tests whether a point is inside a rectangle with per-corner radii `(tl, tr, br, bl)`.
pub fn rounded_rect_radii_contains(
    rect: &Rect,
    radii: (f64, f64, f64, f64),
    point: Point,
) -> bool {
    if !rect.contains_point(point) {
        return false;
    }
    let (tl, tr, br, bl) = radii;
    if tl <= 0.0 && tr <= 0.0 && br <= 0.0 && bl <= 0.0 {
        return true;
    }
    let max_r = (rect.width / 2.0).min(rect.height / 2.0);
    let r_tl = tl.min(max_r);
    let r_tr = tr.min(max_r);
    let r_br = br.min(max_r);
    let r_bl = bl.min(max_r);

    let px = point.x;
    let py = point.y;
    let x0 = rect.x;
    let y0 = rect.y;
    let x1 = rect.x + rect.width;
    let y1 = rect.y + rect.height;

    if px < x0 + r_tl && py < y0 + r_tl {
        let dx = px - (x0 + r_tl);
        let dy = py - (y0 + r_tl);
        return dx * dx + dy * dy <= r_tl * r_tl;
    }
    if px > x1 - r_tr && py < y0 + r_tr {
        let dx = px - (x1 - r_tr);
        let dy = py - (y0 + r_tr);
        return dx * dx + dy * dy <= r_tr * r_tr;
    }
    if px > x1 - r_br && py > y1 - r_br {
        let dx = px - (x1 - r_br);
        let dy = py - (y1 - r_br);
        return dx * dx + dy * dy <= r_br * r_br;
    }
    if px < x0 + r_bl && py > y1 - r_bl {
        let dx = px - (x0 + r_bl);
        let dy = py - (y1 - r_bl);
        return dx * dx + dy * dy <= r_bl * r_bl;
    }

    true
}

/// Tests whether a point is inside a rectangle with an optional uniform corner radius.
pub fn rounded_rect_contains(rect: &Rect, radius: f64, point: Point) -> bool {
    rounded_rect_radii_contains(rect, (radius, radius, radius, radius), point)
}

/// Lazily formats authored port AST expressions (`Expr`) into display strings (`String`) on first access.
#[derive(Clone, Default)]
pub struct FormulaMap {
    authored_ports: crate::compiler::expanded::AuthoredPorts,
    formatted: std::sync::OnceLock<HashMap<String, String>>,
}

impl FormulaMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_authored(authored_ports: crate::compiler::expanded::AuthoredPorts) -> Self {
        Self {
            authored_ports,
            formatted: std::sync::OnceLock::new(),
        }
    }

    pub fn from_arc(authored_ports: std::sync::Arc<HashMap<String, Expr>>) -> Self {
        Self {
            authored_ports: crate::compiler::expanded::AuthoredPorts::from_arc(authored_ports),
            formatted: std::sync::OnceLock::new(),
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.authored_ports.is_empty() && self.formatted.get().is_none_or(|m| m.is_empty())
    }

    #[inline]
    pub fn len(&self) -> usize {
        if let Some(m) = self.formatted.get() {
            m.len()
        } else {
            self.authored_ports.len()
        }
    }

    #[inline]
    pub fn contains_key<Q>(&self, k: &Q) -> bool
    where
        String: std::borrow::Borrow<Q>,
        Q: std::hash::Hash + Eq + ?Sized,
    {
        if let Some(m) = self.formatted.get() {
            m.contains_key(k)
        } else {
            self.authored_ports
                .overrides
                .contains_key(k)
                || self
                    .authored_ports
                    .base
                    .as_ref()
                    .is_some_and(|b| b.contains_key(k))
        }
    }

    /// Checks whether `line_height` was explicitly authored without formatting AST strings.
    #[inline]
    pub fn has_custom_line_height(&self) -> bool {
        if let Some(expr) = self.authored_ports.get("line_height") {
            !matches!(expr, Expr::Call(c) if c.callee.as_str() == "font_line_height")
        } else if let Some(m) = self.formatted.get() {
            m.get("line_height")
                .is_some_and(|eq| !eq.starts_with("font_line_height("))
        } else {
            false
        }
    }

    /// Checks whether `width` was explicitly constrained (authored or pushed top-down),
    /// rather than synthesized bottom-up from intrinsic single-line `text_width(...)`.
    #[inline]
    pub fn has_constrained_width(&self) -> bool {
        if let Some(expr) = self.authored_ports.get("width") {
            !matches!(expr, Expr::Ident(id) if id.as_str() == "unset")
                && !matches!(expr, Expr::Call(c) if c.callee.as_str() == "text_width")
        } else if let Some(m) = self.formatted.get() {
            m.get("width")
                .is_some_and(|eq| eq != "unset" && !eq.starts_with("text_width("))
        } else {
            false
        }
    }

    /// Checks whether `color` was explicitly authored on this node.
    #[inline]
    pub fn has_custom_color(&self) -> bool {
        self.contains_key("color")
    }

    fn ensure_formatted(&self) -> &HashMap<String, String> {
        self.formatted.get_or_init(|| {
            let cap = self.authored_ports.base.as_ref().map_or(0, |b| b.len())
                + self.authored_ports.overrides.len();
            let mut map = HashMap::with_capacity(cap);
            if let Some(base) = &self.authored_ports.base {
                for (port, expr) in base.iter() {
                    if !self.authored_ports.overrides.contains_key(port) {
                        map.insert(port.clone(), expr.to_string());
                    }
                }
            }
            for (port, expr) in self.authored_ports.overrides.iter() {
                map.insert(port.clone(), expr.to_string());
            }
            map
        })
    }
}

impl std::ops::Deref for FormulaMap {
    type Target = HashMap<String, String>;

    #[inline]
    fn deref(&self) -> &Self::Target {
        self.ensure_formatted()
    }
}

impl std::fmt::Debug for FormulaMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.ensure_formatted(), f)
    }
}

impl PartialEq for FormulaMap {
    fn eq(&self, other: &Self) -> bool {
        let base_eq = match (&self.authored_ports.base, &other.authored_ports.base) {
            (None, None) => true,
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            _ => false,
        };
        if base_eq
            && std::sync::Arc::ptr_eq(&self.authored_ports.overrides, &other.authored_ports.overrides)
            && self.formatted.get().is_none()
            && other.formatted.get().is_none()
        {
            return true;
        }
        self.ensure_formatted() == other.ensure_formatted()
    }
}

impl Eq for FormulaMap {}

impl<'a> IntoIterator for &'a FormulaMap {
    type Item = (&'a String, &'a String);
    type IntoIter = std::collections::hash_map::Iter<'a, String, String>;

    fn into_iter(self) -> Self::IntoIter {
        self.ensure_formatted().iter()
    }
}

/// A resolved visual element with concrete spatial boundaries and computed properties.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedNode {
    pub id: NodeId,
    pub name: String,
    pub key: Option<ComponentKey>,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub rect: Rect,
    pub z: f64,
    pub clip: Option<NodeId>,
    pub text_content: Option<String>,
    pub text_spans: Vec<TextSpan>,
    pub inline_boxes: Vec<InlineBoxSpan>,
    pub is_inline_box: bool,
    pub fragments: Vec<Rect>,
    pub anchor_name: Option<String>,
    pub scope_id: Option<ScopeId>,
    pub properties: HashMap<String, Value>,
    pub state_vars: std::sync::Arc<HashMap<String, Option<String>>>,
    pub env_vars: std::sync::Arc<HashMap<String, Option<String>>>,
    pub event_handlers: HashMap<String, crate::component::EventHandlerBinding>,
    pub default_event_handlers: HashMap<String, crate::component::EventHandlerBinding>,
    pub formulas: FormulaMap,
    pub span: Span,
    pub handle: Option<NodeHandle>,
    pub font: Option<NodeId>,
    pub var_name: Option<String>,
    pub overload_params: std::sync::Arc<Vec<String>>,
    pub unfiltered_ports: HashMap<String, Expr>,
    pub skipped_upstream: HashMap<String, Vec<VarId>>,
    /// True if this node's enclosing structural `\match` guard is currently active (and not synthetic).
    pub active: bool,
    /// True if this node's horizontal geometry transitively depends on `window.scroll_x`.
    pub scroll_x_dependent: bool,
    /// True if this node's vertical geometry transitively depends on `window.scroll_y`.
    pub scroll_y_dependent: bool,
}

impl ResolvedNode {
    /// Formats the overload signature used to construct this component (e.g. `\VStack(width, height)`).
    pub fn overload_signature(&self) -> String {
        format!("\\{}({})", self.name, self.overload_params.join(", "))
    }

    pub fn is_paint_primitive(&self) -> bool {
        self.name == "Rect"
            || self.name == "Line"
            || self.name == "Text"
            || self.name == "Image"
            || self.name == "Link"
            || !self.fragments.is_empty()
            || self.text_content.is_some()
    }

    /// Returns the text span associated with a child node, if any.
    pub fn span_for_node(&self, child_id: NodeId) -> Option<&TextSpan> {
        self.text_spans.iter().find(|s| s.node_id == Some(child_id))
    }
}

/// The final computed layout produced by the DirectedType graph compiler.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ResolvedLayout {
    pub roots: Vec<NodeId>,
    pub nodes: Vec<ResolvedNode>,
    pub values: HashMap<VarId, Value>,
    pub scope_tree: ScopeTree,
    pub graph: Option<std::sync::Arc<VariableGraph>>,
    pub image_assets: std::sync::Arc<crate::compiler::image::ImageAssetStore>,
}

impl ResolvedLayout {
    /// Resolves an anchor URL or path from a given source node.
    pub fn resolve_anchor(&self, from_node: NodeId, target_path: &str) -> Option<(NodeId, ScopeId)> {
        let from_scope = self
            .nodes
            .iter()
            .find(|n| n.id == from_node)
            .and_then(|n| n.scope_id)
            .or_else(|| self.scope_tree.node_to_scope.get(&from_node).copied())
            .unwrap_or(ScopeId::ROOT);
        self.scope_tree.resolve_anchor(from_scope, target_path)
    }
    /// Returns the nodes ordered for rendering (Painter's Algorithm).
    ///
    /// Primitives are sorted primarily by `z` coordinate ascending,
    /// and secondarily by original AST array declaration order.
    pub fn render_order(&self) -> Vec<&ResolvedNode> {
        let mut indexed: Vec<(usize, &ResolvedNode)> = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.active)
            .collect();
        indexed.sort_by(|(idx_a, node_a), (idx_b, node_b)| {
            node_a
                .z
                .partial_cmp(&node_b.z)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| idx_a.cmp(idx_b))
        });
        indexed.into_iter().map(|(_, n)| n).collect()
    }

    pub fn get_node(&self, id: NodeId) -> Option<&ResolvedNode> {
        if let Some(n) = self.nodes.get(id.0) {
            if n.id == id {
                return Some(n);
            }
        }
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Constructs the bubble path (from target up to the root window) for a given node.
    pub fn bubble_path_for_node(&self, target: NodeId) -> Vec<NodeId> {
        let mut bubble_path = Vec::new();
        bubble_path.push(target);

        let mut curr_parent = self.get_node(target).and_then(|n| n.parent);
        let mut visited = std::collections::HashSet::new();
        visited.insert(target);

        let max_depth = self.nodes.len() + 1;
        while let Some(parent_id) = curr_parent {
            if parent_id.is_window() || bubble_path.len() >= max_depth || !visited.insert(parent_id) {
                break;
            }
            bubble_path.push(parent_id);
            curr_parent = self.get_node(parent_id).and_then(|n| n.parent);
        }

        bubble_path
    }

    pub fn get_by_handle(&self, handle: NodeHandle) -> Option<&ResolvedNode> {
        self.nodes.iter().find(|n| n.handle == Some(handle))
    }

    pub fn find_by_key(&self, parent: Option<NodeId>, key: &ComponentKey) -> Option<&ResolvedNode> {
        let matches_key = |n: &&ResolvedNode| {
            if let Some(expected_parent) = parent {
                if n.parent != Some(expected_parent) {
                    return false;
                }
            }
            n.key.as_ref() == Some(key)
        };
        self.nodes
            .iter()
            .find(|n| n.active && matches_key(n))
            .or_else(|| self.nodes.iter().find(matches_key))
    }

    pub fn get_value(&self, node_id: NodeId, port: &str) -> Option<&Value> {
        self.values.get(&VarId::new(node_id, port)).or_else(|| {
            self.get_node(node_id).and_then(|n| {
                n.properties.get(port).or_else(|| {
                    n.font.and_then(|fid| self.values.get(&VarId::new(fid, port)))
                })
            })
        })
    }

    /// Returns a human-friendly display label for a node (e.g. "reader_pane", "\Link#12", or "window").
    pub fn node_display_label(&self, id: NodeId) -> String {
        if id.is_window() {
            "window".to_string()
        } else if id.is_page() {
            "page".to_string()
        } else if let Some(node) = self.get_node(id) {
            if let Some(var) = &node.var_name {
                var.clone()
            } else if let Some(key) = &node.key {
                format!("\\{}#{}", node.name, key.format_key())
            } else if let Some(Value::String(id_val)) = node.properties.get("id") {
                format!("\\{}#{}", node.name, id_val)
            } else {
                format!("\\{}#{}", node.name, id.0)
            }
        } else {
            id.canonical_name()
        }
    }

    /// Returns the cumulative scroll offset `(scroll_x, scroll_y)` for a clip chain.
    pub fn clip_scroll_offset(&self, clip_id: Option<NodeId>) -> (f64, f64) {
        let mut total_x = 0.0;
        let mut total_y = 0.0;
        let mut curr = clip_id;
        let mut visited = std::collections::HashSet::new();
        let mut depth = 0;

        while let Some(id) = curr {
            if id.is_window() || depth >= 64 || !visited.insert(id) {
                break;
            }
            depth += 1;

            if let Some(sx) = self.get_value(id, "scroll_x").and_then(|v| v.as_f64()) {
                total_x += sx;
            }
            if let Some(sy) = self.get_value(id, "scroll_y").and_then(|v| v.as_f64()) {
                total_y += sy;
            }

            curr = self
                .get_value(id, "up")
                .and_then(|v| v.as_node())
                .filter(|up_id| !up_id.is_window());
        }

        (total_x, total_y)
    }

    /// Validates whether a point is within all active clip boundaries for a given clip ID.
    pub fn clip_chain_contains(&self, clip_id: Option<NodeId>, point: Point) -> bool {
        let mut curr = clip_id;
        let mut visited = std::collections::HashSet::new();
        let mut depth = 0;

        while let Some(id) = curr {
            if id.is_window() || depth >= 64 || !visited.insert(id) {
                break;
            }
            depth += 1;

            if let Some(box_id) = self.get_value(id, "box").and_then(|v| v.as_node()) {
                if !box_id.is_window() {
                    let get_box_val = |port: &str| -> f64 {
                        self.get_value(box_id, port)
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0)
                    };
                    let x = get_box_val("x");
                    let y = get_box_val("y");
                    let w = get_box_val("width");
                    let h = get_box_val("height");
                    let radii = self
                        .get_node(box_id)
                        .map(|n| extract_corner_radii(&n.properties))
                        .unwrap_or((0.0, 0.0, 0.0, 0.0));

                    let clip_rect = Rect::new(x, y, w, h);
                    if !rounded_rect_radii_contains(&clip_rect, radii, point) {
                        return false;
                    }
                }
            }

            curr = self
                .get_value(id, "up")
                .and_then(|v| v.as_node())
                .filter(|up_id| !up_id.is_window());
        }

        true
    }

    /// Queries the topmost visual element at the given logical coordinate.
    ///
    /// Evaluates in Reverse Painter's Order (descending `z`, reverse AST order),
    /// strictly enforcing active hardware `\Clip` boundaries and corner radii.
    pub fn hit_test(&self, point: Point) -> Option<HitTestResult> {
        for node in self.render_order().into_iter().rev() {
            // Only visual paint primitives can be directly hit
            if !node.is_paint_primitive() {
                continue;
            }

            // Exclude primitives with non-positive dimensions
            if node.rect.width <= 0.0 || node.rect.height <= 0.0 {
                continue;
            }

            // Check if point is outside active clip boundary
            if !self.clip_chain_contains(node.clip, point) {
                continue;
            }

            // Map screen coordinate to static node space by adding active clip scroll offset
            let (sx, sy) = self.clip_scroll_offset(node.clip);
            let test_point = Point::new(point.x + sx, point.y + sy);

            // Check primitive geometry
            if !node.fragments.is_empty() {
                let hits_fragment = node.fragments.iter().any(|frag| {
                    test_point.x >= frag.x && test_point.x <= frag.x + frag.width
                        && test_point.y >= frag.y && test_point.y <= frag.y + frag.height
                });
                if !hits_fragment {
                    continue;
                }
            } else {
                if !node.rect.contains_point(test_point) {
                    continue;
                }
                let radii = extract_corner_radii(&node.properties);
                if !rounded_rect_radii_contains(&node.rect, radii, test_point) {
                    continue;
                }
            }

            let bubble_path = self.bubble_path_for_node(node.id);

            let local_point = Point::new(test_point.x - node.rect.x, test_point.y - node.rect.y);

            return Some(HitTestResult {
                target: node.id,
                global_point: point,
                local_point,
                bubble_path,
            });
        }

        None
    }

    /// Formats the resolved layout hierarchy into DTML syntax: `\Name(ports) { body }`.
    pub fn format_dom(&self) -> String {
        let mut out = String::new();
        let mut visited = std::collections::HashSet::new();

        for &root_id in &self.roots {
            self.format_node_dtml(root_id, 0, &mut visited, &mut out);
        }

        // Output any unvisited / detached nodes (e.g. from local let bindings)
        let unvisited: Vec<&ResolvedNode> = self
            .nodes
            .iter()
            .filter(|n| !visited.contains(&n.id))
            .collect();

        if !unvisited.is_empty() {
            out.push_str("\n// Detached nodes\n");
            for node in unvisited {
                self.format_node_dtml(node.id, 0, &mut visited, &mut out);
            }
        }

        out
    }

    fn format_node_dtml(
        &self,
        node_id: NodeId,
        depth: usize,
        visited: &mut std::collections::HashSet<NodeId>,
        out: &mut String,
    ) {
        if !visited.insert(node_id) {
            return;
        }

        let node = match self.get_node(node_id) {
            Some(n) => n,
            None => return,
        };

        let indent = "    ".repeat(depth);
        let ports_str = self.format_node_ports(node);

        let has_child_components = !node.children.is_empty();
        let text_trimmed = node.text_content.as_deref().map(str::trim).filter(|s| !s.is_empty());

        if has_child_components {
            // Line break after the brace and before the body if the body contains components
            out.push_str(&format!("{}\\{}({}) {{\n", indent, node.name, ports_str));

            if let Some(text) = text_trimmed {
                out.push_str(&format!("{}    {}\n", indent, text));
            }

            for &child_id in &node.children {
                self.format_node_dtml(child_id, depth + 1, visited, out);
            }

            out.push_str(&format!("{}}}\n", indent));
        } else if let Some(text) = text_trimmed {
            // Body contains only text (no components)
            out.push_str(&format!("{}\\{}({}) {{ {} }}\n", indent, node.name, ports_str, text));
        } else {
            // No body
            out.push_str(&format!("{}\\{}({})\n", indent, node.name, ports_str));
        }
    }

    fn format_node_ports(&self, node: &ResolvedNode) -> String {
        let mut ports = Vec::new();

        if node.name == "Font" {
            if let Some(size) = node.properties.get("size").and_then(|v| v.as_f64()) {
                ports.push(format!("size: {}", format_num(size)));
            }
            if let Some(weight) = node.properties.get("weight").and_then(|v| v.as_f64()) {
                ports.push(format!("weight: {}", format_num(weight)));
            }
            if let Some(family) = node
                .properties
                .get("family")
                .or_else(|| node.properties.get("font"))
                .and_then(|v| v.as_str())
            {
                if !family.is_empty() {
                    ports.push(format!("family: \"{}\"", family));
                }
            }
            if let Some(lh) = node.properties.get("line_height").and_then(|v| v.as_f64()) {
                if node.formulas.has_custom_line_height() {
                    ports.push(format!("line_height: {}", format_num(lh)));
                }
            }
            return ports.join(", ");
        }

        if node.name == "ParagraphStyle" {
            if let Some(align) = node.properties.get("align") {
                ports.push(format!("align: {}", align));
            }
            if let Some(indent) = node.properties.get("indent").and_then(|v| v.as_f64()) {
                ports.push(format!("indent: {}", format_num(indent)));
            }
            return ports.join(", ");
        }

        if node.name == "Clip" {
            if let Some(box_val) = node.properties.get("box").and_then(|v| v.as_node()) {
                let box_str = if box_val.is_window() {
                    "window".to_string()
                } else {
                    format!("__node_{}", box_val.0)
                };
                ports.push(format!("box: {}", box_str));
            }
            if let Some(up_val) = node.properties.get("up").and_then(|v| v.as_node()) {
                let up_str = if up_val.is_window() {
                    "window.clip".to_string()
                } else {
                    format!("__node_{}.clip", up_val.0)
                };
                ports.push(format!("up: {}", up_str));
            }
        } else {
            ports.push(format!("x: {}", format_num(node.rect.x)));
            ports.push(format!("y: {}", format_num(node.rect.y)));
            ports.push(format!("width: {}", format_num(node.rect.width)));
            ports.push(format!("height: {}", format_num(node.rect.height)));
        }

        if node.z != 0.0 {
            ports.push(format!("z: {}", format_num(node.z)));
        }

        if let Some(clip_id) = node.clip {
            if clip_id.is_window() {
                ports.push("clip: window.clip".to_string());
            } else {
                ports.push(format!("clip: __node_{}", clip_id.0));
            }
        }

        if let Some(Value::Color(c) | Value::String(c)) = node.properties.get("color") {
            ports.push(format!("color: {}", c));
        }

        if let Some(radius) = node.properties.get("radius").and_then(|v| v.as_f64()) {
            if radius > 0.0 {
                ports.push(format!("radius: {}", format_num(radius)));
            }
        }

        if let Some(border_w) = node.properties.get("border_width").and_then(|v| v.as_f64()) {
            if border_w > 0.0 {
                ports.push(format!("border_width: {}", format_num(border_w)));
                if let Some(Value::Color(c) | Value::String(c)) = node.properties.get("border_color") {
                    ports.push(format!("border_color: {}", c));
                }
            }
        }

        if let Some(size) = node.properties.get("size").and_then(|v| v.as_f64()) {
            ports.push(format!("size: {}", format_num(size)));
        }

        if let Some(weight) = node.properties.get("weight").and_then(|v| v.as_f64()) {
            ports.push(format!("weight: {}", format_num(weight)));
        }

        let standard_keys = [
            "x", "y", "width", "height", "z", "left", "top", "right", "bottom", "clip", "box", "up",
            "color", "radius", "border_width", "border_color",
            "size", "weight", "text_height", "font", "family", "baseline",
            "cap_height", "x_height", "descent", "ascent", "line_height",
        ];
        let mut extra_keys: Vec<&String> = node
            .properties
            .keys()
            .filter(|k| !standard_keys.contains(&k.as_str()) && !k.starts_with("__"))
            .collect();
        extra_keys.sort();

        for key in extra_keys {
            if let Some(val) = node.properties.get(key) {
                match val {
                    Value::Integer(i) => ports.push(format!("{}: {}", key, i)),
                    Value::Float(n) | Value::Distance(n) | Value::Area(n) => {
                        ports.push(format!("{}: {}", key, format_num(*n)))
                    }
                    Value::Duration(us) => {
                        ports.push(format!(
                            "{}: {}",
                            key,
                            crate::ast::DurationUnit::S.format_micros(*us)
                        ))
                    }
                    Value::Color(c) | Value::String(c) => ports.push(format!("{}: {}", key, c)),
                    Value::Enum { enum_name, variant } => {
                        ports.push(format!("{}: {}.{}", key, enum_name, variant))
                    }
                    Value::Node(id) => {
                        if id.is_window() {
                            ports.push(format!("{}: window", key));
                        } else {
                            ports.push(format!("{}: __node_{}", key, id.0));
                        }
                    }
                    _ => {}
                }
            }
        }

        ports.join(", ")
    }

    /// Prints the formatted DOM tree directly to stdout.
    pub fn print_dom(&self) {
        println!("{}", self.format_dom());
    }
}

fn format_num(n: f64) -> String {
    if (n - n.round()).abs() < 1e-4 {
        format!("{:.0}", n.round())
    } else {
        let s = format!("{:.2}", n);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Projects evaluated variable values back onto the expanded node tree,
/// producing a complete `ResolvedLayout`.
pub fn resolve_layout(
    doc: &ExpandedDocument,
    values: HashMap<VarId, Value>,
) -> ResolvedLayout {
    resolve_layout_with_graph(doc, values, None)
}

pub fn resolve_layout_with_graph(
    doc: &ExpandedDocument,
    values: HashMap<VarId, Value>,
    prebuilt_graph: Option<std::sync::Arc<VariableGraph>>,
) -> ResolvedLayout {
    let mut resolved_nodes = Vec::with_capacity(doc.nodes.len());
    let mut props_by_node: Vec<HashMap<String, Value>> = doc
        .nodes
        .iter()
        .map(|n| HashMap::with_capacity(n.ports.len() + 9))
        .collect();
    for (var_id, val) in &values {
        if let Some(map) = props_by_node.get_mut(var_id.node.0) {
            map.insert(var_id.port.to_string(), val.clone());
        }
    }

    let active_guards = if !doc.match_sites.is_empty() {
        let mut active_arms = vec![0u16; doc.match_sites.len()];
        for (i, site) in doc.match_sites.iter().enumerate() {
            if let Some(val) = values.get(&VarId::new(site.slot_node, "__active_arm")) {
                if let Some(arm) = val.as_i64() {
                    active_arms[i] = arm.max(0) as u16;
                }
            }
        }
        doc.guards
            .iter()
            .map(|g| g.is_active(&active_arms))
            .collect::<Vec<bool>>()
    } else {
        vec![true]
    };

    for (node, properties) in doc.nodes.iter().zip(props_by_node.into_iter()) {
        let get_num = |port: &str| -> f64 {
            properties
                .get(port)
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
        };

        let x = get_num("x");
        let y = get_num("y");
        let width = get_num("width");
        let height = get_num("height");
        let z = get_num("z");

        let clip = properties
            .get("clip")
            .and_then(|v| v.as_node())
            .filter(|id| !id.is_window());

        let formulas = FormulaMap::from_authored(node.authored_ports.clone());

        let font = node
            .font
            .or_else(|| properties.get("font").and_then(|v| v.as_node()));

        let resolved_key = node.key.as_ref().map(|k| {
            let resolved_parts = k
                .parts
                .iter()
                .map(|part| {
                    if let Ok(val) = eval_expr(part, &values) {
                        match val {
                            Value::Integer(i) => Expr::Literal(Literal::Integer(i, part.span())),
                            Value::Float(n) => Expr::Literal(Literal::Float(n, part.span())),
                            Value::Distance(d) => Expr::Literal(Literal::Distance(
                                d,
                                crate::ast::DistanceUnit::Px,
                                part.span(),
                            )),
                            Value::Area(a) => Expr::Literal(Literal::Area(
                                a,
                                crate::ast::DistanceUnit::Px,
                                part.span(),
                            )),
                            Value::Duration(d) => Expr::Literal(Literal::Duration(
                                d,
                                crate::ast::DurationUnit::S,
                                part.span(),
                            )),
                            Value::String(s) => Expr::Literal(Literal::String(s, part.span())),
                            Value::Path(p) => Expr::Literal(Literal::Path(p, part.span())),
                            Value::Bool(b) => Expr::Literal(Literal::Bool(b, part.span())),
                            Value::Color(c) => Expr::Literal(Literal::Color(c, part.span())),
                            Value::Enum { enum_name, variant } => {
                                Expr::Literal(Literal::Enum(enum_name, variant, part.span()))
                            }
                            _ => part.clone(),
                        }
                    } else {
                        part.clone()
                    }
                })
                .collect();
            ComponentKey::new(resolved_parts, k.span)
        });

        let inline_boxes = node
            .inline_boxes
            .iter()
            .map(|ib| {
                let bw = values
                    .get(&VarId::new(ib.node_id, "width"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(ib.width);
                let bh = values
                    .get(&VarId::new(ib.node_id, "height"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(ib.height);
                let b_off = values
                    .get(&VarId::new(ib.node_id, "baseline_offset"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(bh);
                InlineBoxSpan {
                    node_id: ib.node_id,
                    index: ib.index,
                    width: bw,
                    height: bh,
                    baseline_offset: b_off,
                    parent_span_ids: ib.parent_span_ids.clone(),
                }
            })
            .collect();

        let mut event_handlers = node.event_handlers.clone();
        for (port_name, expr) in &node.ports {
            if port_name.starts_with("on_")
                || node.port_types.get(port_name).is_some_and(|t| t == "Handler")
            {
                if matches!(expr, Expr::Ternary(_) | Expr::Paren(_, _)) {
                    if let Some(binding) =
                        crate::compiler::expand::rewrite::extract_event_binding_with_values(
                            port_name,
                            expr,
                            Some(&values),
                        )
                    {
                        event_handlers.insert(port_name.clone(), binding);
                    } else {
                        event_handlers.remove(port_name);
                    }
                }
            }
        }

        resolved_nodes.push(ResolvedNode {
            id: node.id,
            name: node.name.clone(),
            key: resolved_key,
            parent: node.parent,
            children: node.children.clone(),
            rect: Rect::new(x, y, width, height),
            z,
            clip,
            text_content: node.text_content.clone(),
            text_spans: node.text_spans.clone(),
            inline_boxes,
            is_inline_box: node.is_inline_box,
            fragments: Vec::new(),
            anchor_name: node.anchor_name.clone(),
            scope_id: node.scope_id,
            properties,
            state_vars: std::sync::Arc::clone(&node.state_vars),
            env_vars: std::sync::Arc::clone(&node.env_vars),
            event_handlers,
            default_event_handlers: node.default_event_handlers.clone(),
            formulas,
            span: node.span,
            handle: node.handle,
            font,
            var_name: node.var_name.clone(),
            overload_params: std::sync::Arc::clone(&node.overload_params),
            unfiltered_ports: node.unfiltered_ports.clone(),
            skipped_upstream: node.skipped_upstream.clone(),
            active: !node.is_match_slot
                && !node.is_state_host
                && active_guards
                    .get(node.guard.0 as usize)
                    .copied()
                    .unwrap_or(true),
            scroll_x_dependent: false,
            scroll_y_dependent: false,
        });
    }

    let graph = prebuilt_graph.or_else(|| {
        crate::compiler::graph::build_variable_graph(doc)
            .ok()
            .map(std::sync::Arc::new)
    });
    if let Some(ref g) = graph {
        let (sx_nodes, sy_nodes) = g.scroll_dependent_nodes();
        if !sx_nodes.is_empty() || !sy_nodes.is_empty() {
            for rnode in &mut resolved_nodes {
                rnode.scroll_x_dependent = sx_nodes.contains(&rnode.id);
                rnode.scroll_y_dependent = sy_nodes.contains(&rnode.id);
            }
        }
    }
    let mut layout = ResolvedLayout {
        roots: doc.roots.clone(),
        nodes: resolved_nodes,
        values,
        scope_tree: doc.scope_tree.clone(),
        graph,
        image_assets: std::sync::Arc::clone(&doc.image_assets),
    };

    project_inline_fragments(&mut layout);

    layout
}

/// Updates an existing `ResolvedLayout` in-place using newly computed values for dirty/changed variables.
pub fn update_resolved_layout(
    layout: &mut ResolvedLayout,
    doc: &ExpandedDocument,
    changed_vars: &std::collections::HashSet<VarId>,
) {
    if changed_vars.is_empty() {
        return;
    }

    let mut vars_by_node: HashMap<NodeId, Vec<&VarId>> = HashMap::new();
    for var_id in changed_vars {
        vars_by_node.entry(var_id.node).or_default().push(var_id);
    }

    let mut needs_inline_projection = false;

    for (&node_id, node_vars) in &vars_by_node {
        let Some(node) = layout.nodes.get_mut(node_id.0) else {
            continue;
        };
        if node.text_content.is_some()
            || !node.text_spans.is_empty()
            || !node.inline_boxes.is_empty()
            || node.is_inline_box
            || !node.fragments.is_empty()
            || node.name == "Font"
            || node.name == "ParagraphStyle"
        {
            needs_inline_projection = true;
        }

        for &var_id in node_vars {
            if let Some(val) = layout.values.get(var_id) {
                node.properties.insert(var_id.port.to_string(), val.clone());
            }
        }

        let get_num = |props: &HashMap<String, Value>, port: &str| -> f64 {
            props.get(port).and_then(|v| v.as_f64()).unwrap_or(0.0)
        };

        node.rect.x = get_num(&node.properties, "x");
        node.rect.y = get_num(&node.properties, "y");
        node.rect.width = get_num(&node.properties, "width");
        node.rect.height = get_num(&node.properties, "height");
        node.z = get_num(&node.properties, "z");

        node.clip = node
            .properties
            .get("clip")
            .and_then(|v| v.as_node())
            .filter(|id| !id.is_window());

        if let Some(expanded_node) = doc.get_node(node_id) {
            if expanded_node.is_span || expanded_node.is_inline_box {
                needs_inline_projection = true;
            }
            for (port_name, expr) in &expanded_node.ports {
                if port_name.starts_with("on_")
                    || expanded_node
                        .port_types
                        .get(port_name)
                        .is_some_and(|t| t == "Handler")
                {
                    if matches!(expr, Expr::Ternary(_) | Expr::Paren(_, _)) {
                        if let Some(binding) =
                            crate::compiler::expand::rewrite::extract_event_binding_with_values(
                                port_name,
                                expr,
                                Some(&layout.values),
                            )
                        {
                            node.event_handlers.insert(port_name.clone(), binding);
                        } else {
                            node.event_handlers.remove(port_name);
                        }
                    }
                }
            }
        }
    }

    if !doc.match_sites.is_empty() {
        let mut active_arms = vec![0u16; doc.match_sites.len()];
        for (i, site) in doc.match_sites.iter().enumerate() {
            if let Some(val) = layout
                .values
                .get(&VarId::new(site.slot_node, "__active_arm"))
            {
                if let Some(arm) = val.as_i64() {
                    active_arms[i] = arm.max(0) as u16;
                }
            }
        }
        let active_guards: Vec<bool> = doc
            .guards
            .iter()
            .map(|g| g.is_active(&active_arms))
            .collect();
        for (expanded_node, node) in doc.nodes.iter().zip(layout.nodes.iter_mut()) {
            let next_active = !expanded_node.is_match_slot
                && !expanded_node.is_state_host
                && active_guards
                    .get(expanded_node.guard.0 as usize)
                    .copied()
                    .unwrap_or(true);
            if next_active != node.active {
                node.active = next_active;
                if next_active
                    && (node.text_content.is_some()
                        || !node.text_spans.is_empty()
                        || !node.inline_boxes.is_empty()
                        || node.is_inline_box)
                {
                    needs_inline_projection = true;
                }
            }
        }
    }

    for (expanded_node, node) in doc.nodes.iter().zip(layout.nodes.iter_mut()) {
        // Re-evaluate structured component keys if the node has a dynamic key expression
        if let Some(k) = &expanded_node.key {
            if k.parts.iter().any(|p| !matches!(p, Expr::Literal(_))) {
                let resolved_parts = k
                    .parts
                    .iter()
                    .map(|part| {
                        if let Ok(val) = eval_expr(part, &layout.values) {
                            match val {
                                Value::Integer(i) => {
                                    Expr::Literal(Literal::Integer(i, part.span()))
                                }
                                Value::Float(n) => Expr::Literal(Literal::Float(n, part.span())),
                                Value::Distance(d) => Expr::Literal(Literal::Distance(
                                    d,
                                    crate::ast::DistanceUnit::Px,
                                    part.span(),
                                )),
                                Value::Area(a) => Expr::Literal(Literal::Area(
                                    a,
                                    crate::ast::DistanceUnit::Px,
                                    part.span(),
                                )),
                                Value::Duration(d) => Expr::Literal(Literal::Duration(
                                    d,
                                    crate::ast::DurationUnit::S,
                                    part.span(),
                                )),
                                Value::String(s) => Expr::Literal(Literal::String(s, part.span())),
                                Value::Bool(b) => Expr::Literal(Literal::Bool(b, part.span())),
                                Value::Color(c) => Expr::Literal(Literal::Color(c, part.span())),
                                Value::Enum { enum_name, variant } => {
                                    Expr::Literal(Literal::Enum(enum_name, variant, part.span()))
                                }
                                _ => part.clone(),
                            }
                        } else {
                            part.clone()
                        }
                    })
                    .collect();
                node.key = Some(ComponentKey::new(resolved_parts, k.span));
            }
        }
    }

    if needs_inline_projection {
        project_inline_fragments(layout);
    }
}

/// Projects Parley line fragments and post-shaping metrics onto inline child nodes within rich text blocks.
pub fn project_inline_fragments(layout: &mut ResolvedLayout) {
    let text_root_ids: Vec<NodeId> = layout
        .nodes
        .iter()
        .filter(|n| {
            n.active
                && n.text_content.is_some()
                && (n.text_spans.iter().any(|s| s.node_id.is_some() || !s.node_ids.is_empty())
                    || !n.inline_boxes.is_empty())
                && !n
                    .parent
                    .and_then(|pid| layout.nodes.get(pid.0))
                    .is_some_and(|p| p.text_content.is_some())
        })
        .map(|n| n.id)
        .collect();

    for text_id in text_root_ids {
        let text_node_idx = text_id.0;
        if text_node_idx >= layout.nodes.len() {
            continue;
        }

        let (text, font_size, font_weight, font_family, font_italic, font_small_caps, letter_spacing, max_width, line_height, align, indent, para_opts, ox, oy, text_font_id, raw_spans, raw_boxes, has_dynamic_splice) = {
            let n = &layout.nodes[text_node_idx];
            let text_font_id = n
                .font
                .or_else(|| n.properties.get("font").and_then(|v| v.as_node()));
            let fnode = text_font_id.and_then(|fid| layout.nodes.get(fid.0));
            let (resolved_text_opt, resolved_spans, resolved_boxes, splice_shifts) =
                crate::compiler::text::resolve_active_rich_text(n, layout);
            let text = resolved_text_opt.unwrap_or_default();
            let font_size = fnode
                .and_then(|f| f.properties.get("size"))
                .and_then(|v| v.as_f64())
                .unwrap_or(16.0);
            let font_weight = fnode
                .and_then(|f| f.properties.get("weight"))
                .and_then(|v| v.as_f64())
                .unwrap_or(400.0);
            let font_family = fnode
                .and_then(|f| f.properties.get("family"))
                .and_then(|v| match v {
                    Value::String(s) => Some(s.clone()),
                    _ => None,
                });
            let font_italic = fnode
                .and_then(|f| f.properties.get("italic"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let font_small_caps = fnode
                .and_then(|f| f.properties.get("small_caps"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let letter_spacing = fnode
                .and_then(|f| f.properties.get("letter_spacing"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let max_width = if n.rect.width > 0.0 && n.formulas.has_constrained_width() {
                Some(n.rect.width)
            } else {
                None
            };
            let line_height = fnode
                .filter(|f| f.formulas.has_custom_line_height())
                .and_then(|f| f.properties.get("line_height"))
                .and_then(|v| v.as_f64())
                .filter(|&h| h > 0.0);
            let align = n
                .properties
                .get("align")
                .and_then(|v| v.as_str().map(|s| s.to_string()));
            let indent = n
                .properties
                .get("indent")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let para_opts =
                crate::compiler::text::ParagraphLayoutOptions::from_node_properties(&n.properties);
            let start_at = n
                .properties
                .get("start_at")
                .and_then(|v| v.as_str());
            let y_offset = crate::compiler::text::text_y_offset(
                font_size,
                font_weight,
                font_family.as_deref(),
                start_at,
            );
            (
                text,
                font_size,
                font_weight,
                font_family,
                font_italic,
                font_small_caps,
                letter_spacing,
                max_width,
                line_height,
                align,
                indent,
                para_opts,
                n.rect.x,
                n.rect.y + y_offset,
                text_font_id,
                resolved_spans,
                resolved_boxes,
                !splice_shifts.is_empty(),
            )
        };

        let inline_boxes: Vec<InlineBoxSpan> = raw_boxes
            .into_iter()
            .map(|ib| {
                let bw = layout
                    .values
                    .get(&VarId::new(ib.node_id, "width"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(ib.width);
                let bh = layout
                    .values
                    .get(&VarId::new(ib.node_id, "height"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(ib.height);
                let b_off = layout
                    .values
                    .get(&VarId::new(ib.node_id, "baseline_offset"))
                    .and_then(|v| v.as_f64())
                    .unwrap_or(bh);
                InlineBoxSpan {
                    node_id: ib.node_id,
                    index: ib.index,
                    width: bw,
                    height: bh,
                    baseline_offset: b_off,
                    parent_span_ids: ib.parent_span_ids.clone(),
                }
            })
            .collect();
        layout.nodes[text_node_idx].inline_boxes = inline_boxes.clone();

        // Refresh each TextSpan's style from evaluated properties of its `node_ids` (outermost to innermost)
        let mut spans = raw_spans;
        let mut child_shifts: std::collections::HashMap<NodeId, f64> = std::collections::HashMap::new();

        for span in &mut spans {
            let mut chain = span.node_ids.clone();
            if chain.is_empty() {
                if let Some(id) = span.node_id {
                    chain.push(id);
                }
            }
            let mut prev_font_id = text_font_id;
            for &span_id in chain.iter().rev() {
                if let Some(snode) = layout.nodes.get(span_id.0) {
                    let font_id = snode
                        .font
                        .or_else(|| snode.properties.get("font").and_then(|v| v.as_node()));
                    if let Some(fid) = font_id {
                        if let Some(fnode) = layout.nodes.get(fid.0) {
                            if let Some(sz) = fnode.properties.get("size").and_then(|v| v.as_f64()) {
                                if sz > 0.0 {
                                    span.style.font_size = Some(sz);
                                }
                            }
                            if let Some(wt) = fnode.properties.get("weight").and_then(|v| v.as_f64()) {
                                if wt > 0.0 {
                                    span.style.font_weight = Some(wt);
                                }
                            }
                            if let Some(fam) = fnode.properties.get("family").and_then(|v| v.as_str()) {
                                if !fam.is_empty() {
                                    span.style.font_family = Some(fam.to_string());
                                }
                            }
                            if Some(fid) != prev_font_id && fnode.formulas.has_custom_color() {
                                if let Some(col) = fnode.properties.get("color").and_then(|v| v.as_str()) {
                                    if !col.is_empty() {
                                        span.style.color = Some(col.to_string());
                                    }
                                }
                            }
                            if let Some(it) = fnode.properties.get("italic").and_then(|v| v.as_bool()) {
                                if it {
                                    span.style.italic = true;
                                }
                            }
                            if Some(fid) != prev_font_id {
                                if let Some(sc) =
                                    fnode.properties.get("small_caps").and_then(|v| v.as_bool())
                                {
                                    span.style.small_caps = Some(sc);
                                }
                            }
                        }
                        prev_font_id = Some(fid);
                    }
                    if let Some(sz) = snode.properties.get("size").and_then(|v| v.as_f64()) {
                        if sz > 0.0 {
                            span.style.font_size = Some(sz);
                        }
                    }
                    if let Some(wt) = snode.properties.get("weight").and_then(|v| v.as_f64()) {
                        if wt > 0.0 {
                            span.style.font_weight = Some(wt);
                        }
                    }
                    if let Some(fam) = snode.properties.get("family").and_then(|v| v.as_str()) {
                        if !fam.is_empty() {
                            span.style.font_family = Some(fam.to_string());
                        }
                    }
                    if let Some(c) = snode
                        .properties
                        .get("current_color")
                        .or_else(|| snode.properties.get("color"))
                        .and_then(|v| v.as_str())
                    {
                        if !c.is_empty() && c != "#00000000" {
                            span.style.color = Some(c.to_string());
                        }
                    }
                    if let Some(bg) = snode
                        .properties
                        .get("current_bg")
                        .or_else(|| snode.properties.get("bg"))
                        .and_then(|v| v.as_str())
                    {
                        if !bg.is_empty() {
                            span.style.bg_color = Some(bg.to_string());
                        }
                    }
                    let outset_both = snode.properties.get("bg_outset").and_then(|v| v.as_f64());
                    if let Some(ox) = snode
                        .properties
                        .get("bg_outset_x")
                        .and_then(|v| v.as_f64())
                        .or(outset_both)
                    {
                        span.style.bg_outset_x = Some(ox);
                    }
                    if let Some(oy) = snode
                        .properties
                        .get("bg_outset_y")
                        .and_then(|v| v.as_f64())
                        .or(outset_both)
                    {
                        span.style.bg_outset_y = Some(oy);
                    }
                    if let Some(br) = snode.properties.get("bg_radius").and_then(|v| v.as_f64()) {
                        span.style.bg_radius = Some(br);
                    }
                    if let Some(u) = snode
                        .properties
                        .get("current_underline")
                        .or_else(|| snode.properties.get("underline"))
                        .and_then(|v| v.as_bool())
                    {
                        span.style.underline = u;
                    }
                    if let Some(it) = snode.properties.get("italic").and_then(|v| v.as_bool()) {
                        span.style.italic = it;
                    }
                    if let Some(sc) = snode.properties.get("small_caps").and_then(|v| v.as_bool()) {
                        span.style.small_caps = Some(sc);
                    }
                    if let Some(bs) = snode.properties.get("baseline_shift").and_then(|v| v.as_f64()) {
                        span.style.baseline_shift = bs;
                        child_shifts.insert(span_id, bs);
                    }
                    if let Some(u) = snode.properties.get("url").and_then(|v| v.as_str()) {
                        span.style.url = Some(u.to_string());
                    }
                }
            }
            for &span_id in &chain {
                child_shifts.entry(span_id).or_insert(span.style.baseline_shift);
            }
        }

        for (dst, src) in layout.nodes[text_node_idx]
            .text_spans
            .iter_mut()
            .zip(spans.iter())
        {
            dst.style = src.style.clone();
        }
        let _ = has_dynamic_splice;

        let child_metrics = crate::compiler::text::compute_span_fragments_with_options(
            &text,
            font_size,
            font_weight,
            font_family.as_deref(),
            letter_spacing,
            max_width,
            line_height,
            align.as_deref(),
            indent,
            font_italic,
            font_small_caps,
            &spans,
            &inline_boxes,
            &child_shifts,
            ox,
            oy,
            &para_opts,
        );

        for (child_id, metrics) in child_metrics {
            let span_style = spans
                .iter()
                .find(|s| s.node_id == Some(child_id) || s.node_ids.contains(&child_id))
                .map(|s| &s.style);

            if let Some(child_node) = layout.nodes.get_mut(child_id.0) {
                child_node.fragments = metrics.fragments;

                if child_id != text_id {
                    let union_rect = metrics.rect;
                    child_node.rect = union_rect;

                    child_node.properties.insert("x".to_string(), Value::Distance(union_rect.x));
                    child_node.properties.insert("y".to_string(), Value::Distance(union_rect.y));
                    child_node.properties.insert("width".to_string(), Value::Distance(union_rect.width));
                    child_node.properties.insert("height".to_string(), Value::Distance(union_rect.height));
                    child_node.properties.insert("baseline".to_string(), Value::Distance(metrics.baseline));
                    child_node.properties.insert("left".to_string(), Value::Distance(union_rect.x));
                    child_node.properties.insert("top".to_string(), Value::Distance(union_rect.y));
                    child_node.properties.insert("right".to_string(), Value::Distance(union_rect.x + union_rect.width));
                    child_node.properties.insert("bottom".to_string(), Value::Distance(union_rect.y + union_rect.height));

                    layout.values.insert(VarId::new(child_id, "x"), Value::Distance(union_rect.x));
                    layout.values.insert(VarId::new(child_id, "y"), Value::Distance(union_rect.y));
                    layout.values.insert(VarId::new(child_id, "width"), Value::Distance(union_rect.width));
                    layout.values.insert(VarId::new(child_id, "height"), Value::Distance(union_rect.height));
                    layout.values.insert(VarId::new(child_id, "baseline"), Value::Distance(metrics.baseline));
                    layout.values.insert(VarId::new(child_id, "left"), Value::Distance(union_rect.x));
                    layout.values.insert(VarId::new(child_id, "top"), Value::Distance(union_rect.y));
                    layout.values.insert(VarId::new(child_id, "right"), Value::Distance(union_rect.x + union_rect.width));
                    layout.values.insert(VarId::new(child_id, "bottom"), Value::Distance(union_rect.y + union_rect.height));
                }

                if let Some(style) = span_style {
                    if let Some(ref u) = style.url {
                        child_node.properties.insert("url".to_string(), Value::String(u.clone()));
                        layout.values.insert(VarId::new(child_id, "url"), Value::String(u.clone()));
                    }
                    if let Some(ref c) = style.cursor {
                        let c_str = match c {
                            CursorKind::Pointer => "Pointer",
                            CursorKind::Default => "Default",
                            CursorKind::Text => "Text",
                        };
                        child_node.properties.insert("cursor".to_string(), Value::String(c_str.to_string()));
                    }
                }
            }
        }
    }
}
