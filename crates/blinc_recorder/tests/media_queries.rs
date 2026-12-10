#![cfg(feature = "headless")]
//! A stylesheet's `@media` blocks follow the size of the window. A resize across a breakpoint
//! gives the page the rules of the new size, rules that stopped matching included, and the page
//! is the one a window opened at that size has. A resize that crosses none builds nothing again.

use blinc_core::Color;
use blinc_layout::LayoutNodeId;
use blinc_layout::css_parser::{MediaEnvironment, PointerAccuracy, SchemePreference};
use blinc_layout::prelude::*;
use blinc_recorder::Headless;
use blinc_theme::{ColorScheme, HybridTheme};

const CSS: &str = "\
    .panel { width: 100px; height: 40px; background: #ff0000; }\n\
    .label { padding: 2px; }\n\
    @media (min-width: 600px) {\n\
        .panel { width: 300px; background: #0000ff; }\n\
        .label { padding: 12px; }\n\
    }\n\
    @media (min-width: 900px) { .panel { height: 80px; } }\n";

fn session(w: u32, h: u32) -> Option<Headless> {
    session_with(CSS, w, h)
}

fn session_with(css: &str, w: u32, h: u32) -> Option<Headless> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let mut ui = Headless::new(w, h).ok()?;
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    ui.css(css);
    ui.mount(|_| {
        div()
            .w_full()
            .h_full()
            .flex_col()
            .child(div().id("panel").class("panel"))
            .child(
                div()
                    .id("label")
                    .class("label")
                    .child(div().w(10.0).h(10.0)),
            )
    });
    ui.settle();
    Some(ui)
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
fn a_window_opened_at_a_size_has_the_rules_of_that_size() {
    let Some(narrow) = session(500, 400) else {
        return;
    };
    assert_eq!(size_of(&narrow, "panel"), (100, 40));
    assert_eq!(background_of(&narrow, "panel"), Some(Color::RED));

    let wide = session(700, 400).unwrap();
    assert_eq!(size_of(&wide, "panel"), (300, 40));
    assert_eq!(background_of(&wide, "panel"), Some(Color::BLUE));

    let widest = session(1000, 400).unwrap();
    assert_eq!(size_of(&widest, "panel"), (300, 80), "both blocks apply");
}

#[test]
fn a_resize_across_a_breakpoint_takes_the_rules_of_the_new_size_and_drops_the_old() {
    let Some(mut ui) = session(500, 400) else {
        return;
    };
    ui.resize(700, 400);
    assert_eq!(size_of(&ui, "panel"), (300, 40));
    assert_eq!(background_of(&ui, "panel"), Some(Color::BLUE));
    assert_eq!(boxes(&ui), boxes(&session(700, 400).unwrap()));

    // The rules of a block that stopped matching are gone, not left on the node.
    ui.resize(500, 400);
    assert_eq!(size_of(&ui, "panel"), (100, 40));
    assert_eq!(background_of(&ui, "panel"), Some(Color::RED));
    assert_eq!(boxes(&ui), boxes(&session(500, 400).unwrap()));

    ui.resize(1000, 400);
    assert_eq!(size_of(&ui, "panel"), (300, 80));
    ui.resize(650, 400);
    assert_eq!(
        size_of(&ui, "panel"),
        (300, 40),
        "the second block no longer applies"
    );
    assert_eq!(boxes(&ui), boxes(&session(650, 400).unwrap()));
}

#[test]
fn a_resize_that_crosses_no_breakpoint_builds_no_new_tree() {
    let Some(mut ui) = session(620, 400) else {
        return;
    };
    let builds = ui.context().rebuild_count;
    for width in [640, 700, 880, 610, 899] {
        ui.resize(width, 400);
        assert_eq!(size_of(&ui, "panel"), (300, 40));
    }
    assert_eq!(
        ui.context().rebuild_count,
        builds,
        "the tree was built again inside one range"
    );

    ui.resize(900, 400);
    assert_eq!(
        ui.context().rebuild_count,
        builds + 1,
        "crossing a breakpoint builds the tree again"
    );
    assert_eq!(size_of(&ui, "panel"), (300, 80));
}

#[test]
fn a_rule_in_a_block_reaches_the_descendants_the_build_made() {
    let Some(mut ui) = session(500, 400) else {
        return;
    };
    let narrow = size_of(&ui, "label");
    ui.resize(700, 400);
    let wide = size_of(&ui, "label");
    assert_eq!(
        wide.0 - narrow.0,
        200,
        "the label fills the row, as the window grew"
    );
    assert_eq!(
        wide.1 - narrow.1,
        20,
        "the padding of the block (12px against 2px) grows it"
    );
}

#[test]
fn a_scroll_position_survives_a_breakpoint() {
    if !Headless::available() {
        return;
    }
    let mut ui = Headless::new(500, 400).unwrap();
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    ui.css(CSS);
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
    let before = offset(&ui);
    assert_eq!(before, (0.0, -300.0));

    let builds = ui.context().rebuild_count;
    ui.resize(700, 400);
    assert_eq!(
        ui.context().rebuild_count,
        builds + 1,
        "the tree was built again"
    );
    assert_eq!(offset(&ui), before);
}

const DEVICE_CSS: &str = "\
    .panel { width: 100px; height: 40px; background: #ff0000; }\n\
    @media (pointer: coarse) { .panel { width: 300px; } }\n\
    @media (prefers-color-scheme: dark) { .panel { background: #0000ff; } }\n";

fn environment(pointer: PointerAccuracy, scheme: SchemePreference) -> MediaEnvironment {
    MediaEnvironment {
        pointer: Some(pointer),
        color_scheme: Some(scheme),
        ..Default::default()
    }
}

#[test]
fn a_surface_reports_nothing_until_it_is_told() {
    let Some(ui) = session_with(DEVICE_CSS, 500, 400) else {
        return;
    };
    assert_eq!(size_of(&ui, "panel"), (100, 40));
    assert_eq!(background_of(&ui, "panel"), Some(Color::RED));
}

#[test]
fn a_block_on_the_device_follows_what_the_surface_reports() {
    let Some(mut ui) = session_with(DEVICE_CSS, 500, 400) else {
        return;
    };
    ui.set_media_environment(environment(PointerAccuracy::Coarse, SchemePreference::Dark));
    ui.settle();
    assert_eq!(size_of(&ui, "panel"), (300, 40));
    assert_eq!(background_of(&ui, "panel"), Some(Color::BLUE));

    ui.set_media_environment(environment(PointerAccuracy::Fine, SchemePreference::Light));
    ui.settle();
    assert_eq!(size_of(&ui, "panel"), (100, 40));
    assert_eq!(background_of(&ui, "panel"), Some(Color::RED));
}

#[test]
fn a_change_of_the_device_that_flips_no_block_builds_nothing() {
    let Some(mut ui) = session_with(DEVICE_CSS, 500, 400) else {
        return;
    };
    ui.set_media_environment(environment(PointerAccuracy::Coarse, SchemePreference::Dark));
    ui.settle();
    let builds = ui.context().rebuild_count;
    ui.set_media_environment(MediaEnvironment {
        resolution: Some(2.0),
        ..environment(PointerAccuracy::Coarse, SchemePreference::Dark)
    });
    ui.settle();
    assert_eq!(ui.context().rebuild_count, builds);

    ui.set_media_environment(environment(PointerAccuracy::Fine, SchemePreference::Dark));
    ui.settle();
    assert_eq!(ui.context().rebuild_count, builds + 1);
}

const TOKEN_CSS: &str = "\
    :root { --w: 100px; --bg: #ff0000; }\n\
    .panel { width: var(--w); height: 40px; background: var(--bg); }\n\
    @media (min-width: 600px) { :root { --w: 300px; --bg: #0000ff; } }\n";

#[test]
fn a_breakpoint_can_change_a_token() {
    let Some(mut ui) = session_with(TOKEN_CSS, 500, 400) else {
        return;
    };
    assert_eq!(size_of(&ui, "panel"), (100, 40));
    assert_eq!(background_of(&ui, "panel"), Some(Color::RED));

    ui.resize(700, 400);
    assert_eq!(size_of(&ui, "panel"), (300, 40));
    assert_eq!(background_of(&ui, "panel"), Some(Color::BLUE));
    assert_eq!(
        boxes(&ui),
        boxes(&session_with(TOKEN_CSS, 700, 400).unwrap())
    );

    ui.resize(500, 400);
    assert_eq!(size_of(&ui, "panel"), (100, 40));
    assert_eq!(background_of(&ui, "panel"), Some(Color::RED));
}

#[test]
fn a_nested_block_needs_the_size_and_the_device() {
    let css = "\
        .panel { width: 100px; height: 40px; }\n\
        @media (min-width: 600px) { @media (pointer: coarse) { .panel { width: 300px; } } }\n";
    let Some(mut ui) = session_with(css, 700, 400) else {
        return;
    };
    assert_eq!(
        size_of(&ui, "panel"),
        (100, 40),
        "wide, but no pointer reported"
    );
    ui.set_media_environment(environment(
        PointerAccuracy::Coarse,
        SchemePreference::Light,
    ));
    ui.settle();
    assert_eq!(size_of(&ui, "panel"), (300, 40));
    ui.resize(500, 400);
    assert_eq!(size_of(&ui, "panel"), (100, 40), "coarse, but narrow");
}

#[test]
fn a_block_in_a_layer_applies() {
    let css = "\
        @layer base { .panel { width: 100px; height: 40px; } \
        @media (min-width: 600px) { .panel { width: 300px; } } }\n";
    let Some(mut ui) = session_with(css, 500, 400) else {
        return;
    };
    assert_eq!(size_of(&ui, "panel"), (100, 40));
    ui.resize(700, 400);
    assert_eq!(size_of(&ui, "panel"), (300, 40));
}

#[test]
fn the_rules_of_the_application_win_over_a_block_in_a_layer() {
    // The application's rule is written first, and the layer comes after it.
    let css = "\
        .panel { width: 100px; height: 40px; }\n\
        @layer base { .panel { width: 200px; } @media (min-width: 600px) { .panel { width: 300px; } } }\n";
    let Some(mut ui) = session_with(css, 500, 400) else {
        return;
    };
    assert_eq!(size_of(&ui, "panel"), (100, 40));
    ui.resize(700, 400);
    assert_eq!(size_of(&ui, "panel"), (100, 40));
}

#[test]
fn a_pointer_space_in_a_block_is_registered_while_the_block_matches() {
    let css = "@media (min-width: 600px) { #panel { pointer-space: self; } }\n";
    let Some(mut ui) = session_with(css, 500, 400) else {
        return;
    };
    let registered = |ui: &mut Headless| ui.context().pointer_query.get("panel").is_some();
    assert!(!registered(&mut ui));
    ui.resize(700, 400);
    assert!(registered(&mut ui));
    ui.resize(500, 400);
    assert!(!registered(&mut ui));
}
