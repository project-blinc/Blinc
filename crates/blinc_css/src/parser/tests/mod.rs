//! Parser tests, grouped to mirror the module tree.

mod animation;
mod conversions;
mod corners;
mod errors;
mod gradient;
mod important;
mod keyframes;
mod length;
mod media;
mod parsing;
mod properties;
mod rule_index;
mod selectors;
mod stylesheet;
mod variables;

/// Sets the window size that viewport units resolve against. A size of 0 means no window.
fn with_viewport(w: f32, h: f32) {
    use blinc_core::context_state::{BlincContextState, HookState};
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};
    static I: std::sync::Once = std::sync::Once::new();
    I.call_once(|| {
        if !BlincContextState::is_initialized() {
            BlincContextState::init(
                blinc_core::reactive::global_graph(),
                Arc::new(Mutex::new(HookState::new())),
                Arc::new(AtomicBool::new(false)),
            );
        }
    });
    BlincContextState::get().set_viewport_size(w, h);
}
