//! A change of scheme asks for a rebuild when it starts and on every step of the
//! blend that follows, the step that ends it included, so the tree is built once
//! more with the exact colors of the new scheme.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use blinc_animation::AnimationScheduler;
use blinc_theme::{ColorScheme, HybridTheme, ThemeState, set_redraw_callback};

static REQUESTS: AtomicUsize = AtomicUsize::new(0);

#[test]
fn every_step_of_a_blend_asks_for_a_rebuild_and_the_last_lands_on_the_new_colors() {
    ThemeState::init(HybridTheme::bundle(), ColorScheme::Light);
    let theme = ThemeState::get();
    let scheduler = Arc::new(Mutex::new(AnimationScheduler::new()));
    theme.set_scheduler(&scheduler);
    set_redraw_callback(|| {
        REQUESTS.fetch_add(1, Ordering::SeqCst);
    });

    theme.set_scheme(ColorScheme::Dark);
    assert_eq!(REQUESTS.load(Ordering::SeqCst), 1, "the change asks once");
    assert!(theme.is_animating());

    let mut steps = 0;
    loop {
        scheduler.lock().unwrap().tick_by(1.0 / 60.0);
        let before = REQUESTS.load(Ordering::SeqCst);
        let blending = theme.tick();
        steps += 1;
        assert_eq!(
            REQUESTS.load(Ordering::SeqCst),
            before + 1,
            "step {steps} (blending: {blending}) did not ask for a rebuild"
        );
        if !blending {
            break;
        }
        assert!(steps < 600, "the blend did not end");
    }

    assert!(!theme.is_animating());
    let dark = HybridTheme::bundle().for_scheme(ColorScheme::Dark);
    assert_eq!(theme.colors().background, dark.colors().background);
    assert_eq!(theme.colors().text_primary, dark.colors().text_primary);
}
