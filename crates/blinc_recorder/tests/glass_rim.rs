#![cfg(feature = "headless")]
//! The rim of liquid glass is tuned by CSS: `glass-aberration` parts its colours, and eases with a
//! transition. A lens a binding moves draws as one laid there does.

use blinc_core::reactive::signal;
use blinc_core::{Color, Rect, Transform};
use blinc_layout::canvas::canvas;
use blinc_layout::div::{Div, div};
use blinc_layout::prelude::{NoState, stateful};
use blinc_layout::text::text;
use blinc_layout::{GlassMaterial, Material};
use blinc_recorder::Headless;
use blinc_theme::{ColorScheme, HybridTheme};

const W: u32 = 200;
const H: u32 = 120;

/// A liquid glass panel over white stripes on black, styled by `css`.
fn session(css: &str) -> Option<Headless> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let mut ui = Headless::new(W, H).ok()?;
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    ui.css(css);
    ui.mount(|_| {
        let mut stripes = div().w(W as f32).h(H as f32).bg(Color::BLACK).relative();
        for n in 0..10 {
            stripes = stripes.child(stripe(n as f32 * 20.0));
        }
        stripes.child(
            div()
                .class("lens")
                .absolute()
                .left(40.0)
                .top(20.0)
                .w(120.0)
                .h(80.0)
                .rounded(24.0),
        )
    });
    ui.leave().settle();
    Some(ui)
}

fn stripe(x: f32) -> Div {
    div()
        .absolute()
        .left(x)
        .top(0.0)
        .w(8.0)
        .h(H as f32)
        .bg(Color::WHITE)
}

/// Pixels of the panel whose red and blue are far apart, which stripes of grey cannot give.
fn coloured(ui: &mut Headless) -> usize {
    let frame = ui.snapshot().unwrap();
    (20..100u32)
        .flat_map(|y| (40..160u32).map(move |x| ((y * W + x) * 4) as usize))
        .filter(|&at| frame.data[at].abs_diff(frame.data[at + 2]) > 60)
        .count()
}

#[test]
fn glass_aberration_parts_the_colours_at_the_rim() {
    let rim = |aberration: &str| {
        let css = format!(
            ".lens {{ backdrop-filter: liquid-glass(blur(0px) border(0)); \
             glass-aberration: {aberration}; }}"
        );
        session(&css).map(|mut ui| coloured(&mut ui))
    };
    let (Some(none), Some(full)) = (rim("0"), rim("100%")) else {
        return;
    };
    assert_eq!(none, 0, "grey stripes stay grey with no aberration");
    assert!(full > 100, "only {full} pixels parted their colours");
}

#[test]
fn glass_aberration_eases_with_a_transition() {
    let css = ".lens { backdrop-filter: liquid-glass(blur(0px)); glass-aberration: 0; \
                        transition: glass-aberration 200ms linear; } \
               .lens:hover { glass-aberration: 1; }";
    let Some(mut ui) = session(css) else {
        return;
    };
    let aberration = |ui: &Headless| {
        let tree = ui.tree();
        let node = tree.element_registry().class_to_nodes_index()["lens"][0];
        match &tree.get_render_node(node).unwrap().props.material {
            Some(Material::Glass(glass)) => glass.aberration,
            _ => panic!("no glass material"),
        }
    };
    assert_eq!(aberration(&ui), 0.0);
    ui.hover(".lens").advance(100);
    let midway = aberration(&ui);
    assert!((0.2..0.8).contains(&midway), "midway: {midway}");
    ui.advance(200);
    assert!((aberration(&ui) - 1.0).abs() < 1e-3);
}

/// What else is on the stage the lens moves over.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Beside {
    /// Stripes and a word, all painted before the lens.
    Nothing,
    /// A box painted after the lens, which covers it where they meet.
    Over,
    /// Another pane of glass, painted before the lens.
    GlassUnder,
    /// A canvas painted before the lens.
    CanvasUnder,
    /// A pane of glass with a word on it, next to a stage that clips the lens off it.
    GlassOutside,
}

/// The width of the stage that leaves room for a pane beside it.
const NARROW: f32 = 140.0;

/// A rounded stage of stripes with a lens on it: laid at `at`, or laid at the origin and bound
/// to a place that a drag moves to `at`, frame by frame as a window paints them.
fn lens_at(at: (f32, f32), dragged: bool, beside: Beside, blur: f32) -> Option<Vec<u8>> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let mut ui = Headless::new(W, H).ok()?;
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    // Signals of this session's own: keyed ones outlive it.
    let from = (4.0_f32, 4.0_f32);
    let place = signal(from);
    let dial = signal(0.6_f32);
    ui.mount(move |_| {
        let width = if beside == Beside::GlassOutside {
            NARROW
        } else {
            W as f32
        };
        let mut stage = div()
            .w(width)
            .h(H as f32)
            .flex_shrink_0()
            .rounded(16.0)
            .overflow_clip()
            .bg(Color::BLACK)
            .relative()
            .on_drag(move |event| {
                place.set((from.0 + event.drag_delta_x, from.1 + event.drag_delta_y));
            });
        for n in 0..10 {
            stage = stage.child(stripe(n as f32 * 20.0));
        }
        stage = stage.child(
            div()
                .absolute()
                .left(20.0)
                .top(40.0)
                .child(text("Liquid").size(40.0).color(Color::RED).no_wrap()),
        );
        let patch = || div().absolute().left(100.0).top(40.0).w(60.0).h(50.0);
        stage = match beside {
            Beside::GlassUnder => stage.child(patch().effect(GlassMaterial::new().blur(6.0))),
            Beside::CanvasUnder => stage.child(
                patch().child(
                    canvas(|ctx, bounds| {
                        ctx.fill_rect(
                            Rect::new(0.0, 0.0, bounds.width, bounds.height),
                            0.0.into(),
                            Color::GREEN.into(),
                        );
                    })
                    .w(60.0)
                    .h(50.0),
                ),
            ),
            Beside::Nothing | Beside::Over | Beside::GlassOutside => stage,
        };
        // The lens is made again when its dial changes, and moved by its binding otherwise.
        let layer = stateful::<NoState>().deps([dial.id()]).on_state(move |_| {
            let lens = div()
                .absolute()
                .w(60.0)
                .h(50.0)
                .rounded(20.0)
                .effect(GlassMaterial::new().blur(blur).aberration(dial.get()));
            div().w(W as f32).h(H as f32).child(if dragged {
                lens.left(0.0)
                    .top(0.0)
                    .bind_transform_from(place, |(x, y)| Transform::translate(x, y))
            } else {
                lens.left(at.0).top(at.1)
            })
        });
        stage = stage.child(div().absolute().left(0.0).top(0.0).child(layer));
        if beside == Beside::Over {
            stage = stage.child(patch().bg(Color::BLUE));
        }
        let mut page = div().w(W as f32).h(H as f32).relative().flex_row();
        if beside == Beside::GlassOutside {
            page = page.child(
                div()
                    .absolute()
                    .left(NARROW + 4.0)
                    .top(8.0)
                    .w(52.0)
                    .h(100.0)
                    .bg(Color::GREEN),
            );
            page = page.child(
                div()
                    .absolute()
                    .left(NARROW + 8.0)
                    .top(20.0)
                    .w(44.0)
                    .h(60.0)
                    // Sharp, so that it reads a full size backdrop wherever the lens is.
                    .effect(GlassMaterial::new().blur(1.0))
                    .child(text("Pane").size(14.0).color(Color::WHITE)),
            );
        }
        page.child(stage)
    });
    ui.advance(50);
    if dragged {
        // Across the stage, off a corner of it, and out to where the lens ends.
        ui.move_to(100.0, 90.0).mouse_down();
        let end = (100.0 + at.0 - from.0, 90.0 + at.1 - from.1);
        for to in [(130.0, 100.0), (-10.0, -10.0), (150.0, 80.0), end] {
            ui.move_to(to.0, to.1).advance(50);
            let _ = ui.snapshot_fast();
        }
    }
    assert_eq!(place.get(), if dragged { at } else { from });
    Some(ui.snapshot_fast().unwrap().data)
}

/// The channels of two frames that differ by more than `by`.
fn apart(a: &[u8], b: &[u8], by: u8) -> usize {
    a.iter()
        .zip(b)
        .filter(|(a, b)| a.abs_diff(**b) > by)
        .count()
}

// One test, since sessions that mount the same scene at once share its keyed stateful.
#[test]
fn glass_a_binding_moves_draws_as_glass_laid_there() {
    // Whole inside the stage, cut by a rounded corner of it, and over what is beside it.
    for beside in [
        Beside::Nothing,
        Beside::Over,
        Beside::GlassUnder,
        Beside::CanvasUnder,
        Beside::GlassOutside,
    ] {
        for at in [(70.0, 30.0), (-10.0, -8.0), (110.0, 50.0)] {
            let (Some(laid), Some(moved)) = (
                lens_at(at, false, beside, 0.0),
                lens_at(at, true, beside, 0.0),
            ) else {
                return;
            };
            let off = apart(&laid, &moved, 2);
            assert_eq!(off, 0, "{beside:?} {at:?}: {off} channels differ");
        }
    }
    // A sharp blur reads the page at full size in both. A wide one reads it at half size where
    // the glass lies still and at full size where it moves, which its width hides.
    for (blur, by) in [(1.0, 2), (12.0, 8), (24.0, 8)] {
        let (Some(laid), Some(moved)) = (
            lens_at((70.0, 30.0), false, Beside::Nothing, blur),
            lens_at((70.0, 30.0), true, Beside::Nothing, blur),
        ) else {
            return;
        };
        let off = apart(&laid, &moved, by);
        assert_eq!(off, 0, "blur {blur}: {off} channels differ");
    }
}
