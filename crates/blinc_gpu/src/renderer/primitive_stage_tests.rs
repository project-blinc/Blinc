//! Frames of several passes drawn with each pass in its own span of the primitive buffer: what a
//! frame that repeats the last one writes, and that what is drawn matches a renderer that has
//! never seen the frames before.

use super::{GpuRenderer, RendererConfig};
use crate::primitives::{GpuPrimitive, PrimitiveBatch};

const SIZE: u32 = 64;
const PRIMITIVE_BYTES: u64 = std::mem::size_of::<GpuPrimitive>() as u64;

fn renderer() -> Option<GpuRenderer> {
    let mut r = pollster::block_on(GpuRenderer::new(RendererConfig {
        texture_format: Some(wgpu::TextureFormat::Rgba8Unorm),
        ..RendererConfig::default()
    }))
    .ok()?;
    r.resize(SIZE, SIZE);
    Some(r)
}

fn target(r: &GpuRenderer) -> wgpu::Texture {
    r.device_arc().create_texture(&wgpu::TextureDescriptor {
        label: Some("primitive stage test target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn read(r: &GpuRenderer, texture: &wgpu::Texture) -> Vec<u8> {
    let device = r.device_arc();
    let queue = r.queue_arc();
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(SIZE * SIZE * 4),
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

/// Rects at `(x, y, w, h)` with a colour each, as one pass.
fn pass(rects: &[([f32; 4], [f32; 3])]) -> PrimitiveBatch {
    let mut batch = PrimitiveBatch::new();
    batch.primitives = rects
        .iter()
        .map(|&([x, y, w, h], [r, g, b])| GpuPrimitive::rect(x, y, w, h).with_color(r, g, b, 1.0))
        .collect();
    batch
}

/// One frame of two passes, each into a target of its own, and what each drew.
fn frame(r: &mut GpuRenderer, a: &PrimitiveBatch, b: &PrimitiveBatch) -> (Vec<u8>, Vec<u8>) {
    let (ta, tb) = (target(r), target(r));
    r.begin_frame_submission();
    r.render(&ta.create_view(&wgpu::TextureViewDescriptor::default()), a);
    r.render(&tb.create_view(&wgpu::TextureViewDescriptor::default()), b);
    r.end_frame_submission();
    (read(r, &ta), read(r, &tb))
}

fn written(r: &GpuRenderer) -> u64 {
    r.primitive_stage.lock().unwrap().written()
}

fn passes(first_colour: [f32; 3]) -> (PrimitiveBatch, PrimitiveBatch) {
    (
        pass(&[
            ([2.0, 2.0, 20.0, 20.0], first_colour),
            ([30.0, 2.0, 20.0, 20.0], [0.1, 0.8, 0.2]),
            ([2.0, 30.0, 20.0, 20.0], [0.1, 0.2, 0.9]),
        ]),
        pass(&[
            ([10.0, 10.0, 40.0, 40.0], [0.9, 0.9, 0.1]),
            ([20.0, 20.0, 10.0, 10.0], [0.3, 0.3, 0.3]),
        ]),
    )
}

#[test]
fn a_frame_that_repeats_the_last_writes_no_primitives() {
    let Some(mut r) = renderer() else {
        return;
    };
    let (a, b) = passes([0.9, 0.2, 0.1]);
    let first = frame(&mut r, &a, &b);
    let after_first = written(&r);
    assert_eq!(
        after_first,
        5 * PRIMITIVE_BYTES,
        "the first frame writes every primitive"
    );
    let again = frame(&mut r, &a, &b);
    assert_eq!(written(&r), after_first, "a repeated frame writes nothing");
    assert!(
        first.0.iter().any(|&v| v != 0),
        "the first pass drew nothing"
    );
    assert_eq!(first, again, "the repeated frame draws what the first did");
}

#[test]
fn a_changed_primitive_is_drawn_and_is_the_only_one_written() {
    let Some(mut r) = renderer() else {
        return;
    };
    let (a, b) = passes([0.9, 0.2, 0.1]);
    frame(&mut r, &a, &b);
    let before = written(&r);

    let (changed, b2) = passes([0.1, 0.9, 0.9]);
    let drawn = frame(&mut r, &changed, &b2);
    assert_eq!(
        written(&r) - before,
        PRIMITIVE_BYTES,
        "one primitive changed"
    );

    // The same frame on a renderer that has not drawn another.
    let Some(mut fresh) = renderer() else {
        return;
    };
    let expected = frame(&mut fresh, &changed, &b2);
    assert_eq!(drawn, expected);
    // The colour moved: the changed rect now reads cyan.
    let at = ((10 * SIZE + 10) * 4) as usize;
    assert!(
        drawn.0[at + 1] > 200 && drawn.0[at] < 60,
        "{:?}",
        &drawn.0[at..at + 4]
    );
}

#[test]
fn passes_of_other_sizes_in_the_next_frame_still_draw_what_they_hold() {
    let Some(mut r) = renderer() else {
        return;
    };
    let (a, b) = passes([0.9, 0.2, 0.1]);
    frame(&mut r, &a, &b);
    // Fewer and more primitives than before, which move every later span.
    let small = pass(&[([5.0, 5.0, 30.0, 30.0], [0.8, 0.1, 0.8])]);
    let large = pass(&[
        ([0.0, 0.0, 10.0, 10.0], [1.0, 0.0, 0.0]),
        ([10.0, 0.0, 10.0, 10.0], [0.0, 1.0, 0.0]),
        ([20.0, 0.0, 10.0, 10.0], [0.0, 0.0, 1.0]),
        ([30.0, 0.0, 10.0, 10.0], [1.0, 1.0, 0.0]),
    ]);
    let drawn = frame(&mut r, &small, &large);
    let Some(mut fresh) = renderer() else {
        return;
    };
    assert_eq!(drawn, frame(&mut fresh, &small, &large));
    // And the first frame's passes again.
    let back = frame(&mut r, &a, &b);
    let Some(mut other) = renderer() else {
        return;
    };
    assert_eq!(back, frame(&mut other, &a, &b));
}
