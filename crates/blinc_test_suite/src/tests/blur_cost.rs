//! What a layer's blur costs by deviation: the Gaussian a display list asks for,
//! against the renderer's blur of a layer at each quality.
//!
//! This measures, it does not assert. Run it with `--ignored --nocapture`.
//! Times are wall clock: a batch of calls and then a wait on the GPU, divided by
//! the batch, so the wait is shared. They carry the machine's own overhead and
//! are for comparing them against each other. The display list's time includes its
//! composite over a target, which the others do not.
//!
//! Two layers are measured. The first is the whole of a 1920 by 1080 target. The
//! second is an element of 400 by 300 on that target, its content in a texture of
//! just that size, as layers are drawn: the display list's passes are confined to its
//! region, and the renderer blurs the same texture.

#[cfg(test)]
mod tests {
    use crate::harness::TestHarness;
    use blinc_core::BlurQuality;
    use blinc_gpu::GpuPrimitive;
    use blinc_gpu::LayerTexture;
    use blinc_gpu::display_list::effects::{LayerEffects, LayerFrame, LayerFx};
    use blinc_gpu::display_list::plan::{Item, Layer, Painter, Plan, Run};
    use std::time::Instant;

    const SIZE: (u32, u32) = (1920, 1080);
    const ELEMENT: (u32, u32) = (400, 300);
    const RUNS: usize = 15;
    const BATCH: usize = 10;

    fn median_ms(mut times: Vec<f64>) -> f64 {
        times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        times[times.len() / 2]
    }

    #[test]
    #[ignore] // Requires GPU
    fn blur_cost_by_deviation() {
        let harness = TestHarness::new().unwrap();
        let path = harness.output_path("blur_cost");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut table = Vec::new();
        harness
            .render_with(SIZE.0, SIZE.1, &path, |renderer, target| {
                let (device, queue) = (renderer.device_arc(), renderer.queue_arc());
                let format = wgpu::TextureFormat::Rgba8Unorm;
                let content = LayerTexture::new(&device, SIZE, format, false);
                let tight = LayerTexture::new(&device, ELEMENT, format, false);
                let mut effects = LayerEffects::new(&device, format);
                let wait = |device: &wgpu::Device| {
                    let _ = device.poll(wgpu::PollType::wait_indefinitely());
                };
                let whole = [0, 0, SIZE.0, SIZE.1];
                let element = [760, 390, ELEMENT.0, ELEMENT.1];

                for sigma in [1.0f32, 2.0, 4.0, 8.0, 16.0, 32.0] {
                    let fx = LayerFx {
                        blur: sigma,
                        ..LayerFx::fade(1.0)
                    };
                    let mut gaussian = |texture: &LayerTexture, region: [u32; 4]| {
                        median_ms(
                            (0..RUNS + 3)
                                .map(|_| {
                                    let start = Instant::now();
                                    for _ in 0..BATCH {
                                        let frame = LayerFrame {
                                            size: texture.size,
                                            origin: [region[0], region[1]],
                                            region,
                                        };
                                        effects.composite(
                                            &device,
                                            &queue,
                                            &texture.view,
                                            target,
                                            frame,
                                            &fx,
                                        );
                                    }
                                    wait(&device);
                                    start.elapsed().as_secs_f64() * 1000.0 / BATCH as f64
                                })
                                .skip(3)
                                .collect(),
                        )
                    };
                    let display_list = [gaussian(&content, whole), gaussian(&tight, element)];

                    let mut layer = |texture: &LayerTexture, quality: BlurQuality| {
                        median_ms(
                            (0..RUNS + 3)
                                .map(|_| {
                                    let start = Instant::now();
                                    let blurred: Vec<_> = (0..BATCH)
                                        .map(|_| renderer.apply_blur(texture, sigma, quality))
                                        .collect();
                                    wait(&device);
                                    let elapsed =
                                        start.elapsed().as_secs_f64() * 1000.0 / BATCH as f64;
                                    blurred
                                        .into_iter()
                                        .for_each(|t| renderer.release_layer_texture(t));
                                    elapsed
                                })
                                .skip(3)
                                .collect(),
                        )
                    };
                    let layers = [&content, &tight].map(|texture| {
                        [BlurQuality::Low, BlurQuality::Medium, BlurQuality::High]
                            .map(|quality| layer(texture, quality))
                    });
                    table.push((sigma, display_list, layers));
                }
            })
            .unwrap();

        println!("blur per call, median of {RUNS} batches of {BATCH}, in ms");
        for (at, (what, (width, height))) in [("whole", SIZE), ("element", ELEMENT)]
            .into_iter()
            .enumerate()
        {
            println!("{what} {width}x{height}");
            println!("sigma | display list | low      | medium   | high");
            for (sigma, display_list, layers) in &table {
                let [low, medium, high] = layers[at];
                println!(
                    "{sigma:>5} | {:>12.3} | {low:>8.3} | {medium:>8.3} | {high:>6.3}",
                    display_list[at]
                );
            }
        }
    }

    /// A whole frame of one box in a layer, drawn through the executor, with the
    /// layer's bounds the whole target and then just the element.
    #[test]
    #[ignore] // Requires GPU
    fn layer_cost_by_region() {
        let harness = TestHarness::new().unwrap();
        let path = harness.output_path("layer_cost");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut rows = Vec::new();
        harness
            .render_with(SIZE.0, SIZE.1, &path, |renderer, target| {
                let device = renderer.device_arc();
                let mut painter = Painter::default();
                let element = {
                    let mut value = GpuPrimitive::rect(760.0, 390.0, 400.0, 300.0);
                    value.bounds = [760.0, 390.0, 400.0, 300.0];
                    value.color = [0.9, 0.1, 0.1, 1.0];
                    value
                };
                for (what, blur) in [("fade", 0.0f32), ("blur 4", 4.0), ("blur 16", 16.0)] {
                    for (where_, bounds) in [
                        ("whole target", [0.0, 0.0, SIZE.0 as f32, SIZE.1 as f32]),
                        ("element", [760.0, 390.0, 400.0, 300.0]),
                    ] {
                        let plan = Plan {
                            items: vec![Item::Layer(Layer {
                                items: vec![Item::Primitives(Run {
                                    primitives: vec![element],
                                    aux: Vec::new(),
                                })],
                                fx: LayerFx {
                                    blur,
                                    ..LayerFx::fade(0.5)
                                },
                                bounds,
                            })],
                            unsupported: Vec::new(),
                        };
                        let frames = (0..RUNS + 3)
                            .map(|_| {
                                let start = Instant::now();
                                for _ in 0..BATCH {
                                    painter.render(
                                        renderer,
                                        target,
                                        SIZE,
                                        &plan,
                                        [1.0; 4],
                                        &|_| None,
                                    );
                                }
                                let _ = device.poll(wgpu::PollType::wait_indefinitely());
                                start.elapsed().as_secs_f64() * 1000.0 / BATCH as f64
                            })
                            .skip(3)
                            .collect::<Vec<_>>();
                        rows.push((what, where_, median_ms(frames)));
                    }
                }
            })
            .unwrap();
        println!("one layer, a whole frame through the executor, ms per frame");
        for (what, where_, ms) in rows {
            println!("{what:>8} | {where_:>12} | {ms:>6.3}");
        }
    }
}
