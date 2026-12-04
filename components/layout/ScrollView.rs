// DirectedType Standard Component Library: ScrollView Companion
// Native companion struct providing mousewheel/trackpad scrolling,
// interactive scrollbar clicking/dragging, and programmatic navigation.

use directedtype::prelude::*;

const TRACK_INSET: f64 = 4.0;
const MIN_THUMB_HEIGHT: f64 = 24.0;

#[derive(Debug, Clone, Copy)]
struct ScrollMetrics {
    container_y: f64,
    parent_scroll_y: f64,
    max_scroll_y: f64,
    max_scroll_x: f64,
    has_overflow: bool,
    track_inset: f64,
    thumb_height: f64,
    usable_track: f64,
}

#[derive(Default, Debug, Clone)]
pub struct ScrollView {
    pub scroll_y: f64,
    pub scroll_x: f64,
    pub is_dragging_scrollbar: bool,
    pub scrollbar_hovered: bool,
    pub drag_grab_offset_y: f64,
}

impl ScrollView {
    pub fn new() -> Self {
        Self::default()
    }

    fn scroll_metrics(&self, ctx: &Context<'_>) -> Option<ScrollMetrics> {
        let container = ctx.layout().get_node(ctx.node_id())?;
        let viewport_h = container.rect.height;
        let viewport_w = container.rect.width;
        let (_, parent_scroll_y) = ctx.layout().clip_scroll_offset(container.clip);

        let clip_node = ctx
            .layout()
            .nodes
            .iter()
            .find(|n| n.parent == Some(ctx.node_id()) && n.name == "Clip");

        let (content_h, max_scroll_y, max_scroll_x) = if let Some(clip) = clip_node {
            let mut max_bottom = container.rect.y;
            let mut max_right = container.rect.x;
            for n in &ctx.layout().nodes {
                if n.active && n.clip == Some(clip.id) {
                    max_bottom = max_bottom.max(n.rect.y + n.rect.height);
                    max_right = max_right.max(n.rect.x + n.rect.width);
                }
            }
            let padding = ctx.get_port_distance("padding").unwrap_or(0.0);
            let content_h = (max_bottom + padding - container.rect.y).max(viewport_h).max(0.0);
            let content_w = (max_right + padding - container.rect.x).max(0.0);
            (
                content_h,
                (content_h - viewport_h).max(0.0),
                (content_w - viewport_w).max(0.0),
            )
        } else {
            (viewport_h, f64::INFINITY, f64::INFINITY)
        };

        let has_overflow = content_h > viewport_h + 1.0 && max_scroll_y.is_finite();
        let track_height = (viewport_h - 2.0 * TRACK_INSET).max(1.0);
        let thumb_height = if content_h > 0.0 {
            (track_height * (viewport_h / content_h))
                .max(MIN_THUMB_HEIGHT)
                .min(track_height)
        } else {
            track_height
        };
        let usable_track = (track_height - thumb_height).max(0.0);

        Some(ScrollMetrics {
            container_y: container.rect.y,
            parent_scroll_y,
            max_scroll_y,
            max_scroll_x,
            has_overflow,
            track_inset: TRACK_INSET,
            thumb_height,
            usable_track,
        })
    }

    fn resolve_local_y(&self, event: &Event, metrics: &ScrollMetrics) -> f64 {
        if event.global_point.x != 0.0 || event.global_point.y != 0.0 {
            event.global_point.y - (metrics.container_y - metrics.parent_scroll_y)
        } else {
            event.local_point.y
        }
    }

    fn scroll_y_for_thumb_top(&self, thumb_top_local: f64, metrics: &ScrollMetrics) -> f64 {
        if metrics.usable_track <= 0.0 || metrics.max_scroll_y <= 0.0 {
            return 0.0;
        }
        let ratio = ((thumb_top_local - metrics.track_inset) / metrics.usable_track).clamp(0.0, 1.0);
        (ratio * metrics.max_scroll_y).clamp(0.0, metrics.max_scroll_y)
    }
}

#[component]
impl ScrollView {
    pub fn on_mount(&mut self, ctx: &mut Context<'_>) {
        if let Some(sy) = ctx.get_state_distance("scroll_y") {
            self.scroll_y = sy;
        }
        if let Some(sx) = ctx.get_state_distance("scroll_x") {
            self.scroll_x = sx;
        }
    }

    pub fn on_scroll(&mut self, event: &mut Event, ctx: &mut Context<'_>) -> Result<(), DispatchError> {
        if let EventKind::Scroll { delta_x, delta_y } = event.kind {
            let metrics = match self.scroll_metrics(ctx) {
                Some(m) => m,
                None => return Ok(()),
            };

            let current_scroll_y = ctx.get_state_distance("scroll_y").unwrap_or(self.scroll_y);
            let current_scroll_x = ctx.get_state_distance("scroll_x").unwrap_or(self.scroll_x);

            self.scroll_y = (current_scroll_y.min(metrics.max_scroll_y) - delta_y)
                .clamp(0.0, metrics.max_scroll_y);
            self.scroll_x = (current_scroll_x.min(metrics.max_scroll_x) - delta_x)
                .clamp(0.0, metrics.max_scroll_x);
            ctx.set_state("scroll_y", self.scroll_y);
            ctx.set_state("scroll_x", self.scroll_x);
        }
        Ok(())
    }

    pub fn on_scrollbar_pointer_enter(&mut self, ctx: &mut Context<'_>) -> Result<(), DispatchError> {
        self.scrollbar_hovered = true;
        ctx.set_state("scrollbar_hovered", true);
        Ok(())
    }

    pub fn on_scrollbar_pointer_leave(&mut self, ctx: &mut Context<'_>) -> Result<(), DispatchError> {
        self.scrollbar_hovered = false;
        ctx.set_state("scrollbar_hovered", false);
        Ok(())
    }

    pub fn on_scrollbar_pointer_down(
        &mut self,
        event: &mut Event,
        ctx: &mut Context<'_>,
    ) -> Result<(), DispatchError> {
        if !matches!(event.kind, EventKind::PointerDown { button: MouseButton::Left }) {
            return Ok(());
        }
        let metrics = match self.scroll_metrics(ctx) {
            Some(m) if m.has_overflow => m,
            _ => return Ok(()),
        };

        let local_y = self.resolve_local_y(event, &metrics);
        let current_scroll_y = ctx
            .get_state_distance("scroll_y")
            .unwrap_or(self.scroll_y)
            .clamp(0.0, metrics.max_scroll_y);
        let current_ratio = if metrics.max_scroll_y > 0.0 {
            (current_scroll_y / metrics.max_scroll_y).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let thumb_top = metrics.track_inset + current_ratio * metrics.usable_track;
        let thumb_bottom = thumb_top + metrics.thumb_height;

        if local_y >= thumb_top && local_y <= thumb_bottom {
            // Grabbed the thumb directly: preserve grab offset so dragging tracks 1:1 without jumping.
            self.drag_grab_offset_y = local_y - thumb_top;
            self.scroll_y = current_scroll_y;
        } else {
            // Clicked on the track above or below the thumb: jump thumb center to pointer and begin drag.
            self.drag_grab_offset_y = metrics.thumb_height / 2.0;
            let new_scroll_y =
                self.scroll_y_for_thumb_top(local_y - self.drag_grab_offset_y, &metrics);
            self.scroll_y = new_scroll_y;
            ctx.set_state("scroll_y", new_scroll_y);
        }

        self.is_dragging_scrollbar = true;
        ctx.set_state("scrollbar_dragging", true);
        ctx.capture_pointer();
        Ok(())
    }

    pub fn on_scrollbar_pointer_move(
        &mut self,
        event: &mut Event,
        ctx: &mut Context<'_>,
    ) -> Result<(), DispatchError> {
        if !self.is_dragging_scrollbar {
            return Ok(());
        }
        let metrics = match self.scroll_metrics(ctx) {
            Some(m) if m.has_overflow => m,
            _ => return Ok(()),
        };

        let local_y = self.resolve_local_y(event, &metrics);
        let new_scroll_y = self.scroll_y_for_thumb_top(local_y - self.drag_grab_offset_y, &metrics);
        self.scroll_y = new_scroll_y;
        ctx.set_state("scroll_y", new_scroll_y);
        Ok(())
    }

    pub fn on_scrollbar_pointer_up(
        &mut self,
        event: &mut Event,
        ctx: &mut Context<'_>,
    ) -> Result<(), DispatchError> {
        if self.is_dragging_scrollbar {
            self.is_dragging_scrollbar = false;
            ctx.set_state("scrollbar_dragging", false);
        }

        if self.scrollbar_hovered {
            if let Some(target_node) = ctx.layout().get_node(event.target) {
                let (sx, sy) = ctx.layout().clip_scroll_offset(target_node.clip);
                let test_point = Point::new(event.global_point.x + sx, event.global_point.y + sy);
                if !target_node.rect.contains_point(test_point) {
                    self.scrollbar_hovered = false;
                    ctx.set_state("scrollbar_hovered", false);
                }
            }
        }

        ctx.release_pointer();
        Ok(())
    }
}
