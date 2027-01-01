//! Shader viewports draw into the target they are given.

use super::{GpuRenderer, RendererConfig};
use crate::primitives::{Sdf3DUniform, Viewport3D};

const SIZE: u32 = 64;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// A shader that paints every pixel of its viewport opaque orange.
const FLAT: &str = "
    @group(0) @binding(0) var<uniform> u: vec4<f32>;
    @vertex fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
        var q = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
        return vec4<f32>(q[i], 0.0, 1.0);
    }
    @fragment fn fs_main() -> @location(0) vec4<f32> {
        return vec4<f32>(1.0 + u.x * 0.0, 0.5, 0.0, 1.0);
    }";

fn renderer() -> Option<GpuRenderer> {
    let config = RendererConfig {
        texture_format: Some(FORMAT),
        ..Default::default()
    };
    let mut r = pollster::block_on(GpuRenderer::new(config)).ok()?;
    r.resize(SIZE, SIZE);
    Some(r)
}

fn read(r: &GpuRenderer, texture: &wgpu::Texture) -> Vec<u8> {
    let device = r.device_arc();
    let queue = r.queue_arc();
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (SIZE * SIZE * 4) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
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
        wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::wait_indefinitely()).ok();
    let pixels = readback
        .slice(..)
        .get_mapped_range()
        .expect("a mapped range")
        .to_vec();
    readback.unmap();
    pixels
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let at = ((y * SIZE + x) * 4) as usize;
    [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
}

#[test]
fn a_shader_viewport_draws_its_pixels() {
    let Some(mut r) = renderer() else { return };
    let texture = r.device_arc().create_texture(&wgpu::TextureDescriptor {
        label: Some("viewport pixels target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let viewport = Viewport3D {
        shader_wgsl: FLAT.to_string(),
        uniforms: Sdf3DUniform::default(),
        bounds: [16.0, 16.0, 32.0, 32.0],
        lights: Vec::new(),
    };
    r.render_sdf_3d_viewports(&view, &[viewport]);

    let pixels = read(&r, &texture);
    assert_eq!(pixel(&pixels, 32, 32), [255, 128, 0, 255], "inside");
    assert_eq!(pixel(&pixels, 4, 4)[3], 0, "outside");
}
