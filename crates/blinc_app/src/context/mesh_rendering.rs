//! Dispatch independent canvas GPU output.
use super::{CanvasOverlay, GpuRenderer, PendingMesh};

/// The shader and particle viewports of the last full paint. They leave the static batch, whose
/// pass would draw them under the dynamic batch, and are drawn over the frame with the meshes.
#[derive(Default)]
pub(super) struct FrameViewports {
    shaders: Vec<blinc_gpu::primitives::Viewport3D>,
    particles: Vec<blinc_gpu::primitives::ParticleViewport3D>,
}

impl FrameViewports {
    /// Replace the viewports held with those of `batch`, which no longer draws them.
    pub(super) fn take_from(&mut self, batch: &mut blinc_gpu::PrimitiveBatch) {
        self.shaders = std::mem::take(&mut batch.viewports_3d);
        self.particles = std::mem::take(&mut batch.particle_viewports);
    }

    pub(super) fn is_empty(&self) -> bool {
        self.shaders.is_empty() && self.particles.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.shaders.clear();
        self.particles.clear();
    }

    /// Draw the viewports over the frame so far.
    pub(super) fn dispatch(&self, renderer: &mut GpuRenderer, target: &wgpu::TextureView) {
        dispatch_viewports(renderer, target, &self.shaders, &self.particles);
    }
}

/// Dispatch the shader and particle viewports that canvases drew, over the frame so far.
pub(super) fn dispatch_pending_viewports(
    renderer: &mut GpuRenderer,
    target: &wgpu::TextureView,
    overlay: &CanvasOverlay,
) {
    dispatch_viewports(
        renderer,
        target,
        &overlay.viewports_3d,
        &overlay.particle_viewports,
    );
}

fn dispatch_viewports(
    renderer: &mut GpuRenderer,
    target: &wgpu::TextureView,
    shaders: &[blinc_gpu::primitives::Viewport3D],
    particles: &[blinc_gpu::primitives::ParticleViewport3D],
) {
    if !shaders.is_empty() {
        renderer.render_sdf_3d_viewports(target, shaders);
    }
    if !particles.is_empty() {
        renderer.render_particle_viewports(target, particles);
    }
}

/// Dispatch independently queued mesh scenes through the shared GPU implementation.
pub(super) fn dispatch_pending_meshes(
    renderer: &mut GpuRenderer,
    target: &wgpu::TextureView,
    width: u32,
    height: u32,
    meshes: &[PendingMesh],
) {
    renderer.render_pending_meshes(target, width, height, meshes);
}

/// Dispatch captured user passes within nonempty, target-clamped viewports.
pub(super) fn dispatch_pending_gpu_passes(
    renderer: &mut GpuRenderer,
    target: &wgpu::TextureView,
    width: u32,
    height: u32,
    scale_factor: f32,
    passes: &[blinc_gpu::paint::PendingGpuPass],
) {
    if passes.is_empty() {
        return;
    }
    let device = renderer.device_arc();
    let queue = renderer.queue_arc();
    let format = renderer.surface_format();
    for pending in passes {
        // Clamp user-pass viewports to the current target and skip empty areas before
        // dispatch.
        let clamped_viewport = match pending.viewport {
            Some(r) => {
                let c = clamp_viewport(r, width, height);
                if c[2] < 1.0 || c[3] < 1.0 {
                    continue;
                }
                Some(c)
            }
            None => None,
        };
        if let Some(flow) = &pending.flow {
            renderer.render_pending_flow(target, flow, clamped_viewport);
            continue;
        }
        let ctx = blinc_gpu::custom_pass::RenderPassContext {
            device: &device,
            queue: &queue,
            target,
            viewport_width: width,
            viewport_height: height,
            texture_format: format,
            scale_factor: scale_factor as f64,
            view_proj: None,
            inv_view_proj: None,
            camera_pos: None,
            viewport: clamped_viewport,
        };
        pending
            .pass
            .initialize_and_render(&device, &queue, format, &ctx);
    }
}

/// Clamp a viewport rect to a render-target extent. `[x, y, w, h]` in
/// physical pixels — both origin and size adjusted so `x + w ≤ tw`
/// and `y + h ≤ th`. Returns a zero-size rect (still inside the
/// target) when the input is fully outside.
fn clamp_viewport(rect: [f32; 4], target_w: u32, target_h: u32) -> [f32; 4] {
    let [x, y, w, h] = rect;
    let tw = target_w as f32;
    let th = target_h as f32;
    let x = x.max(0.0).min(tw);
    let y = y.max(0.0).min(th);
    let w = w.max(0.0).min((tw - x).max(0.0));
    let h = h.max(0.0).min((th - y).max(0.0));
    [x, y, w, h]
}
