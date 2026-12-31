//! Render tight glass surfaces while retaining screen-space backdrop coordinates.
use super::GpuRenderer;
use crate::primitives::DynamicImage;
use crate::primitives::RetainedImage;
use crate::renderer::glass::GlassClip;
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
        // Glass that its group does no more to than clip draws onto the target in one pass.
        if only_clips(&glass.paint) {
            let [_, _, width, height] = glass.paint.clip_bounds;
            if width <= 0.0 || height <= 0.0 {
                return;
            }
            let mut batch = PrimitiveBatch::new();
            batch.glass_primitives.push(glass.primitive);
            let frame = [glass.frame_size.0 as f32, glass.frame_size.1 as f32];
            let clip = GlassClip::Image {
                bounds: glass.paint.clip_bounds,
                radius: glass.paint.clip_radius,
            };
            self.render_glass_at(target, backdrop, &batch, frame, origin, clip);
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
            GlassClip::COMPOSED,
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

/// Whether compositing `paint` would do no more to what it covers than clip it to a rounded
/// rect: full opacity, no transform or shape of its own, and no clip that rows move.
fn only_clips(paint: &DynamicImage) -> bool {
    paint.opacity == 1.0
        && paint.corner_radius == 0.0
        && paint.transform == [1.0, 0.0, 0.0, 1.0]
        && paint.clip_aux.is_empty()
        && paint.node_slot.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::{GlassType, GpuGlassPrimitive, GpuPrimitive};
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

    const SIZE: u32 = 128;

    fn texture(renderer: &GpuRenderer, usage: wgpu::TextureUsages) -> wgpu::Texture {
        renderer.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("group glass test"),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage,
            view_formats: &[],
        })
    }

    /// Stripes of colour, for glass to bend.
    fn stripes() -> PrimitiveBatch {
        let mut batch = PrimitiveBatch::new();
        for n in 0..16 {
            let shade = if n % 2 == 0 { 0.9 } else { 0.1 };
            batch.push(
                GpuPrimitive::rect(n as f32 * 8.0, 0.0, 8.0, SIZE as f32).with_color(
                    shade,
                    0.4,
                    1.0 - shade,
                    1.0,
                ),
            );
        }
        batch
    }

    fn pixels(renderer: &GpuRenderer, texture: &wgpu::Texture) -> Vec<u8> {
        let readback = renderer.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(SIZE * SIZE * 4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = renderer.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(SIZE * 4),
                    rows_per_image: Some(SIZE),
                },
            },
            texture.size(),
        );
        renderer.queue.submit([encoder.finish()]);
        readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        renderer
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .ok();
        readback
            .slice(..)
            .get_mapped_range()
            .expect("a mapped range")
            .to_vec()
    }

    #[test]
    fn glass_clipped_in_one_pass_draws_as_glass_composed_and_then_clipped() {
        let config = crate::RendererConfig {
            texture_format: Some(wgpu::TextureFormat::Rgba8Unorm),
            ..Default::default()
        };
        let Ok(mut renderer) = pollster::block_on(GpuRenderer::new(config)) else {
            eprintln!("no GPU adapter; skipping");
            return;
        };
        renderer.resize(SIZE, SIZE);
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let backdrop = texture(&renderer, attachment | wgpu::TextureUsages::TEXTURE_BINDING);
        let backdrop_view = backdrop.create_view(&Default::default());
        renderer.render_with_clear(&backdrop_view, &stripes(), [0.0, 0.0, 0.0, 1.0]);
        for kind in [GlassType::Simple, GlassType::Regular] {
            let primitive = GpuGlassPrimitive::new(14.0, 12.0, 96.0, 80.0)
                .with_corner_radius(12.0)
                .with_blur(3.0)
                .with_shadow(8.0, 0.5)
                .with_glass_type(kind);
            // A clip that cuts two sides of the glass and rounds the corners between them.
            let mut clipped = paint(Rect::new(0.0, 0.0, 1.0, 1.0));
            clipped.clip_bounds = [24.0, 20.0, 100.0, 104.0];
            clipped.clip_radius = [22.0; 4];
            let mut glass =
                GroupGlass::placed(primitive, false, clipped, (SIZE, SIZE)).expect("on screen");
            let mut draw = |opacity: f32| {
                glass.paint.opacity = opacity;
                let target = texture(&renderer, attachment | wgpu::TextureUsages::COPY_SRC);
                let view = target.create_view(&Default::default());
                renderer.render_with_clear(&view, &stripes(), [0.0, 0.0, 0.0, 1.0]);
                renderer.draw_group_glass(&view, &backdrop_view, &glass, [0.0; 2]);
                pixels(&renderer, &target)
            };
            // Full opacity takes the one pass; a hair under it composes an image first.
            let direct = draw(1.0);
            let composed = draw(0.9999);
            let worst = direct
                .iter()
                .zip(&composed)
                .map(|(a, b)| a.abs_diff(*b))
                .max();
            assert!(worst <= Some(2), "{kind:?}: {worst:?} levels apart");
            // The rounded corner keeps the glass off the stripes there.
            let at = ((24 * SIZE + 28) * 4) as usize;
            let untouched = {
                let target = texture(&renderer, attachment | wgpu::TextureUsages::COPY_SRC);
                let view = target.create_view(&Default::default());
                renderer.render_with_clear(&view, &stripes(), [0.0, 0.0, 0.0, 1.0]);
                pixels(&renderer, &target)
            };
            assert_eq!(direct[at..at + 4], untouched[at..at + 4], "{kind:?}");
            let middle = ((60 * SIZE + 60) * 4) as usize;
            assert_ne!(
                direct[middle..middle + 4],
                untouched[middle..middle + 4],
                "{kind:?}: no glass"
            );
        }
    }

    #[test]
    fn glass_that_a_group_only_clips_needs_no_image_of_its_own() {
        assert!(only_clips(&paint(Rect::new(-30.0, -4.0, 400.0, 400.0))));
        let mut faded = paint(Rect::new(30.0, 2.0, 40.0, 40.0));
        faded.opacity = 0.5;
        assert!(!only_clips(&faded));
        let mut shaped = paint(Rect::new(30.0, 2.0, 40.0, 40.0));
        shaped.clip_aux = vec![[0.0; 4]; 5];
        assert!(!only_clips(&shaped));
    }
}
