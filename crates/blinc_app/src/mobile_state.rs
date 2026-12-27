//! The state of a mobile app for the life of its process.
//!
//! A process can outlive a run of the app. Android starts a new activity in a
//! process that a service keeps, and iOS can make a new context. The global
//! contexts keep the state of the first run, and every run uses that state.
//! `request_rebuild` then reaches the loop that runs now.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, Once, OnceLock, PoisonError};

use blinc_animation::AnimationScheduler;
use blinc_core::context_state::{BlincContextState, HookState, SharedHookState};
use blinc_core::reactive::SignalId;
use blinc_layout::overlay_state::OverlayContext;
use blinc_layout::widgets::overlay::{OverlayManager, overlay_manager};
use blinc_theme::{ColorScheme, ThemeState};

use crate::windowed::{
    RefDirtyFlag, SharedAnimationScheduler, SharedReactiveGraph, WindowedContext,
};

/// Every stylesheet queued in this process, in order.
static STYLESHEETS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The shared state of every run in this process.
pub(crate) struct ProcessState {
    /// The process-global reactive graph, so that bare `signal()` works with
    /// `State<T>` and `Stateful::deps`.
    pub reactive: SharedReactiveGraph,
    /// The flag that `request_rebuild` and `State::set` raise.
    pub dirty_flag: RefDirtyFlag,
    pub hooks: SharedHookState,
    pub overlays: OverlayManager,
}

/// Get the process state, making it on the first run.
pub(crate) fn process_state() -> ProcessState {
    static INIT: Once = Once::new();
    let reactive = blinc_core::reactive::global_graph();
    INIT.call_once(|| {
        if !BlincContextState::is_initialized() {
            #[allow(clippy::type_complexity)]
            let stateful_callback: Arc<dyn Fn(&[SignalId]) + Send + Sync> =
                Arc::new(|signal_ids| {
                    blinc_layout::check_stateful_deps(signal_ids);
                });
            BlincContextState::init_with_callback(
                Arc::clone(&reactive),
                Arc::new(Mutex::new(HookState::new())),
                Arc::new(AtomicBool::new(false)),
                stateful_callback.clone(),
            );
            blinc_core::reactive::set_stateful_deps_notifier(move |ids| stateful_callback(ids));
        }
        if !OverlayContext::is_initialized() {
            OverlayContext::init(overlay_manager());
        }
    });
    let context = BlincContextState::get();
    ProcessState {
        reactive,
        dirty_flag: Arc::clone(context.dirty_flag()),
        hooks: Arc::clone(context.hooks()),
        overlays: OverlayContext::get().overlay_manager(),
    }
}

/// Get the animation scheduler of the process, making it on the first run with
/// `setup`.
///
/// The hooks keep animated values of earlier runs, and those values hold a
/// handle to this scheduler.
pub(crate) fn scheduler(setup: impl FnOnce(&mut AnimationScheduler)) -> SharedAnimationScheduler {
    static SCHEDULER: OnceLock<SharedAnimationScheduler> = OnceLock::new();
    let scheduler = SCHEDULER.get_or_init(|| {
        let mut scheduler = AnimationScheduler::new();
        setup(&mut scheduler);
        blinc_animation::set_global_scheduler(scheduler.handle());
        Arc::new(Mutex::new(scheduler))
    });
    Arc::clone(scheduler)
}

/// Switch the theme to light or dark if the system changed. Return whether it
/// did.
///
/// The system can change while no run is there to see it, so a new run compares
/// with what the last one saw. A scheme that the app set stays until the system
/// changes.
pub(crate) fn follow_system_color_scheme() -> bool {
    let scheme = blinc_theme::detect_system_color_scheme();
    let changed = system_changed_to(scheme);
    if changed {
        tracing::info!("System color scheme changed to {:?}", scheme);
        if let Some(theme) = ThemeState::try_get() {
            theme.set_scheme(scheme);
        }
    }
    changed
}

fn system_changed_to(scheme: ColorScheme) -> bool {
    static SEEN: Mutex<Option<ColorScheme>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    seen.replace(scheme).is_some_and(|last| last != scheme)
}

/// Take the rebuild and relayout requests made through `blinc_layout::widgets`:
/// a theme change or override, `WindowedContext::set_css`, an app. Return whether
/// there was one.
///
/// A rebuild lays the tree out again, so both kinds come to one answer. Both
/// flags are read so that both clear.
pub(crate) fn take_rebuild_requests() -> bool {
    let rebuild = blinc_layout::widgets::take_needs_rebuild();
    let relayout = blinc_layout::widgets::take_needs_relayout();
    rebuild || relayout
}

/// Add the missing stylesheets to `context`. `added` counts the ones it has.
///
/// The first run takes the queued stylesheets off the queue, so a later run
/// gets them from here.
pub(crate) fn add_stylesheets(context: &mut WindowedContext, added: &mut usize) {
    add_new_stylesheets(added, |css| context.add_css(css));
}

fn add_new_stylesheets(added: &mut usize, mut add: impl FnMut(&str)) {
    let mut stylesheets = STYLESHEETS.lock().unwrap_or_else(PoisonError::into_inner);
    stylesheets.extend(BlincContextState::get().drain_stylesheets());
    for css in &stylesheets[*added..] {
        add(css);
    }
    *added = stylesheets.len();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second run gets the state of the first, which the global contexts
    /// use.
    #[test]
    fn a_second_run_shares_the_first_runs_state() {
        let first = process_state();
        let second = process_state();
        assert!(Arc::ptr_eq(&first.dirty_flag, &second.dirty_flag));
        assert!(Arc::ptr_eq(&first.hooks, &second.hooks));
        assert!(Arc::ptr_eq(&first.overlays, &second.overlays));
        let context = BlincContextState::get();
        assert!(Arc::ptr_eq(&second.dirty_flag, context.dirty_flag()));
        assert!(Arc::ptr_eq(
            &second.overlays,
            &OverlayContext::get().overlay_manager()
        ));
    }

    /// Follow the system if it changed between two runs.
    #[test]
    fn a_second_run_follows_the_system() {
        // First run.
        assert!(!system_changed_to(ColorScheme::Light));
        assert!(!system_changed_to(ColorScheme::Light));
        // Second run.
        assert!(system_changed_to(ColorScheme::Dark));
        assert!(!system_changed_to(ColorScheme::Dark));
    }

    /// A request through the widgets is taken once, and neither flag stays
    /// behind to cause a second rebuild.
    #[test]
    fn a_request_through_the_widgets_is_taken_once() {
        use blinc_layout::widgets::{request_full_rebuild, request_rebuild, take_needs_relayout};
        assert!(!take_rebuild_requests());
        request_rebuild();
        assert!(take_rebuild_requests());
        assert!(!take_rebuild_requests());
        // A full rebuild sets both flags.
        request_full_rebuild();
        assert!(take_rebuild_requests());
        assert!(!take_needs_relayout());
        assert!(!take_rebuild_requests());
    }

    /// A second run gets the stylesheets of the first run. Both runs get the
    /// stylesheets queued later.
    #[test]
    fn a_second_run_gets_the_first_runs_stylesheets() {
        process_state();
        let (mut first, mut second) = (0, 0);
        let mut first_sheets = Vec::new();
        blinc_core::context_state::queue_pending_stylesheet(".first {}");
        add_new_stylesheets(&mut first, |css| first_sheets.push(css.to_string()));
        let mut second_sheets = Vec::new();
        add_new_stylesheets(&mut second, |css| second_sheets.push(css.to_string()));
        assert!(second_sheets.contains(&".first {}".to_string()));
        assert_eq!(first_sheets, second_sheets);

        blinc_core::context_state::queue_pending_stylesheet(".later {}");
        let mut first_later = Vec::new();
        add_new_stylesheets(&mut first, |css| first_later.push(css.to_string()));
        let mut second_later = Vec::new();
        add_new_stylesheets(&mut second, |css| second_later.push(css.to_string()));
        assert!(first_later.contains(&".later {}".to_string()));
        assert_eq!(first_later, second_later);
    }
}
