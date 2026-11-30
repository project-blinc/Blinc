//! Retain glass and its backdrop scope in native visual groups.
use super::GpuPaintContext;
use crate::primitives::{DynamicImage, GpuGlassPrimitive, LayerCommand};
use blinc_core::{LayerConfig, Rect};

/// A recorded glass draw with owned clips and a tight retained-image footprint.
///
/// `GpuPaintContext` creates this command from glass brushes inside an accepted
/// glass layer. Element builders use `.glass()` or `.effect(GlassMaterial)`;
/// they do not need to construct this record or set its sampling scope.
#[derive(Clone, Debug)]
pub struct GroupGlass {
    /// Sample prior paint inside the enclosing glass owner's isolation when true.
    /// First-level panels use false to retain the prepared frame backdrop.
    /// This is CPU command metadata, not a GPU instance field.
    pub nested: bool,
    pub primitive: GpuGlassPrimitive,
    pub paint: DynamicImage,
    pub frame_size: (u32, u32),
}

impl GroupGlass {
    /// The command that draws `primitive` under `paint`, the clips of the whole frame at that
    /// place, kept to the pixels the glass and its shadow reach. `None` when none are in the
    /// frame.
    pub(crate) fn placed(
        primitive: GpuGlassPrimitive,
        nested: bool,
        mut paint: DynamicImage,
        frame_size: (u32, u32),
    ) -> Option<Self> {
        let [x, y, w, h] = primitive.bounds;
        let blur = primitive.params2[2] * 3.0 + 2.0;
        let dx = f32::from_bits(primitive.type_info[1]).abs();
        let dy = f32::from_bits(primitive.type_info[2]).abs();
        let min = [
            (x - blur - dx).floor().max(0.0),
            (y - blur - dy).floor().max(0.0),
        ];
        let max = [
            (x + w + blur + dx).ceil().min(frame_size.0 as f32),
            (y + h + blur + dy).ceil().min(frame_size.1 as f32),
        ];
        if max[0] <= min[0] || max[1] <= min[1] {
            return None;
        }
        paint.dest = Rect::new(min[0], min[1], max[0] - min[0], max[1] - min[1]);
        Some(Self {
            nested,
            primitive,
            paint,
            frame_size,
        })
    }
}

impl GpuPaintContext<'_> {
    /// Enable retained glass for backdrop-aware ordered dispatch.
    pub fn enable_glass_layers(&mut self) {
        self.glass_layers = true;
    }

    pub(super) fn begin_glass_layer(&mut self, id: u64, config: LayerConfig) -> bool {
        if !self.glass_layers || !self.emit_foreground() {
            return false;
        }
        // Glass samples what was painted before it, so it keeps its place in the paint order.
        // Moving glass samples what is under it wherever it is, and goes where it is moved.
        let moving = self.moving_glass_depth == Some(self.motion_subtree_depth);
        let dynamic = std::mem::replace(&mut self.moving_groups_dynamic, moving);
        let layer = config.id;
        let began = self.begin_cross_stream_layer(id, config);
        self.moving_groups_dynamic = dynamic;
        if !began {
            return false;
        }
        self.layer_stack.last_mut().unwrap().captures_glass = true;
        if moving && let Some(layer) = layer {
            self.active_batch_mut().add_moving_glass(id, layer);
        }
        true
    }

    pub(super) fn capture_group_glass(
        &mut self,
        primitive: GpuGlassPrimitive,
        nested: bool,
    ) -> bool {
        if !self.emit_foreground() || !self.layer_stack.iter().any(|s| s.captures_glass) {
            return false;
        }
        let Some(paint) = self.group_gpu_paint() else {
            return true;
        };
        let frame_size = (self.viewport.width as u32, self.viewport.height as u32);
        let Some(glass) = GroupGlass::placed(primitive, nested, paint, frame_size) else {
            return true;
        };
        self.active_batch_mut()
            .push_foreground_layer_command(LayerCommand::Glass(Box::new(glass)));
        true
    }
}
