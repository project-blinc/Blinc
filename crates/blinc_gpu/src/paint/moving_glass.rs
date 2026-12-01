//! Glass that a binding moves, painted into the dynamic batch so that it can be moved there.
use super::{GpuPaintContext, LayerState};
use blinc_core::BlendMode;

impl LayerState {
    /// Whether this is a group of glass that leaves every pixel painted in it as it is.
    fn passes_through(&self) -> bool {
        self.captures_glass
            && self.config.opacity == 1.0
            && self.config.effects.is_empty()
            && self.config.blend_mode == BlendMode::Normal
            && self.config.transform_3d.is_none()
    }
}

impl GpuPaintContext<'_> {
    /// Let glass that a binding moves be painted into the dynamic batch. For a caller that moves
    /// it there with [`PrimitiveBatch::move_glass`](crate::PrimitiveBatch::move_glass) and draws
    /// that batch over the rest of the frame, which the glass then samples.
    pub fn set_allows_moving_glass(&mut self, on: bool) {
        self.allows_moving_glass = on;
    }

    pub(super) fn begin_moving_glass_subtree(&mut self) {
        let leaves = self.allows_moving_glass
            && self.motion_subtree_depth == 0
            && self.layer_stack.iter().all(LayerState::passes_through);
        if leaves {
            self.motion_subtree_depth = 1;
            self.moving_glass_depth = Some(1);
        } else {
            self.push_motion_subtree();
        }
    }
}
