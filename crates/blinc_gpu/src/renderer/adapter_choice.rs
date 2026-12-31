//! The GPU the renderer draws with: the backends a platform tries, in order, and the adapter
//! taken from them.

use super::RendererError;

/// Backends in the order they are tried. A later one is loaded only when the earlier ones have
/// no hardware adapter that runs the renderer.
#[cfg(target_os = "macos")]
const BACKENDS: &[wgpu::Backends] = &[wgpu::Backends::METAL];
#[cfg(target_os = "windows")]
const BACKENDS: &[wgpu::Backends] = &[wgpu::Backends::DX12];
/// OpenGL serves a GPU without a Vulkan driver.
#[cfg(target_os = "linux")]
const BACKENDS: &[wgpu::Backends] = &[wgpu::Backends::VULKAN, wgpu::Backends::GL];
#[cfg(target_arch = "wasm32")]
const BACKENDS: &[wgpu::Backends] = &[wgpu::Backends::BROWSER_WEBGPU.union(wgpu::Backends::GL)];
#[cfg(not(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "linux",
    target_arch = "wasm32"
)))]
const BACKENDS: &[wgpu::Backends] = &[wgpu::Backends::PRIMARY];

/// The adapter chosen, with its instance and the surface made on that instance for a window.
pub(super) struct Chosen {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub surface: Option<wgpu::Surface<'static>>,
}

/// How well an adapter runs the renderer; the higher rank wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    /// Below what the renderer needs: taken only where there is nothing else.
    BelowNeeds,
    /// Runs it on the CPU.
    Software,
    /// Runs it on a GPU.
    Hardware,
}

/// The renderer runs wherever WebGL2's limits hold.
fn rank(device_type: wgpu::DeviceType, limits: &wgpu::Limits) -> Rank {
    if !wgpu::Limits::downlevel_webgl2_defaults().check_limits(limits) {
        Rank::BelowNeeds
    } else if device_type == wgpu::DeviceType::Cpu {
        Rank::Software
    } else {
        Rank::Hardware
    }
}

/// Tries each backend in turn, stopping at the first hardware adapter that runs the renderer,
/// and otherwise takes the best seen. `surface_for` makes the window's surface on an instance,
/// or none for offscreen rendering.
pub(super) async fn choose(
    surface_for: impl Fn(
        &wgpu::Instance,
    ) -> Result<Option<wgpu::Surface<'static>>, wgpu::CreateSurfaceError>,
) -> Result<Chosen, RendererError> {
    let mut best: Option<(Rank, Chosen)> = None;
    let mut surface_error = None;
    for &backends in BACKENDS {
        // A backend whose driver stack is broken can panic as its instance is made, as OpenGL
        // does when EGL has no display. That backend is skipped.
        let made = std::panic::catch_unwind(|| {
            wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends,
                ..wgpu::InstanceDescriptor::new_without_display_handle()
            })
        });
        let Ok(instance) = made else {
            tracing::debug!("{backends:?}: the instance could not be made");
            continue;
        };
        let surface = match surface_for(&instance) {
            Ok(surface) => surface,
            Err(e) => {
                tracing::debug!("{backends:?}: no surface: {e}");
                surface_error = Some(e);
                continue;
            }
        };
        let options = wgpu::RequestAdapterOptions {
            apply_limit_buckets: false,
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface.as_ref(),
            force_fallback_adapter: false,
        };
        let adapter = match instance.request_adapter(&options).await {
            Ok(adapter) => adapter,
            Err(e) => {
                tracing::debug!("{backends:?}: no adapter: {e}");
                continue;
            }
        };
        let found = rank(adapter.get_info().device_type, &adapter.limits());
        if best.as_ref().is_none_or(|(held, _)| found > *held) {
            let chosen = Chosen {
                instance,
                adapter,
                surface,
            };
            best = Some((found, chosen));
        }
        if found == Rank::Hardware {
            break;
        }
    }
    let Some((found, chosen)) = best else {
        return Err(
            surface_error.map_or(RendererError::AdapterNotFound, RendererError::SurfaceError)
        );
    };
    let info = chosen.adapter.get_info();
    tracing::info!("GPU adapter: {} ({:?}, {found:?})", info.name, info.backend);
    Ok(chosen)
}

#[cfg(test)]
mod tests {
    use super::{Rank, rank};

    #[test]
    fn hardware_beats_software_and_both_beat_an_adapter_below_the_needs() {
        let enough = wgpu::Limits::downlevel_webgl2_defaults();
        // OpenGL on a GPU without uniform blocks, as Mesa reports Intel Ironlake.
        let no_uniforms = wgpu::Limits {
            max_uniform_buffers_per_shader_stage: 0,
            ..enough.clone()
        };
        let gpu = rank(wgpu::DeviceType::IntegratedGpu, &enough);
        let other = rank(wgpu::DeviceType::Other, &enough);
        let cpu = rank(wgpu::DeviceType::Cpu, &enough);
        let short = rank(wgpu::DeviceType::IntegratedGpu, &no_uniforms);
        assert_eq!(gpu, Rank::Hardware);
        assert_eq!(other, Rank::Hardware);
        assert!(gpu > cpu && cpu > short);
        assert_eq!(
            rank(wgpu::DeviceType::Cpu, &wgpu::Limits::default()),
            Rank::Software
        );
    }
}
