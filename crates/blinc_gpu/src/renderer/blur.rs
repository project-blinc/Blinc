//! The Gaussian blur of layer content and backdrops: the input shrunk by halvings until the blur
//! is narrow, blurred along rows and then columns, and drawn back at its size where the caller
//! needs that.

use super::{GpuRenderer, LayerTexture};
use crate::display_list::gaussian::taps;
use crate::shaders::BLUR_SHADER;
use blinc_core::BlurQuality;
use bytemuck::Zeroable;

/// Pairs of taps a pass holds: those of the widest blur any quality takes without shrinking.
const MAX_PAIRS: usize = 74;
/// The most halvings a blur takes.
const MAX_HALVINGS: u32 = 8;
/// The passes of one blur at most: the halvings, the two axes and the one that draws it back.
const MAX_PASSES: usize = MAX_HALVINGS as usize + 3;
/// The most texture reads the two passes of a `Medium` blur of a backdrop take before halving
/// once more saves more than the pass it adds: that leaves a quarter of the texels and about half
/// of the taps on each.
const MOST_READS: u64 = 4_000_000;
/// Between two passes' uniforms in their buffer, a multiple of every device's offset alignment.
const STRIDE: usize = std::mem::size_of::<BlurUniforms>().next_multiple_of(256);

/// `BlurUniforms` of the blur shader.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BlurUniforms {
    bounds: [f32; 4],
    axis: [f32; 2],
    scale: f32,
    premultiply: u32,
    unpremultiply: u32,
    pairs: u32,
    _pad: [u32; 2],
    taps: [[f32; 4]; MAX_PAIRS / 2],
}

impl BlurUniforms {
    /// Reads held at the centres of the edge texels of `from`, an area of the input of a blur,
    /// on a copy of it shrunk by `factor`.
    fn within(from: [u32; 4], factor: u32) -> Self {
        let low = [from[0] / factor, from[1] / factor].map(|v| v as f32 + 0.5);
        let high = [from[2].div_ceil(factor), from[3].div_ceil(factor)].map(|v| v as f32 - 0.5);
        Self {
            bounds: [low[0], low[1], high[0].max(low[0]), high[1].max(low[1])],
            scale: 1.0,
            ..Self::zeroed()
        }
    }
}

#[derive(Clone, Copy)]
enum Step {
    Halve,
    Premultiply,
    Blur,
    Enlarge,
}

/// What a blur hands back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BlurOutput {
    /// A texture of the input's size.
    Full,
    /// The copy it was blurred on, shrunk by a power of two and rounded up, for a caller that
    /// samples it by position. Its textures are those kept for backdrops.
    Shrunk,
}

/// A step, its uniforms, the size of its output and the scissor rect it writes.
type Pass = (Step, BlurUniforms, (u32, u32), [u32; 4]);

/// The part of a blur's input that matters, in its texels as `[left, top, right, bottom]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BlurArea {
    /// The part of the result that is read; the rest is left clear.
    pub read: [u32; 4],
    /// The part of the input the blur takes from, its edge texels repeated past it.
    pub from: [u32; 4],
}

impl BlurArea {
    fn all((width, height): (u32, u32)) -> Self {
        Self {
            read: [0, 0, width, height],
            from: [0, 0, width, height],
        }
    }
}

/// `[left, top, right, bottom]` on a copy shrunk by `factor`, widened by `margin` texels, as a
/// scissor rect inside `size`.
fn scissor(area: [u32; 4], factor: u32, margin: u32, size: (u32, u32)) -> [u32; 4] {
    let left = (area[0] / factor).saturating_sub(margin).min(size.0 - 1);
    let top = (area[1] / factor).saturating_sub(margin).min(size.1 - 1);
    let right = (area[2].div_ceil(factor) + margin).min(size.0);
    let bottom = (area[3].div_ceil(factor) + margin).min(size.1);
    [
        left,
        top,
        right.saturating_sub(left).max(1),
        bottom.saturating_sub(top).max(1),
    ]
}

/// The pipelines of the blur's steps, made when a blur is first drawn.
pub(super) struct BlurPipelines {
    halve: wgpu::RenderPipeline,
    premultiply: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    enlarge: wgpu::RenderPipeline,
}

/// The widest deviation, in texels, that `quality` blurs at full size, and the widest it blurs
/// a shrunk copy at. A first halving loses little, so it may come at a narrower blur than the
/// later ones.
fn widest(quality: BlurQuality) -> (f32, f32) {
    match quality {
        BlurQuality::Low => (3.0, 4.0),
        BlurQuality::Medium => (3.0, 8.0),
        BlurQuality::High => (24.0, 24.0),
    }
}

/// How a blur of `deviation` texels along each axis is taken: the halvings, and the deviation
/// left for the shrunk copy. `read` is how many texels of a backdrop the result is read over,
/// zero for other content: a `Medium` blur that would take too many reads over them halves as
/// early as a `Low` one.
fn plan(deviation: [f32; 2], quality: BlurQuality, read: u64) -> (u32, [f32; 2]) {
    let planned = halved(deviation, widest(quality));
    let (halvings, rest) = planned;
    let reads = (read >> (2 * halvings)) * (taps(rest[0]).len() + taps(rest[1]).len()) as u64;
    if quality == BlurQuality::Medium && reads > MOST_READS {
        halved(deviation, widest(BlurQuality::Low))
    } else {
        planned
    }
}

/// [`plan`] with `full` the widest deviation blurred at full size and `shrunk` the widest on a
/// copy.
fn halved(deviation: [f32; 2], (full, shrunk): (f32, f32)) -> (u32, [f32; 2]) {
    // What a pass has room for the taps of.
    let widest_pass = widest(BlurQuality::High).1;
    let most = deviation[0].max(deviation[1]);
    let mut halvings = 0;
    while halvings < MAX_HALVINGS
        && most / (1u32 << halvings) as f32 > if halvings == 0 { full } else { shrunk }
    {
        halvings += 1;
    }
    if halvings == 0 {
        return (0, deviation.map(|d| d.min(widest_pass)));
    }
    let factor = (1u32 << halvings) as f32;
    // Halving and drawing back blur too, by this variance, which the blur between leaves out.
    let added = (factor * factor - 1.0) / 12.0 + factor * factor / 6.0;
    let rest = deviation.map(|d| {
        let variance = (d * d - added).max(0.25 * factor * factor);
        (variance.sqrt() / factor).min(widest_pass)
    });
    (halvings, rest)
}

impl GpuRenderer {
    /// A Gaussian blur of `input` whose standard deviation is `radius` pixels, as CSS `blur()`
    /// takes it, in a texture of the same size. Colour is straight alpha, in and out.
    /// `quality` sets how far the content is shrunk before it is blurred.
    pub fn apply_blur(
        &mut self,
        input: &LayerTexture,
        radius: f32,
        quality: BlurQuality,
    ) -> LayerTexture {
        let area = BlurArea::all(input.size);
        let full = BlurOutput::Full;
        self.blur_texture(
            &input.view,
            input.size,
            [radius; 2],
            quality,
            true,
            area,
            full,
        )
    }

    /// `input`, of `size` texels, blurred by `deviation` texels along each axis, as `output`
    /// asks. With `straight` its colour is straight alpha, in and out; without, texels are
    /// averaged as they are stored. Only the `area` is read and written.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn blur_texture(
        &mut self,
        input: &wgpu::TextureView,
        size: (u32, u32),
        deviation: [f32; 2],
        quality: BlurQuality,
        straight: bool,
        area: BlurArea,
        output: BlurOutput,
    ) -> LayerTexture {
        self.ensure_blur_pipelines();
        let blurring = deviation[0].max(deviation[1]) > 0.0;
        let (halvings, rest) = if blurring {
            let [left, top, right, bottom] = area.read.map(u64::from);
            let read = match output {
                BlurOutput::Full => 0,
                BlurOutput::Shrunk => (right - left) * (bottom - top),
            };
            plan(deviation, quality, read)
        } else {
            (0, deviation)
        };

        // How far past what is read each pass writes, in shrunk texels: the columns two, for
        // drawing back; the rows those and the columns' taps; what the rows read those and
        // their taps.
        let reach = (rest[0].max(rest[1]) * 3.0).ceil() as u32 + 2;
        let (columns, rows) = (2, reach + 2);
        let first = rows + reach;

        // Each pass reads the one before it, and the first reads the input.
        let mut passes: Vec<Pass> = Vec::with_capacity(MAX_PASSES);
        let mut from = size;
        let mut factor = 1;
        if halvings == 0 && blurring && straight {
            let mut uniforms = BlurUniforms::within(area.from, factor);
            uniforms.premultiply = 1;
            let written = scissor(area.read, factor, first, from);
            passes.push((Step::Premultiply, uniforms, from, written));
        }
        for halving in 0..halvings {
            let to = (from.0.div_ceil(2), from.1.div_ceil(2));
            let mut uniforms = BlurUniforms::within(area.from, factor);
            uniforms.premultiply = u32::from(straight && halving == 0);
            factor *= 2;
            // The same distance in the texels of this copy.
            let margin = (first << halvings) / factor;
            passes.push((
                Step::Halve,
                uniforms,
                to,
                scissor(area.read, factor, margin, to),
            ));
            from = to;
        }
        if blurring {
            let axes = [([1.0, 0.0], rest[0], rows), ([0.0, 1.0], rest[1], columns)];
            for (axis, deviation, margin) in axes {
                let mut uniforms = BlurUniforms::within(area.from, factor);
                uniforms.axis = axis;
                let pairs = taps(deviation);
                uniforms.pairs = pairs.len() as u32;
                for (n, pair) in pairs.iter().enumerate() {
                    uniforms.taps[n / 2][(n % 2) * 2..][..2].copy_from_slice(pair);
                }
                passes.push((
                    Step::Blur,
                    uniforms,
                    from,
                    scissor(area.read, factor, margin, from),
                ));
            }
        }
        match passes.last_mut() {
            // The columns write the result: blurred at full size, or left on the copy.
            Some((Step::Blur, uniforms, ..)) if halvings == 0 || output == BlurOutput::Shrunk => {
                uniforms.unpremultiply = u32::from(straight);
            }
            _ => {
                let mut uniforms = BlurUniforms::within(area.from, factor);
                uniforms.scale = factor as f32;
                uniforms.unpremultiply = u32::from(straight && blurring);
                passes.push((
                    Step::Enlarge,
                    uniforms,
                    size,
                    scissor(area.read, 1, 0, size),
                ));
            }
        }

        let mut bytes = vec![0u8; passes.len() * STRIDE];
        let (slots, _) = bytes.as_chunks_mut::<STRIDE>();
        for (slot, (_, uniforms, ..)) in slots.iter_mut().zip(&passes) {
            slot[..std::mem::size_of::<BlurUniforms>()]
                .copy_from_slice(bytemuck::bytes_of(uniforms));
        }
        let buffer = self.buffers.blur_uniforms.as_ref().unwrap();
        self.uploads
            .write(&self.device, &self.queue, buffer, 0, &bytes);

        let outputs: Vec<LayerTexture> = passes
            .iter()
            .map(|(_, _, to, _)| match output {
                BlurOutput::Full => {
                    self.layer_texture_cache
                        .acquire_exact(&self.device, *to, false)
                }
                BlurOutput::Shrunk => {
                    self.blur_textures
                        .acquire(&self.device, *to, self.texture_format)
                }
            })
            .collect();
        let pipelines = self.effect_pipelines.blur.as_ref().unwrap();
        let mut encoder = self.uploads.lend(&self.device);
        for (n, (step, _, _, written)) in passes.iter().enumerate() {
            let source = match n.checked_sub(1) {
                Some(before) => &outputs[before].view,
                None => input,
            };
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Blur Bind Group"),
                layout: &self.bind_group_layouts.blur,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: self.buffers.blur_uniforms.as_ref().unwrap(),
                            offset: 0,
                            size: wgpu::BufferSize::new(std::mem::size_of::<BlurUniforms>() as u64),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(source),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.path_image_sampler),
                    },
                ],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                multiview_mask: None,
                label: Some("Blur Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &outputs[n].view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_scissor_rect(written[0], written[1], written[2], written[3]);
            pass.set_pipeline(match step {
                Step::Halve => &pipelines.halve,
                Step::Premultiply => &pipelines.premultiply,
                Step::Blur => &pipelines.blur,
                Step::Enlarge => &pipelines.enlarge,
            });
            pass.set_bind_group(0, &bind_group, &[(n * STRIDE) as u32]);
            pass.draw(0..6, 0..1);
        }
        self.uploads.give_back(&self.queue, encoder);

        let mut outputs = outputs;
        let result = outputs.pop().expect("a blur has a pass");
        let frame = self.current_frame();
        for spent in outputs {
            match output {
                BlurOutput::Full => self.layer_texture_cache.release(spent),
                BlurOutput::Shrunk => self.blur_textures.release(spent, frame),
            }
        }
        result
    }

    /// Lazily create the blur's pipelines and the buffer of its passes' uniforms.
    fn ensure_blur_pipelines(&mut self) {
        if self.effect_pipelines.blur.is_some() {
            return;
        }
        let shader = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Blur Effect Shader"),
                source: wgpu::ShaderSource::Wgsl(BLUR_SHADER.into()),
            });
        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Blur Effect Pipeline Layout"),
                bind_group_layouts: &[Some(&self.bind_group_layouts.blur)],
                immediate_size: 0,
            });
        let pipeline = |entry: &str| {
            self.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_main"),
                        buffers: &[],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(entry),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: self.texture_format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        ..Default::default()
                    },
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                })
        };
        self.effect_pipelines.blur = Some(BlurPipelines {
            halve: pipeline("fs_halve"),
            premultiply: pipeline("fs_premultiply"),
            blur: pipeline("fs_blur"),
            enlarge: pipeline("fs_enlarge"),
        });
        self.buffers.blur_uniforms = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Blur Uniforms"),
            size: (MAX_PASSES * STRIDE) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_blur_is_taken_at_full_size_and_a_wide_one_shrunk() {
        assert_eq!(plan([3.0; 2], BlurQuality::Medium, 0), (0, [3.0; 2]));
        assert_eq!(plan([24.0; 2], BlurQuality::High, 0), (0, [24.0; 2]));
        assert_eq!(plan([10.0; 2], BlurQuality::Medium, 0).0, 1);
        assert_eq!(plan([10.0; 2], BlurQuality::Low, 0).0, 2);
        assert_eq!(plan([17.0; 2], BlurQuality::Medium, 0).0, 2);
    }

    #[test]
    fn a_wide_blur_over_much_of_a_backdrop_is_shrunk_further() {
        let (small, large) = (200 * 150, 960 * 540);
        let medium = BlurQuality::Medium;
        assert_eq!(plan([16.0; 2], medium, small).0, 1);
        assert_eq!(plan([16.0; 2], medium, large).0, 2);
        // Where another halving would save few reads.
        assert_eq!(plan([4.0; 2], medium, large).0, 1);
        assert_eq!(plan([32.0; 2], medium, large).0, 2);
        assert_eq!(plan([16.0; 2], BlurQuality::High, large).0, 0);
    }

    #[test]
    fn every_pass_has_room_for_its_taps() {
        for quality in [BlurQuality::Low, BlurQuality::Medium, BlurQuality::High] {
            for deviation in [0.5, 3.0, 3.1, 8.0, 8.1, 24.0, 25.0, 200.0, 1e5] {
                let (halvings, rest) = plan([deviation; 2], quality, u64::from(u32::MAX));
                assert!(halvings <= MAX_HALVINGS);
                assert!(taps(rest[0]).len() <= MAX_PAIRS, "{quality:?} {deviation}");
            }
        }
    }

    const WIDTH: u32 = 256;
    const HEIGHT: u32 = 160;

    /// Straight colour on clear: a white box, a half-clear red disc and thin green stripes.
    fn content() -> Vec<u8> {
        let mut bytes = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let disc = (x as f32 - 170.0).hypot(y as f32 - 80.0) < 30.0;
                let colour = if (40..100).contains(&x) && (50..110).contains(&y) {
                    [255, 255, 255, 255]
                } else if disc {
                    [255, 0, 0, 128]
                } else if (120..136).contains(&y) && x % 12 < 3 && (40..220).contains(&x) {
                    [0, 255, 0, 255]
                } else {
                    continue;
                };
                bytes[((y * WIDTH + x) * 4) as usize..][..4].copy_from_slice(&colour);
            }
        }
        bytes
    }

    /// `straight` colour as premultiplied levels.
    fn premultiplied(straight: &[u8]) -> Vec<[f32; 4]> {
        straight
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                let alpha = f32::from(p[3]) / 255.0;
                [0, 1, 2, 3].map(|c| f32::from(p[c]) * if c < 3 { alpha } else { 1.0 })
            })
            .collect()
    }

    /// The exact Gaussian of `deviation` over `pixels`, the edge pixels repeated outside.
    fn gaussian(pixels: &[[f32; 4]], deviation: f32) -> Vec<[f32; 4]> {
        let reach = (deviation * 4.0).ceil() as i32;
        let mut weights: Vec<f32> = (-reach..=reach)
            .map(|i| (-((i * i) as f32) / (2.0 * deviation * deviation)).exp())
            .collect();
        let total: f32 = weights.iter().sum();
        weights.iter_mut().for_each(|w| *w /= total);
        let pass = |source: &[[f32; 4]], (dx, dy): (i32, i32)| {
            let mut out = vec![[0.0f32; 4]; source.len()];
            for y in 0..HEIGHT as i32 {
                for x in 0..WIDTH as i32 {
                    let sum = &mut out[(y * WIDTH as i32 + x) as usize];
                    for (i, weight) in (-reach..=reach).zip(&weights) {
                        let sx = (x + i * dx).clamp(0, WIDTH as i32 - 1);
                        let sy = (y + i * dy).clamp(0, HEIGHT as i32 - 1);
                        let texel = source[(sy * WIDTH as i32 + sx) as usize];
                        (0..4).for_each(|c| sum[c] += texel[c] * weight);
                    }
                }
            }
            out
        };
        pass(&pass(pixels, (1, 0)), (0, 1))
    }

    fn read(renderer: &GpuRenderer, texture: &LayerTexture) -> Vec<u8> {
        let (device, queue) = (renderer.device_arc(), renderer.queue_arc());
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(WIDTH * HEIGHT * 4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(WIDTH * 4),
                    rows_per_image: None,
                },
            },
            texture.texture.size(),
        );
        queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        buffer
            .slice(..)
            .get_mapped_range()
            .expect("a mapped range")
            .to_vec()
    }

    #[test]
    fn each_quality_stays_near_an_exact_gaussian() {
        let Ok(mut renderer) = pollster::block_on(GpuRenderer::new(crate::RendererConfig {
            texture_format: Some(wgpu::TextureFormat::Rgba8Unorm),
            ..Default::default()
        })) else {
            eprintln!("no GPU adapter; skipping");
            return;
        };
        let device = renderer.device_arc();
        let input = LayerTexture::new(
            &device,
            (WIDTH, HEIGHT),
            wgpu::TextureFormat::Rgba8Unorm,
            false,
        );
        let bytes = content();
        renderer.queue_arc().write_texture(
            input.texture.as_image_copy(),
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 4),
                rows_per_image: None,
            },
            input.texture.size(),
        );
        let exact_input = premultiplied(&bytes);
        // The widest difference allowed in any channel, in levels of 255.
        let allowed = |quality| match quality {
            BlurQuality::Low => 12.0,
            BlurQuality::Medium => 4.0,
            BlurQuality::High => 3.0,
        };
        let mut failed = Vec::new();
        for radius in [0.0f32, 2.0, 4.0, 8.0, 9.0, 16.0, 24.0, 33.0, 40.0, 65.0] {
            let want = if radius > 0.0 {
                gaussian(&exact_input, radius)
            } else {
                exact_input.clone()
            };
            for quality in [BlurQuality::Low, BlurQuality::Medium, BlurQuality::High] {
                let output = renderer.apply_blur(&input, radius, quality);
                assert_eq!(output.size, input.size);
                let got = premultiplied(&read(&renderer, &output));
                let (mut most, mut sum) = (0.0f32, 0.0f32);
                for (got, want) in got.iter().zip(&want) {
                    for c in 0..4 {
                        let off = (got[c] - want[c]).abs();
                        most = most.max(off);
                        sum += off;
                    }
                }
                let mean = sum / (got.len() * 4) as f32;
                eprintln!("blur {radius:>4} {quality:?}: most {most:.1}, mean {mean:.3}");
                if most > allowed(quality) {
                    failed.push(format!("{radius} {quality:?}: {most:.1}"));
                }
            }
        }
        assert!(failed.is_empty(), "off the Gaussian: {failed:?}");
    }
}
