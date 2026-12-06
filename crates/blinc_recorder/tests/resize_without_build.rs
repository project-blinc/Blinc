#![cfg(feature = "headless")]
//! A window that says its build ignores the size lays the page out on a resize without running
//! the build. A breakpoint that flips, or a layer on screen, still builds.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use blinc_core::Color;
use blinc_layout::LayoutNodeId;
use blinc_layout::prelude::*;
use blinc_recorder::Headless;
use blinc_theme::{ColorScheme, HybridTheme};

const CSS: &str = "\
    .panel { width: 100px; height: 40px; background: #ff0000; }\n\
    .fill { flex-grow: 1; }\n\
    @media (min-width: 600px) { .panel { width: 300px; background: #0000ff; } }\n\
    @media (min-width: 900px) { .panel { height: 80px; } }\n";

/// The tests of this file run one at a time: the overlay stack and the toast tray are shared by
/// every window in the process, and two tests put a layer in them.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

/// A layer must not outlive its test.
fn clear_layers() {
    *blinc_layout::overlay_state::toast_tray().lock().unwrap() = Default::default();
    *blinc_layout::overlay_state::overlay_stack().lock().unwrap() = Default::default();
}

struct ClearLayers;

impl Drop for ClearLayers {
    fn drop(&mut self) {
        clear_layers();
    }
}

/// A page that reads no size, and how many times its build ran.
fn session(w: u32, h: u32, rebuild_on_resize: bool) -> Option<(Headless, Arc<AtomicUsize>)> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    clear_layers();
    let builds = Arc::new(AtomicUsize::new(0));
    let mut ui = Headless::new(w, h).ok()?;
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    ui.css(CSS);
    ui.rebuild_on_resize(rebuild_on_resize);
    let counted = Arc::clone(&builds);
    ui.mount(move |_| {
        counted.fetch_add(1, Ordering::Relaxed);
        div()
            .w_full()
            .h_full()
            .flex_col()
            .child(div().id("panel").class("panel"))
            .child(div().id("fill").class("fill").w_full())
    });
    ui.settle();
    Some((ui, builds))
}

fn builds(counter: &AtomicUsize) -> usize {
    counter.load(Ordering::Relaxed)
}

fn size_of(ui: &Headless, id: &str) -> (i32, i32) {
    let node = ui.find(&format!("#{id}")).expect("node");
    let b = ui.tree().get_absolute_bounds(node).expect("bounds");
    (b.width.round() as i32, b.height.round() as i32)
}

fn background_of(ui: &Headless, id: &str) -> Option<Color> {
    let node = ui.find(&format!("#{id}")).expect("node");
    match ui.tree().get_render_node(node)?.props.background {
        Some(blinc_core::Brush::Solid(color)) => Some(color),
        _ => None,
    }
}

/// Every node's absolute bounds, in document order.
fn boxes(ui: &Headless) -> Vec<(i32, i32, i32, i32)> {
    let tree = ui.tree();
    let mut out = Vec::new();
    let mut stack = vec![tree.root().expect("a root")];
    while let Some(node) = stack.pop() {
        let b = tree.get_absolute_bounds(node).expect("bounds");
        let q = |v: f32| (v * 4.0).round() as i32;
        out.push((q(b.x), q(b.y), q(b.width), q(b.height)));
        let mut children: Vec<LayoutNodeId> = tree.layout_tree.children(node);
        children.reverse();
        stack.extend(children);
    }
    out
}

#[test]
fn a_resize_inside_one_range_lays_out_without_running_the_build() {
    let _serial = one_at_a_time();
    let Some((mut ui, counter)) = session(620, 400, false) else {
        return;
    };
    let before = builds(&counter);
    for (width, height) in [(640, 400), (700, 520), (880, 300), (610, 400), (899, 700)] {
        ui.resize(width, height);
        let (fresh, _) = session(width, height, true).unwrap();
        assert_eq!(
            boxes(&ui),
            boxes(&fresh),
            "{width}x{height} differs from a window opened at that size"
        );
    }
    assert_eq!(
        builds(&counter),
        before,
        "the build ran on a resize that crosses no breakpoint"
    );
    assert_eq!(size_of(&ui, "fill").1, 700 - 40);
}

#[test]
fn a_resize_across_a_breakpoint_runs_the_build_and_takes_the_new_rules() {
    let _serial = one_at_a_time();
    let Some((mut ui, counter)) = session(500, 400, false) else {
        return;
    };
    let before = builds(&counter);
    ui.resize(700, 400);
    assert_eq!(builds(&counter), before + 1);
    assert_eq!(size_of(&ui, "panel"), (300, 40));
    assert_eq!(background_of(&ui, "panel"), Some(Color::BLUE));
    assert_eq!(boxes(&ui), boxes(&session(700, 400, true).unwrap().0));

    ui.resize(500, 400);
    assert_eq!(builds(&counter), before + 2);
    assert_eq!(size_of(&ui, "panel"), (100, 40));
    assert_eq!(background_of(&ui, "panel"), Some(Color::RED));
    assert_eq!(boxes(&ui), boxes(&session(500, 400, true).unwrap().0));
}

#[test]
fn the_build_runs_on_every_resize_by_default() {
    let _serial = one_at_a_time();
    let Some((mut ui, counter)) = session(620, 400, true) else {
        return;
    };
    let before = builds(&counter);
    for (i, width) in [640, 700, 880].into_iter().enumerate() {
        ui.resize(width, 400);
        assert_eq!(builds(&counter), before + i + 1);
    }
}

#[test]
fn a_toast_on_screen_takes_the_build_on_a_resize() {
    let _serial = one_at_a_time();
    use blinc_cn::cn::toast;

    let Some((mut ui, counter)) = session(620, 400, false) else {
        return;
    };
    let _clear = ClearLayers;
    toast("Saved").id("a-toast").show();
    ui.settle();
    let before = builds(&counter);
    ui.resize(640, 400);
    assert!(
        builds(&counter) > before,
        "the toast layer was left at the old size"
    );
}

#[test]
fn a_dialog_on_screen_takes_the_build_on_a_resize() {
    use blinc_cn::cn::alert_dialog;

    let _serial = one_at_a_time();
    let Some((mut ui, counter)) = session(620, 400, false) else {
        return;
    };
    let _clear = ClearLayers;
    alert_dialog().title("Delete?").show();
    ui.settle();
    let before = builds(&counter);
    ui.resize(640, 400);
    assert!(
        builds(&counter) > before,
        "the overlay layer was left at the old size"
    );
}

#[test]
fn a_modal_of_the_window_overlay_manager_takes_the_build_on_a_resize() {
    let _serial = one_at_a_time();
    let Some((mut ui, counter)) = session(620, 400, false) else {
        return;
    };
    ui.context()
        .overlay_manager()
        .modal()
        .content(|| div().w(80.0).h(40.0))
        .show();
    ui.settle();
    let before = builds(&counter);
    ui.resize(640, 400);
    assert!(
        builds(&counter) > before,
        "the overlay layer was left at the old size"
    );
}

#[test]
fn a_scroll_position_survives_a_resize_without_a_build() {
    let _serial = one_at_a_time();
    if !Headless::available() {
        return;
    }
    clear_layers();
    let mut ui = Headless::new(620, 400).unwrap();
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    ui.css(CSS);
    ui.rebuild_on_resize(false);
    ui.mount(|_| {
        div()
            .w_full()
            .h_full()
            .child(
                scroll()
                    .id("list")
                    .w_full()
                    .h_full()
                    .child(div().w_full().flex_col().children((0..60).map(|i| {
                        div()
                            .w_full()
                            .h(40.0)
                            .bg(Color::rgb(i as f32 / 60.0, 0.3, 0.3))
                    }))),
            )
    });
    ui.settle();
    ui.move_to(100.0, 100.0);
    ui.scroll(0.0, -300.0);
    ui.settle_scroll();
    let offset = |ui: &Headless| ui.tree().get_scroll_offset(ui.find("#list").unwrap());
    assert_eq!(offset(&ui), (0.0, -300.0));

    ui.resize(700, 500);
    assert_eq!(offset(&ui), (0.0, -300.0));
    assert_eq!(
        size_of(&ui, "list"),
        (700, 500),
        "the scroll fills the window"
    );
}
