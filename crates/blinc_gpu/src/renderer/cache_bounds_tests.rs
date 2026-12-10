//! The mask image, particle system and SDF 3D pipeline caches stay within their bounds.

use super::viewports::{MAX_SDF_3D_PIPELINES, PARTICLE_IDLE_TICKS};
use super::{GpuRenderer, RendererConfig};
use crate::primitives::ParticleViewport3D;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const MASK_SIZE: u32 = 256;

fn renderer(gpu_memory_budget: Option<u64>) -> Option<GpuRenderer> {
    let mut config = RendererConfig {
        texture_format: Some(FORMAT),
        ..Default::default()
    };
    if let Some(budget) = gpu_memory_budget {
        config.gpu_memory_budget = budget;
    }
    pollster::block_on(GpuRenderer::new(config)).ok()
}

fn mask(r: &mut GpuRenderer, name: &str) {
    let pixels = vec![255u8; (MASK_SIZE * MASK_SIZE * 4) as usize];
    r.load_mask_image_rgba(name, &pixels, MASK_SIZE, MASK_SIZE);
}

/// A renderer whose mask cache holds two masks and a half.
fn renderer_for_two_masks() -> Option<GpuRenderer> {
    let mut probe = renderer(None)?;
    mask(&mut probe, "probe");
    let one = probe.memory_budget().mask_image_bytes();
    assert!(one > 0, "a loaded mask is counted");
    renderer(Some(one * 5 / 2 * 4))
}

#[test]
fn the_mask_cache_stays_within_its_share_of_the_budget() {
    let Some(mut r) = renderer_for_two_masks() else {
        return;
    };
    for i in 0..8 {
        mask(&mut r, &format!("mask-{i}"));
    }
    assert_eq!(r.mask_image_cache.len(), 2);
    assert!(r.has_mask_image("mask-7") && r.has_mask_image("mask-6"));
    assert!(!r.has_mask_image("mask-0"));
    assert!(r.memory_budget().mask_image_bytes() <= r.memory_budget().budget() / 4);
}

#[test]
fn a_mask_in_use_outlasts_one_that_is_not() {
    let Some(mut r) = renderer_for_two_masks() else {
        return;
    };
    mask(&mut r, "a");
    mask(&mut r, "b");
    assert!(r.touch_mask_image("a"));
    mask(&mut r, "c");
    assert!(r.has_mask_image("a"), "touched after b was loaded");
    assert!(!r.has_mask_image("b"));
    assert!(r.has_mask_image("c"));
}

#[test]
fn a_mask_over_the_limit_on_its_own_stays() {
    let Some(mut r) = renderer(Some(4)) else {
        return;
    };
    mask(&mut r, "big");
    assert!(r.has_mask_image("big"));
    assert!(r.memory_budget().mask_image_bytes() > 0);
}

#[test]
fn enforcing_the_budget_drops_masks_oldest_first() {
    let Some(mut probe) = renderer(None) else {
        return;
    };
    mask(&mut probe, "probe");
    let one = probe.memory_budget().mask_image_bytes();

    // A named layer texture is not pooled, so it stays and the masks are what is left to drop.
    // The budget leaves room for the layer and one mask, and the cache's share holds two.
    let Some(mut layer_probe) = renderer(None) else {
        return;
    };
    let layer =
        layer_probe
            .layer_texture_cache
            .acquire_exact(&layer_probe.device, (1024, 1024), false);
    layer_probe
        .layer_texture_cache
        .store(blinc_core::LayerId::new(1), layer);
    let layer_bytes = layer_probe.layer_texture_cache.stats().total_memory_bytes();

    let Some(mut r) = renderer(Some(layer_bytes + one * 3 / 2)) else {
        return;
    };
    let layer = r
        .layer_texture_cache
        .acquire_exact(&r.device, (1024, 1024), false);
    r.layer_texture_cache
        .store(blinc_core::LayerId::new(1), layer);
    mask(&mut r, "old");
    mask(&mut r, "new");
    assert!(r.has_mask_image("old") && r.has_mask_image("new"));

    r.enforce_memory_budget();
    assert!(!r.has_mask_image("old"));
    assert!(r.has_mask_image("new"));
    assert_eq!(r.memory_budget().mask_image_bytes(), one);
}

fn target(r: &GpuRenderer) -> wgpu::TextureView {
    r.device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("cache bounds target"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

fn particles(x: f32, playing: bool) -> ParticleViewport3D {
    let mut viewport = ParticleViewport3D {
        max_particles: 64,
        bounds: [0.0, 0.0, 64.0, 64.0],
        playing,
        ..Default::default()
    };
    viewport.emitter.position_shape[0] = x;
    viewport
}

/// Whether the device draws particles at all, which needs compute and storage buffers.
fn draws_particles(r: &GpuRenderer) -> bool {
    r.has_storage_buffers && r.device.limits().max_compute_invocations_per_workgroup > 0
}

#[test]
fn an_emitter_that_moves_keeps_one_system() {
    let Some(mut r) = renderer(None) else {
        return;
    };
    if !draws_particles(&r) {
        return;
    }
    let view = target(&r);
    for i in 0..100 {
        r.render_particle_viewports(&view, &[particles(i as f32, true)]);
        assert_eq!(r.particle_systems.len(), 1, "frame {i}");
    }
}

#[test]
fn systems_with_different_ids_are_kept_apart_while_they_move() {
    let Some(mut r) = renderer(None) else {
        return;
    };
    if !draws_particles(&r) {
        return;
    }
    let view = target(&r);
    for i in 0..(PARTICLE_IDLE_TICKS * 3) {
        let mut a = particles(i as f32, true);
        let mut b = particles(-(i as f32), true);
        a.id = 1;
        b.id = 2;
        r.render_particle_viewports(&view, &[a, b]);
    }
    assert_eq!(r.particle_systems.len(), 2);
}

#[test]
fn a_system_with_a_new_id_is_a_new_system() {
    let Some(mut r) = renderer(None) else {
        return;
    };
    if !draws_particles(&r) {
        return;
    }
    let view = target(&r);
    for id in 0..5 {
        let mut p = particles(0.0, true);
        p.id = id;
        r.render_particle_viewports(&view, &[p]);
    }
    assert_eq!(r.particle_systems.len(), 5);
}

#[test]
fn a_system_that_keeps_drawing_is_kept_whole() {
    let Some(mut r) = renderer(None) else {
        return;
    };
    if !draws_particles(&r) {
        return;
    }
    let view = target(&r);
    for _ in 0..(PARTICLE_IDLE_TICKS * 3) {
        r.render_particle_viewports(&view, &[particles(1.0, true), particles(2.0, true)]);
    }
    assert_eq!(r.particle_systems.len(), 2);
}

#[test]
fn a_paused_system_is_not_counted_idle() {
    let Some(mut r) = renderer(None) else {
        return;
    };
    if !draws_particles(&r) {
        return;
    }
    let view = target(&r);
    r.render_particle_viewports(&view, &[particles(1.0, true), particles(2.0, true)]);
    for _ in 0..(PARTICLE_IDLE_TICKS * 3) {
        r.render_particle_viewports(&view, &[particles(1.0, true), particles(2.0, false)]);
    }
    assert_eq!(r.particle_systems.len(), 2, "the paused one is still there");
}

/// A shader that draws one flat colour, with the colour written into its text.
fn flat_shader(i: u32) -> String {
    format!(
        "@group(0) @binding(0) var<uniform> u: vec4<f32>;
         @vertex fn vs_main(@builtin(vertex_index) v: u32) -> @builtin(position) vec4<f32> {{
             var p = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
             return vec4<f32>(p[v], 0.0, 1.0);
         }}
         @fragment fn fs_main() -> @location(0) vec4<f32> {{
             return vec4<f32>(u.x * 0.0 + {i}.0 / 255.0, 0.0, 0.0, 1.0);
         }}"
    )
}

#[test]
fn shaders_that_differ_only_in_a_value_do_not_pile_up_pipelines() {
    let Some(mut r) = renderer(None) else {
        return;
    };
    let total = MAX_SDF_3D_PIPELINES as u32 + 8;
    for i in 0..total {
        r.get_or_create_sdf_3d_pipeline(&flat_shader(i));
    }
    let cache = &r.sdf_3d_resources.as_ref().unwrap().pipeline_cache;
    assert_eq!(cache.len(), MAX_SDF_3D_PIPELINES);
    let hash = |i| GpuRenderer::hash_string(&flat_shader(i));
    assert!(cache.contains_key(&hash(total - 1)), "the newest stays");
    assert!(!cache.contains_key(&hash(0)), "the oldest went");
}

#[test]
fn a_shader_that_is_used_again_is_kept() {
    let Some(mut r) = renderer(None) else {
        return;
    };
    let total = MAX_SDF_3D_PIPELINES as u32 + 8;
    for i in 0..total {
        r.get_or_create_sdf_3d_pipeline(&flat_shader(i));
        r.get_or_create_sdf_3d_pipeline(&flat_shader(0));
    }
    let cache = &r.sdf_3d_resources.as_ref().unwrap().pipeline_cache;
    assert!(cache.contains_key(&GpuRenderer::hash_string(&flat_shader(0))));
}
