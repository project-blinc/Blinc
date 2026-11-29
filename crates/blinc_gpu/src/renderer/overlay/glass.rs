//! Render tight glass surfaces while retaining screen-space backdrop coordinates.
use super::GpuRenderer;
use crate::primitives::DynamicImage;
use crate::primitives::RetainedImage;
use crate::{GpuImageInstance, PrimitiveBatch, paint::GroupGlass};
use std::sync::Arc;

impl GpuRenderer {
    pub(super) fn draw_group_glass(
        &mut self,
        target: &wgpu::TextureView,
        backdrop: &wgpu::TextureView,
        glass: &GroupGlass,
        origin: [f32; 2],
    ) {
        if glass.paint.opacity <= 0.0 || glass.frame_size.0 == 0 || glass.frame_size.1 == 0 {
            return;
        }
        // Glass that its group leaves as it is draws onto the target in one pass.
        if leaves_whole(&glass.paint) {
            let mut batch = PrimitiveBatch::new();
            batch.glass_primitives.push(glass.primitive);
            let frame = [glass.frame_size.0 as f32, glass.frame_size.1 as f32];
            self.render_glass_at(target, backdrop, &batch, frame, origin, true);
            return;
        }
        let rect = glass.paint.dest;
        let size = (rect.width() as u32, rect.height() as u32);
        let viewport = self.viewport_size;
        let texture = self
            .layer_texture_cache
            .acquire_exact(&self.device, size, false);
        let straight = self
            .layer_texture_cache
            .acquire_exact(&self.device, size, false);
        self.viewport_size = size;
        self.clear_target(&texture.view, wgpu::Color::TRANSPARENT);
        let mut batch = PrimitiveBatch::new();
        batch.glass_primitives.push(glass.primitive);
        self.render_glass_at(
            &texture.view,
            backdrop,
            &batch,
            [glass.frame_size.0 as f32, glass.frame_size.1 as f32],
            [rect.x(), rect.y()],
            true,
        );
        self.ensure_overlay_alpha();
        self.overlay_alpha.as_ref().unwrap().straighten(
            &self.device,
            (&self.uploads, &self.queue),
            &self.bind_group_layouts.composite,
            &self.path_image_sampler,
            &texture,
            &straight,
        );
        self.viewport_size = viewport;
        let mut image = glass.paint.clone();
        image.width = size.0;
        image.height = size.1;
        image.retained = Some(Arc::new(RetainedImage {
            view: straight.view.clone(),
            style: GpuImageInstance::default(),
        }));
        self.render_dynamic_image_at(target, &image, origin);
        self.layer_texture_cache.release(texture);
        self.layer_texture_cache.release(straight);
    }
}

/// Whether compositing `paint` would change none of the pixels it covers: full opacity, no
/// transform or shape, and a clip that holds all of `paint.dest`.
fn leaves_whole(paint: &DynamicImage) -> bool {
    if paint.opacity != 1.0
        || paint.corner_radius != 0.0
        || paint.transform != [1.0, 0.0, 0.0, 1.0]
        || !paint.clip_aux.is_empty()
    {
        return false;
    }
    let [x, y, width, height] = paint.clip_bounds;
    if x <= -9999.0 {
        return true;
    }
    // A pixel inside the clip's edge, which is soft.
    let (left, top) = (x + 1.0, y + 1.0);
    let (right, bottom) = (x + width - 1.0, y + height - 1.0);
    let radius = paint.clip_radius.into_iter().fold(0.0, f32::max);
    let inside = |inset_x: f32, inset_y: f32| {
        paint.dest.x() >= left + inset_x
            && paint.dest.y() >= top + inset_y
            && paint.dest.x() + paint.dest.width() <= right - inset_x
            && paint.dest.y() + paint.dest.height() <= bottom - inset_y
    };
    // Clear of the rounded corners: between them across, or between them down.
    inside(radius, 0.0) || inside(0.0, radius)
}

#[cfg(test)]
mod tests {
    use super::*;
    use blinc_core::Rect;

    fn paint(dest: Rect) -> DynamicImage {
        DynamicImage {
            paint_order: None,
            retained: None,
            data: Vec::new(),
            width: 0,
            height: 0,
            dest,
            transform: [1.0, 0.0, 0.0, 1.0],
            opacity: 1.0,
            corner_radius: 0.0,
            clip_bounds: [0.0, 0.0, 200.0, 100.0],
            clip_radius: [20.0; 4],
            clip_aux: Vec::new(),
            node_ordinal: 0,
            node_slot: None,
            shape_from: None,
            clip_from: None,
        }
    }

    #[test]
    fn a_clip_leaves_glass_whole_only_clear_of_its_edge_and_corners() {
        // Between the corners across, and between them down.
        assert!(leaves_whole(&paint(Rect::new(30.0, 2.0, 140.0, 96.0))));
        assert!(leaves_whole(&paint(Rect::new(2.0, 30.0, 196.0, 40.0))));
        // Into a corner, over the edge, and on the soft pixel.
        assert!(!leaves_whole(&paint(Rect::new(5.0, 5.0, 50.0, 50.0))));
        assert!(!leaves_whole(&paint(Rect::new(30.0, -4.0, 40.0, 40.0))));
        assert!(!leaves_whole(&paint(Rect::new(30.0, 0.0, 40.0, 40.0))));
        let mut faded = paint(Rect::new(30.0, 2.0, 40.0, 40.0));
        faded.opacity = 0.5;
        assert!(!leaves_whole(&faded));
    }
}
