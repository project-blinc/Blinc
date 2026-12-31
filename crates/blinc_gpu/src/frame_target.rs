//! Where a window's frame is painted. Painting copies from and into the texture it draws, and
//! some surfaces, OpenGL's among them, take only render attachments: there the frame is painted
//! into a texture of its own, which a last pass draws into the surface.

use crate::shaders_russl::present;

/// The usages a frame is painted with.
const PAINT: wgpu::TextureUsages = wgpu::TextureUsages::RENDER_ATTACHMENT
    .union(wgpu::TextureUsages::COPY_SRC)
    .union(wgpu::TextureUsages::COPY_DST);

/// The texture each frame of one window is painted into. For every surface image, paint into
/// [`Self::paint_texture`], then call [`Self::finish`] before presenting.
pub struct FrameTarget {
    own: Option<OwnTexture>,
}

impl FrameTarget {
    /// For a surface in `format` that offers the usages in `offered`.
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        offered: wgpu::TextureUsages,
    ) -> Self {
        let own = (!offered.contains(PAINT)).then(|| OwnTexture::new(device, format));
        if own.is_some() {
            tracing::info!("The surface offers {offered:?}: frames are painted off it");
        }
        Self { own }
    }

    /// The usages to configure the surface with.
    pub fn surface_usage(&self) -> wgpu::TextureUsages {
        match self.own {
            Some(_) => wgpu::TextureUsages::RENDER_ATTACHMENT,
            None => PAINT,
        }
    }

    /// The texture to paint the frame of the surface image `surface` into.
    pub fn paint_texture(
        &mut self,
        device: &wgpu::Device,
        surface: &wgpu::Texture,
    ) -> wgpu::Texture {
        match &mut self.own {
            None => surface.clone(),
            Some(own) => own.sized(device, surface.size()),
        }
    }

    /// Puts the painted frame into `surface`, where it was painted elsewhere.
    pub fn finish(&self, device: &wgpu::Device, queue: &wgpu::Queue, surface: &wgpu::Texture) {
        if let Some(own) = &self.own {
            own.draw(device, queue, surface);
        }
    }
}

struct OwnTexture {
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    /// The painted texture, at the size of the last surface image, and its binding.
    painted: Option<(wgpu::Texture, wgpu::BindGroup)>,
}

impl OwnTexture {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Frame Present Shader"),
            source: wgpu::ShaderSource::Wgsl(present::WGSL.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Frame Present Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Frame Present Pipeline Layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Frame Present Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            format,
            layout,
            pipeline,
            painted: None,
        }
    }

    fn sized(&mut self, device: &wgpu::Device, size: wgpu::Extent3d) -> wgpu::Texture {
        if let Some((texture, _)) = &self.painted
            && texture.size() == size
        {
            return texture.clone();
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Painted Frame"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: PAINT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Frame Present Binding"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        self.painted = Some((texture.clone(), binding));
        texture
    }

    fn draw(&self, device: &wgpu::Device, queue: &wgpu::Queue, surface: &wgpu::Texture) {
        let Some((_, binding)) = &self.painted else {
            return;
        };
        let view = surface.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Frame Present Encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                multiview_mask: None,
                label: Some("Frame Present Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, binding, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
mod tests {
    use super::{FrameTarget, PAINT};

    const SIZE: wgpu::Extent3d = wgpu::Extent3d {
        width: 64,
        height: 4,
        depth_or_array_layers: 1,
    };

    fn surface(device: &wgpu::Device) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Surface Stand-In"),
            size: SIZE,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    fn pixels(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> Vec<u8> {
        let row = SIZE.width * 4;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * SIZE.height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            SIZE,
        );
        queue.submit([encoder.finish()]);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.expect("mapped"));
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("polled");
        buffer
            .slice(..)
            .get_mapped_range()
            .expect("a mapped range")
            .to_vec()
    }

    #[test]
    fn a_frame_painted_off_the_surface_arrives_in_it_unchanged() {
        let Some((device, queue)) = crate::parity_harness::device() else {
            return;
        };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut target = FrameTarget::new(&device, format, wgpu::TextureUsages::RENDER_ATTACHMENT);
        assert_eq!(
            target.surface_usage(),
            wgpu::TextureUsages::RENDER_ATTACHMENT
        );
        let surface = surface(&device);
        let painted = target.paint_texture(&device, &surface);
        assert_ne!(painted, surface);
        // Every texel its own value, so a flip or an offset shows.
        let frame: Vec<u8> = (0..SIZE.width * SIZE.height)
            .flat_map(|i| [i as u8, (i / 64) as u8 * 60, 255 - i as u8, 200])
            .collect();
        queue.write_texture(
            painted.as_image_copy(),
            &frame,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIZE.width * 4),
                rows_per_image: None,
            },
            SIZE,
        );
        target.finish(&device, &queue, &surface);
        assert_eq!(pixels(&device, &queue, &surface), frame);
    }

    #[test]
    fn a_surface_that_can_be_copied_is_painted_directly() {
        let Some((device, _)) = crate::parity_harness::device() else {
            return;
        };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut target = FrameTarget::new(&device, format, PAINT);
        assert_eq!(target.surface_usage(), PAINT);
        let surface = surface(&device);
        assert_eq!(target.paint_texture(&device, &surface), surface);
    }
}
