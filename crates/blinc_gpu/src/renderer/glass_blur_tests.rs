//! The backdrop glass blurs: close to an exact Gaussian where it lies, on textures that are kept.

use super::{GpuRenderer, RendererConfig};
use crate::primitives::{GlassType, GpuGlassPrimitive, PrimitiveBatch};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

type Size = (u32, u32);

fn renderer() -> Option<GpuRenderer> {
    let config = RendererConfig {
        texture_format: Some(FORMAT),
        ..Default::default()
    };
    pollster::block_on(GpuRenderer::new(config)).ok()
}

fn texture(r: &GpuRenderer, (width, height): Size, usage: wgpu::TextureUsages) -> wgpu::Texture {
    r.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glass blur test"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage,
        view_formats: &[],
    })
}

/// Stripes, a disc and a hard edge near the bottom and the right, where a shrunk copy reaches
/// past the backdrop.
fn content((width, height): Size) -> Vec<u8> {
    let mut bytes = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let disc = (x as f32 - width as f32 * 0.7).hypot(y as f32 - height as f32 * 0.4)
                < height as f32 * 0.2;
            let colour = if y > height * 4 / 5 || x > width * 9 / 10 {
                [240, 240, 200, 255]
            } else if disc {
                [220, 40, 40, 255]
            } else if (x / 24) % 2 == 0 {
                [255, 255, 255, 255]
            } else {
                [10, 20, 60, 255]
            };
            bytes.extend_from_slice(&colour);
        }
    }
    bytes
}

fn backdrop(r: &GpuRenderer, size: Size) -> wgpu::Texture {
    let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    let held = texture(r, size, usage);
    r.queue.write_texture(
        held.as_image_copy(),
        &content(size),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.0 * 4),
            rows_per_image: None,
        },
        held.size(),
    );
    r.queue.submit([]);
    held
}

/// Glass over the whole of a frame that shows its backdrop as it blurs it.
fn pane((width, height): Size, blur: f32) -> PrimitiveBatch {
    let mut batch = PrimitiveBatch::new();
    batch.glass_primitives.push(
        GpuGlassPrimitive::new(-20.0, -20.0, width as f32 + 40.0, height as f32 + 40.0)
            .with_blur(blur)
            .with_tint(0.0, 0.0, 0.0, 0.0)
            .with_glass_type(GlassType::Simple),
    );
    batch
}

fn draw(r: &mut GpuRenderer, backdrop: &wgpu::Texture, frame: Size, blur: f32) -> Vec<u8> {
    r.resize(frame.0, frame.1);
    let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
    let target = texture(r, frame, usage);
    let view = target.create_view(&Default::default());
    let behind = backdrop.create_view(&Default::default());
    r.render_glass(&view, &behind, &pane(frame, blur));
    let row = (frame.0 * 4).next_multiple_of(256);
    let readback = r.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * frame.1),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = r.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        target.size(),
    );
    r.queue.submit([encoder.finish()]);
    readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = r.device.poll(wgpu::PollType::wait_indefinitely());
    let mapped = readback
        .slice(..)
        .get_mapped_range()
        .expect("a mapped range");
    mapped
        .chunks(row as usize)
        .flat_map(|line| line[..(frame.0 * 4) as usize].to_vec())
        .collect()
}

/// The exact Gaussian of `deviation` texels over the content of `size`, its edges repeated.
fn gaussian((width, height): Size, deviation: f32) -> Vec<[f32; 3]> {
    let reach = (deviation * 4.0).ceil() as i32;
    let mut weights: Vec<f32> = (-reach..=reach)
        .map(|i| (-((i * i) as f32) / (2.0 * deviation * deviation)).exp())
        .collect();
    let total: f32 = weights.iter().sum();
    weights.iter_mut().for_each(|w| *w /= total);
    let (w, h) = (width as i32, height as i32);
    let pass = |source: &[[f32; 3]], (dx, dy): (i32, i32)| {
        let mut out = vec![[0.0f32; 3]; source.len()];
        for y in 0..h {
            for x in 0..w {
                let sum = &mut out[(y * w + x) as usize];
                for (i, weight) in (-reach..=reach).zip(&weights) {
                    let sx = (x + i * dx).clamp(0, w - 1);
                    let sy = (y + i * dy).clamp(0, h - 1);
                    let texel = source[(sy * w + sx) as usize];
                    (0..3).for_each(|c| sum[c] += texel[c] * weight);
                }
            }
        }
        out
    };
    let exact: Vec<[f32; 3]> = content((width, height))
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| [0, 1, 2].map(|c| f32::from(p[c])))
        .collect();
    pass(&pass(&exact, (1, 0)), (0, 1))
}

/// The most a channel of `drawn`, a frame, differs from `held` of `size` sampled over it.
fn furthest(drawn: &[u8], frame: Size, held: &[[f32; 3]], size: Size) -> f32 {
    let at = |x: i32, y: i32| {
        let x = x.clamp(0, size.0 as i32 - 1);
        let y = y.clamp(0, size.1 as i32 - 1);
        held[(y * size.0 as i32 + x) as usize]
    };
    let mut most = 0.0f32;
    for y in 0..frame.1 {
        for x in 0..frame.0 {
            let u = (x as f32 + 0.5) * size.0 as f32 / frame.0 as f32 - 0.5;
            let v = (y as f32 + 0.5) * size.1 as f32 / frame.1 as f32 - 0.5;
            let (x0, y0) = (u.floor() as i32, v.floor() as i32);
            let (fx, fy) = (u - x0 as f32, v - y0 as f32);
            let (a, b) = (at(x0, y0), at(x0 + 1, y0));
            let (c, d) = (at(x0, y0 + 1), at(x0 + 1, y0 + 1));
            for k in 0..3 {
                let want = (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy)
                    + (c[k] * (1.0 - fx) + d[k] * fx) * fy;
                let got = f32::from(drawn[((y * frame.0 + x) * 4) as usize + k]);
                most = most.max((got - want).abs());
            }
        }
    }
    most
}

#[test]
fn glass_reads_its_blurred_copy_where_the_backdrop_is() {
    let Some(mut r) = renderer() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    // Sizes no halving divides. The second is wide enough for a `Medium` blur to be shrunk
    // further, and the last backdrop is half the frame's size.
    let cases: [(Size, Size, &[f32]); 3] = [
        ((515, 301), (515, 301), &[4.0, 12.0, 40.0]),
        ((801, 451), (801, 451), &[16.0]),
        ((801, 451), (401, 225), &[8.0, 24.0]),
    ];
    let mut failed = Vec::new();
    for (frame, size, blurs) in cases {
        let behind = backdrop(&r, size);
        for &blur in blurs {
            let drawn = draw(&mut r, &behind, frame, blur);
            let deviation = blur * size.0 as f32 / frame.0 as f32;
            let most = furthest(&drawn, frame, &gaussian(size, deviation), size);
            eprintln!("blur {blur} over {size:?} in {frame:?}: most {most:.1}");
            // Levels of 255, with room for what adapters round differently.
            if most > 7.0 {
                failed.push(format!("{blur} over {size:?}: {most:.1}"));
            }
        }
    }
    assert!(failed.is_empty(), "off the Gaussian: {failed:?}");
}

#[test]
fn a_blur_drawn_again_takes_the_textures_it_gave_back() {
    let Some(mut r) = renderer() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let behind = backdrop(&r, (256, 160));
    r.next_frame();
    draw(&mut r, &behind, (256, 160), 8.0);
    // A halving, the rows and the columns.
    assert_eq!(r.blur_textures.held(), 3);
    for _ in 0..4 {
        r.next_frame();
        draw(&mut r, &behind, (256, 160), 8.0);
        assert_eq!(r.blur_textures.held(), 3);
    }
    // Another size takes its own, and the first one's go once frames pass without them.
    let other = backdrop(&r, (200, 120));
    for _ in 0..4 {
        r.next_frame();
        draw(&mut r, &other, (200, 120), 8.0);
    }
    assert_eq!(r.blur_textures.held(), 3);
    for _ in 0..4 {
        r.next_frame();
    }
    assert_eq!(r.blur_textures.held(), 0);
}
