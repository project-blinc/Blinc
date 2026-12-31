//! How a window surface presents its frames while the window changes size.
//!
//! When a window is resized, it shows the last frame scaled to the new size until a frame at that
//! size arrives. A frame presented in the same transaction as the resize arrives with the new size.
//! On Metal this is `CAMetalLayer.presentsWithTransaction`, which wgpu reads from the layer each
//! time it acquires a frame. The presenting thread waits for the GPU to schedule the frame, so use
//! it for the frames drawn during a resize only. On other platforms nothing changes.

/// Present the frames acquired from `surface` from now on in the same transaction as the window
/// resize if `on`, or on the GPU's own schedule if not. Call it on the thread that presents.
#[cfg(target_os = "macos")]
pub fn set_present_in_transaction(surface: &wgpu::Surface<'_>, on: bool) {
    // SAFETY: the guard is dropped before the call returns, and the setter only changes a
    // property of the layer the surface owns.
    if let Some(hal) = unsafe { surface.as_hal::<wgpu::hal::api::Metal>() } {
        hal.render_layer().lock().setPresentsWithTransaction(on);
    }
}

/// Does nothing: only a Metal window surface presents in the same transaction as a resize.
#[cfg(not(target_os = "macos"))]
pub fn set_present_in_transaction(_surface: &wgpu::Surface<'_>, _on: bool) {}
