//! Parser tests, grouped to mirror the module tree.

mod animation;
mod conversions;
mod corners;
mod custom_properties;
mod errors;
mod gradient;
mod important;
mod insets;
mod keyframe_scopes;
mod keyframes;
mod length;
mod media;
mod nth;
mod parsing;
mod properties;
mod rule_index;
mod selectors;
mod stylesheet;
mod unknown_pseudo;
mod variables;

/// Holds the window size that viewport units resolve against. The size is shared by every
/// test in the process, so a test keeps this until it ends and tests that set it do not overlap.
struct Window {
    _held: std::sync::MutexGuard<'static, ()>,
}

impl Window {
    /// A size of 0 means no window.
    fn set(&self, w: f32, h: f32) {
        use blinc_core::context_state::BlincContextState;
        BlincContextState::get().set_viewport_size(w, h);
    }
}

/// Takes the window and gives it a size.
fn with_viewport(w: f32, h: f32) -> Window {
    use blinc_core::context_state::{BlincContextState, HookState};
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};
    static LOCK: Mutex<()> = Mutex::new(());
    let window = Window {
        _held: LOCK.lock().unwrap_or_else(|held| held.into_inner()),
    };
    if !BlincContextState::is_initialized() {
        BlincContextState::init(
            blinc_core::reactive::global_graph(),
            Arc::new(Mutex::new(HookState::new())),
            Arc::new(AtomicBool::new(false)),
        );
    }
    window.set(w, h);
    window
}
