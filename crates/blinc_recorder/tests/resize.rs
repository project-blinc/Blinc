#![cfg(feature = "headless")]
//! A resize merges the app's build into the tree that is there and lays it out for the new size.
//! The result is the one a window opened at that size has: the same boxes in the same places and
//! the same pixels, whatever sizes the window passed through and however the build used its size.

use blinc_core::Color;
use blinc_layout::LayoutNodeId;
use blinc_layout::prelude::*;
use blinc_recorder::Headless;
use blinc_theme::{ColorScheme, HybridTheme};

const START: (u32, u32) = (640, 480);

fn session(w: u32, h: u32) -> Option<Headless> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let mut ui = Headless::new(w, h).ok()?;
    ui.theme(
        HybridTheme::bundle().with_css(blinc_cn::cn_styles::CN_STYLES),
        ColorScheme::Dark,
    );
    Some(ui)
}

/// Every node's absolute bounds, in document order.
fn boxes(ui: &Headless) -> Vec<(i32, i32, i32, i32)> {
    let tree = ui.tree();
    let mut out = Vec::new();
    let mut stack = vec![tree.root().expect("a root")];
    while let Some(node) = stack.pop() {
        let b = tree.get_absolute_bounds(node).expect("bounds");
        // Quarter pixels, so a float's last bit is not a difference.
        let q = |v: f32| (v * 4.0).round() as i32;
        out.push((q(b.x), q(b.y), q(b.width), q(b.height)));
        let mut children: Vec<LayoutNodeId> = tree.layout_tree.children(node);
        children.reverse();
        stack.extend(children);
    }
    out
}

/// The scenes: how an app might use its window's size.
type Scene = fn(&mut Headless);

/// A page sized from the window, with fluid, fixed and growing parts and wrapping text.
fn fluid(ui: &mut Headless) {
    ui.mount(|ctx| {
        div()
            .w(ctx.width)
            .h(ctx.height)
            .flex_col()
            .gap(2.0)
            .p(3.0)
            .child(div().w_full().h(40.0).bg(Color::rgb(0.2, 0.3, 0.6)))
            .child(
                div()
                    .flex_row()
                    .flex_grow()
                    .gap(2.0)
                    .child(div().w(120.0).h_full().bg(Color::rgb(0.5, 0.2, 0.2)))
                    .child(
                        div()
                            .flex_grow()
                            .h_full()
                            .p(2.0)
                            .bg(Color::rgb(0.15, 0.15, 0.18))
                            .child(text(
                                "A paragraph that wraps at the width it is given, and wraps \
                                 again when that width changes, with enough words to fill a \
                                 few lines at the widest size and many at the narrowest.",
                            )),
                    ),
            )
    });
    ui.settle();
}

/// A build that reads the width to choose its layout: the structure changes across a breakpoint.
fn responsive(ui: &mut Headless) {
    ui.mount(|ctx| {
        let cell = |c: f32| div().w(90.0).h(60.0).bg(Color::rgb(c, 0.4, 0.5));
        if ctx.width < 520.0 {
            div()
                .w(ctx.width)
                .h(ctx.height)
                .flex_col()
                .gap(2.0)
                .child(cell(0.2))
                .child(cell(0.6))
        } else {
            div()
                .w(ctx.width)
                .h(ctx.height)
                .flex_row()
                .gap(4.0)
                .child(cell(0.2))
                .child(cell(0.5))
                .child(cell(0.8))
        }
    });
    ui.settle();
}

/// A wrapping grid and percentage widths, which depend on the container only.
fn grid(ui: &mut Headless) {
    ui.mount(|ctx| {
        let mut wrap = div().w_full().flex_row().flex_wrap().gap(1.0);
        for i in 0..40 {
            wrap = wrap.child(
                div()
                    .w(70.0)
                    .h(50.0)
                    .bg(Color::rgb(i as f32 / 40.0, 0.5, 0.3)),
            );
        }
        div()
            .w(ctx.width)
            .h(ctx.height)
            .p(2.0)
            .child(wrap)
            .child(div().w_full().h(30.0).bg(Color::rgb(0.3, 0.3, 0.3)))
    });
    ui.settle();
}

/// A page the app leaves to the layout: no size read at all, a scroll inside.
fn unsized_page(ui: &mut Headless) {
    ui.mount(|_| {
        div()
            .w_full()
            .h_full()
            .child(
                scroll()
                    .w_full()
                    .h_full()
                    .child(div().w_full().flex_col().children((0..30).map(|i| {
                        div().w_full().h(36.0).mb(1.0).bg(Color::rgb(
                            0.2 + i as f32 / 100.0,
                            0.25,
                            0.3,
                        ))
                    }))),
            )
    });
    ui.settle();
}

/// Components with a stylesheet of their own, at a size taken from the window.
fn components(ui: &mut Headless) {
    ui.mount(|ctx| {
        div()
            .w(ctx.width)
            .h(ctx.height)
            .p(2.0)
            .flex_col()
            .gap(2.0)
            .child(blinc_cn::calendar(blinc_core::reactive::signal(None)))
            .child(
                div()
                    .flex_row()
                    .flex_wrap()
                    .gap(2.0)
                    .child(blinc_cn::button("One"))
                    .child(blinc_cn::button("Two"))
                    .child(blinc_cn::button("Three")),
            )
    });
    ui.settle();
}

/// The sizes the window passes through, ending at the last.
const PATHS: &[&[(u32, u32)]] = &[
    &[(500, 480)],
    &[(900, 700)],
    &[(640, 300)],
    &[(301, 480)],
    &[(560, 400), (480, 400), (430, 640), (700, 520), (515, 333)],
    &[(521, 480), (519, 480), (521, 480), (519, 480)],
];

#[test]
fn a_resized_window_is_the_one_opened_at_that_size() {
    let scenes: [(&str, Scene); 5] = [
        ("fluid", fluid),
        ("responsive", responsive),
        ("grid", grid),
        ("unsized page", unsized_page),
        ("components", components),
    ];
    for (name, scene) in scenes {
        for path in PATHS {
            let Some(mut resized) = session(START.0, START.1) else {
                return;
            };
            scene(&mut resized);
            for &(w, h) in *path {
                resized.resize(w, h);
                resized.settle();
            }
            let &(w, h) = path.last().unwrap();
            let Some(mut opened) = session(w, h) else {
                return;
            };
            scene(&mut opened);

            assert_eq!(
                boxes(&resized),
                boxes(&opened),
                "{name}: boxes after {path:?}"
            );
            let a = resized.snapshot().expect("snapshot");
            let b = opened.snapshot().expect("snapshot");
            assert_eq!((a.width, a.height), (b.width, b.height));
            let differing = a
                .data
                .chunks_exact(4)
                .zip(b.data.chunks_exact(4))
                .filter(|(p, q)| p.iter().zip(*q).any(|(x, y)| x.abs_diff(*y) > 2))
                .count();
            assert_eq!(differing, 0, "{name}: pixels after {path:?}");
        }
    }
}

/// What a list shows after it changed since the build is not undone by a resize.
#[test]
fn a_list_changed_since_the_build_stays_changed_through_a_resize() {
    use blinc_core::reactive::{ReactiveGraph, computed, signal};

    let list = |items: blinc_core::reactive::Signal<Vec<u32>>| {
        move |ctx: &mut blinc_app::windowed::WindowedContext| {
            let shown = computed(move |g: &ReactiveGraph| g.get(items).unwrap_or_default());
            div()
                .w(ctx.width)
                .h(ctx.height)
                .child(div().w_full().flex_col().for_each(
                    &shown,
                    |n: &u32| *n,
                    |n: u32| {
                        div()
                            .w_full()
                            .h(24.0)
                            .mb(1.0)
                            .bg(Color::rgb(n as f32 / 8.0, 0.4, 0.4))
                    },
                ))
        }
    };

    let Some(mut resized) = session(START.0, START.1) else {
        return;
    };
    let items = signal(vec![1u32, 2, 3]);
    resized.mount(list(items));
    resized.settle();
    items.set(vec![1, 2, 3, 4, 5, 6]);
    resized.settle();
    resized.resize(500, 420);
    resized.settle();

    let Some(mut opened) = session(500, 420) else {
        return;
    };
    let again = signal(vec![1u32, 2, 3, 4, 5, 6]);
    opened.mount(list(again));
    opened.settle();
    assert_eq!(boxes(&resized), boxes(&opened));
}

/// A scroll position is kept through a resize, and held inside what the new size can scroll.
#[test]
fn a_scroll_position_is_kept_and_clamped_through_a_resize() {
    let Some(mut ui) = session(300, 200) else {
        return;
    };
    // As a window runs them, so a page left beyond its range springs back.
    ui.scroll_physics();
    ui.mount(|_| {
        div()
            .w_full()
            .h_full()
            .child(
                scroll()
                    .id("page")
                    .w_full()
                    .h_full()
                    .child(
                        div().w_full().flex_col().children(
                            (0..20).map(|_| {
                                div().w_full().h(40.0).mb(0.0).bg(Color::rgb(0.3, 0.3, 0.4))
                            }),
                        ),
                    ),
            )
    });
    ui.settle();
    ui.move_to(100.0, 100.0);
    ui.scroll(0.0, -300.0);
    ui.settle();
    let page = ui.find("#page").expect("the scroll");
    let before = -ui.tree().get_scroll_offset(page).1;
    assert!(before > 100.0, "scrolled: {before}");

    // The same content in a shorter window can scroll as far, or farther: the position stays.
    ui.resize(300, 150);
    ui.settle();
    let page = ui.find("#page").expect("the scroll");
    let kept = -ui.tree().get_scroll_offset(page).1;
    assert_eq!(kept, before, "kept through a smaller window");

    // In a window taller than the content the page cannot scroll, so it springs back to the top.
    ui.resize(300, 900);
    ui.advance(2000);
    ui.settle();
    let page = ui.find("#page").expect("the scroll");
    let clamped = -ui.tree().get_scroll_offset(page).1;
    assert_eq!(clamped, 0.0, "clamped in a window the content fits");
}
