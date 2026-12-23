//! The decoded-image cache holds a byte budget, and what leaves it takes its timing with it.
use super::*;

fn context() -> RenderContext {
    let renderer = pollster::block_on(GpuRenderer::new({
        let mut value = blinc_gpu::RendererConfig::default();
        value.sample_count = 1;
        value
    }))
    .expect("offscreen GPU required");
    let device = renderer.device_arc();
    let queue = renderer.queue_arc();
    let text = TextRenderingContext::new(device.clone(), queue.clone());
    RenderContext::new(renderer, text, device, queue, 1)
}

#[test]
#[ignore] // Requires GPU
fn images_past_the_byte_budget_leave_with_their_load_times() {
    let mut c = context();
    // A 4 by 4 RGBA image is 64 bytes. The budget holds two of them.
    c.image_cache = super::image_cache::ByteLru::new(256, 128, |i| i.byte_size() as usize);
    let now = web_time::Instant::now();
    for name in ["a", "b", "c"] {
        let image = c.image_ctx.create_image(&[255u8; 64], 4, 4);
        assert_eq!(image.byte_size(), 64);
        c.cache_image(name.to_string(), image);
        c.image_load_times.insert(name.into(), now);
        c.image_fade_deadlines.insert(name.into(), now);
    }
    assert!(!c.image_cache.contains("a"));
    assert!(c.image_cache.contains("b") && c.image_cache.contains("c"));
    assert_eq!(c.image_cache.bytes(), 128);
    // The first image left, and its load time and fade deadline went with it.
    assert!(!c.image_load_times.contains_key("a"));
    assert!(!c.image_fade_deadlines.contains_key("a"));
    assert!(c.image_load_times.contains_key("b") && c.image_load_times.contains_key("c"));
}
