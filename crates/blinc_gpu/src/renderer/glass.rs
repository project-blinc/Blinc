//! Upload native glass instances and bind their current backdrop/clip resources.
use super::glass_backdrop::BackdropBlur;
use super::{CachedGlassResources, GpuRenderer, LayerTexture};
use crate::primitives::{GlassType, GlassUniforms, GpuGlassPrimitive};
use std::ops::Range;

/// What clips a glass draw.
#[derive(Clone, Copy, Debug)]
pub(super) enum GlassClip {
    /// The clip of each primitive.
    Primitive,
    /// The rounded rect clip of the image the glass belongs to, in place of the primitives' own.
    Image { bounds: [f32; 4], radius: [f32; 4] },
}

impl GlassClip {
    /// Nothing in the draw: the clip is applied by the image composed from it.
    pub(super) const COMPOSED: Self = Self::Image {
        bounds: GlassUniforms::NO_IMAGE_CLIP,
        radius: [0.0; 4],
    };
}

pub(super) struct GlassDataTexture {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    height: u32,
}

/// Instances drawn with one pipeline and one backdrop.
struct GlassRun {
    instances: Range<u32>,
    simple: bool,
    binding: usize,
}

/// Glass ready to draw: its runs, what they bind, and the blurred copies of the backdrop those
/// hold, which are given back once the draw is submitted.
#[must_use]
pub(super) struct GlassDraw {
    runs: Vec<GlassRun>,
    bindings: Vec<wgpu::BindGroup>,
    blurred: Vec<LayerTexture>,
}

impl GpuRenderer {
    pub(super) fn prepare_glass_draw(
        &mut self,
        backdrop: &wgpu::TextureView,
        primitives: &[GpuGlassPrimitive],
    ) -> GlassDraw {
        self.prepare_glass_draw_at(
            backdrop,
            primitives,
            [self.viewport_size.0 as f32, self.viewport_size.1 as f32],
            [0.0; 2],
            GlassClip::Primitive,
        )
    }

    pub(super) fn prepare_glass_draw_at(
        &mut self,
        backdrop: &wgpu::TextureView,
        primitives: &[GpuGlassPrimitive],
        sample_size: [f32; 2],
        origin: [f32; 2],
        clip: GlassClip,
    ) -> GlassDraw {
        // What the primitive buffer holds is what is drawn.
        let primitives = if self.has_storage_buffers {
            &primitives[..primitives.len().min(self.config.max_glass_primitives)]
        } else {
            primitives
        };
        if self.cached_glass.is_none() {
            self.cached_glass = Some(CachedGlassResources {
                sampler: self.device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("Glass backdrop sampler"),
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    ..Default::default()
                }),
                data: None,
            });
        }
        let (clip_in_image, image_clip_bounds, image_clip_radius) = match clip {
            GlassClip::Primitive => (0.0, GlassUniforms::NO_IMAGE_CLIP, [0.0; 4]),
            GlassClip::Image { bounds, radius } => (1.0, bounds, radius),
        };
        let texels = backdrop.texture().size();
        let uniforms = GlassUniforms {
            viewport_size: [self.viewport_size.0 as f32, self.viewport_size.1 as f32],
            time: blinc_core::FrameClock::now_secs(),
            clip_in_image,
            sample_size,
            origin,
            image_clip_bounds,
            image_clip_radius,
            backdrop_size: [texels.width as f32, texels.height as f32],
            _padding: [0.0; 2],
        };
        self.uploads.write(
            &self.device,
            &self.queue,
            &self.buffers.glass_uniforms,
            0,
            bytemuck::bytes_of(&uniforms),
        );
        let cached = self.cached_glass.as_mut().unwrap();
        if self.has_storage_buffers {
            if !primitives.is_empty() {
                self.uploads.write(
                    &self.device,
                    &self.queue,
                    &self.buffers.glass_primitives,
                    0,
                    bytemuck::cast_slice(primitives),
                );
            }
        } else {
            let height = (primitives.len() as u32).max(1);
            if cached.data.as_ref().is_none_or(|data| data.height < height) {
                let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("Glass instance data"),
                    size: wgpu::Extent3d {
                        width: 10,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba32Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                let view = texture.create_view(&Default::default());
                cached.data = Some(GlassDataTexture {
                    _texture: texture,
                    view,
                    height,
                });
            }
            if !primitives.is_empty() {
                self.queue.write_texture(
                    cached.data.as_ref().unwrap()._texture.as_image_copy(),
                    bytemuck::cast_slice(primitives),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(160),
                        rows_per_image: Some(height),
                    },
                    wgpu::Extent3d {
                        width: 10,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }

        // One blurred copy of the backdrop for each blur asked for, and for each run of
        // primitives of one pipeline that sample the same one, an entry to draw.
        let mut blurs: Vec<BackdropBlur> = Vec::new();
        let sources: Vec<Option<usize>> = primitives
            .iter()
            .map(|primitive| {
                let blur = BackdropBlur::of(primitive)?;
                let shared = blurs.iter_mut().position(|known| known.merge(&blur));
                Some(shared.unwrap_or_else(|| {
                    blurs.push(blur);
                    blurs.len() - 1
                }))
            })
            .collect();
        let blurred: Vec<LayerTexture> = blurs
            .iter()
            .map(|blur| self.blur_backdrop(backdrop, sample_size, blur))
            .collect();
        // The last entry binds the backdrop as it is.
        let bindings: Vec<wgpu::BindGroup> = blurred
            .iter()
            .map(|texture| &texture.view)
            .chain(std::iter::once(backdrop))
            .map(|view| self.glass_bind_group(view))
            .collect();
        let mut runs: Vec<GlassRun> = Vec::new();
        for (at, (primitive, source)) in primitives.iter().zip(sources).enumerate() {
            let simple = primitive.is_type(GlassType::Simple);
            let binding = source.unwrap_or(blurred.len());
            match runs.last_mut() {
                Some(run) if run.simple == simple && run.binding == binding => {
                    run.instances.end = at as u32 + 1;
                }
                _ => runs.push(GlassRun {
                    instances: at as u32..at as u32 + 1,
                    simple,
                    binding,
                }),
            }
        }
        GlassDraw {
            runs,
            bindings,
            blurred,
        }
    }

    /// Records `draw` into `pass`.
    pub(super) fn draw_glass(&self, pass: &mut wgpu::RenderPass<'_>, draw: &GlassDraw) {
        for run in &draw.runs {
            let pipeline = if run.simple {
                &self.effect_pipelines.simple_glass
            } else {
                &self.effect_pipelines.glass
            };
            pass.set_pipeline(pipeline.as_ref().unwrap());
            pass.set_bind_group(0, &draw.bindings[run.binding], &[]);
            pass.draw(0..6, run.instances.clone());
        }
    }

    /// Gives back the blurred copies of a draw that has been submitted.
    pub(super) fn release_glass(&mut self, draw: GlassDraw) {
        let frame = self.current_frame();
        for texture in draw.blurred {
            self.blur_textures.release(texture, frame);
        }
    }

    fn glass_bind_group(&self, backdrop: &wgpu::TextureView) -> wgpu::BindGroup {
        let cached = self.cached_glass.as_ref().unwrap();
        // Backdrops and auxiliary allocations can change without a viewport resize.
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Glass draw bindings"),
            layout: &self.bind_group_layouts.glass,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.buffers.glass_uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: if self.has_storage_buffers {
                        self.buffers.glass_primitives.as_entire_binding()
                    } else {
                        wgpu::BindingResource::TextureView(&cached.data.as_ref().unwrap().view)
                    },
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(backdrop),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&cached.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: if self.has_storage_buffers {
                        self.buffers.aux_data.as_entire_binding()
                    } else {
                        wgpu::BindingResource::TextureView(
                            self.buffers
                                .aux_data_view
                                .as_ref()
                                .expect("DT auxiliary texture"),
                        )
                    },
                },
            ],
        })
    }
}
