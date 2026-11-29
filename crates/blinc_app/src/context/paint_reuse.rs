//! Whether what animates leaves the cached paint usable: the gate a window and a headless session
//! share, so what a headless run measures is what a window pays.

use blinc_layout::RenderTree;
use blinc_layout::overlay_state::{overlay_stack, toast_tray};

/// What keeps a frame from reusing the cached paint.
#[derive(Clone, Copy, Debug, Default)]
pub struct PaintBlockers {
    /// A CSS animation or transition that is not carried, baked or retained.
    pub css: bool,
    /// A scroll the rows do not move, or one that moved content painted where it was.
    pub scroll: bool,
    /// A visual, layout or FLIP animation off the rows.
    pub bounds: bool,
    /// An overlay or toast that is new, or that the motion FSM moves.
    pub overlays: bool,
}

impl PaintBlockers {
    /// `css` is [`RenderTree::animation_needs_full_paint`] as it stood once this frame's CSS
    /// animations had ticked and before their values were applied: after that, one that has just
    /// stopped reads as done while its final values are still to be painted.
    pub fn of(tree: &RenderTree, css: bool, scroll_animating: bool) -> Self {
        let overlay_stack_walks = overlay_stack()
            .lock()
            .is_ok_and(|s| s.is_dirty() || s.needs_walk());
        let toast_tray_walks = toast_tray()
            .lock()
            .is_ok_and(|t| t.is_dirty() || t.needs_walk());
        Self {
            css,
            scroll: tree.scroll_paint_stale()
                || (scroll_animating && tree.scroll_off_rows_animating()),
            bounds: tree.has_visual_animations_off_rows()
                || tree.has_active_layout_animations()
                || tree.has_flip_animations_off_rows(),
            overlays: overlay_stack_walks || toast_tray_walks,
        }
    }

    /// Whether anything keeps the frame from reusing the paint.
    pub fn any(&self) -> bool {
        self.css || self.scroll || self.bounds || self.overlays
    }
}
