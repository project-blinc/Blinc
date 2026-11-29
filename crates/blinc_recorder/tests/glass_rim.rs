#![cfg(feature = "headless")]
//! The rim of liquid glass is tuned by CSS: `glass-aberration` parts its colours, and eases with a
//! transition. A lens a binding moves draws as one laid there does.

use blinc_core::{Color, Transform};
use blinc_layout::div::{Div, div};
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

/// A rounded stage of stripes with a clear lens on it: laid at `at`, or laid at the origin and
/// bound to a place that a drag moves to `at`.
fn lens_at(at: (f32, f32), dragged: bool) -> Option<Vec<u8>> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let mut ui = Headless::new(W, H).ok()?;
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    ui.mount(move |ctx| {
        let from = (4.0_f32, 4.0_f32);
        let place = ctx.use_signal(from);
        let mut stage = div()
            .w(W as f32)
            .h(H as f32)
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
        let lens = div()
            .absolute()
            .w(60.0)
            .h(50.0)
            .rounded(20.0)
            .effect(GlassMaterial::new().blur(0.0));
        stage.child(if dragged {
            lens.left(0.0)
                .top(0.0)
                .bind_transform_from(place, |(x, y)| Transform::translate(x, y))
        } else {
            lens.left(at.0).top(at.1)
        })
    });
    ui.advance(50);
    if dragged {
        // Into a corner the stage cuts, and out to where the lens ends.
        ui.move_to(150.0, 100.0).mouse_down();
        for to in [(40.0, 40.0), (150.0 + at.0 - 4.0, 100.0 + at.1 - 4.0)] {
            ui.move_to(to.0, to.1).advance(50);
            let _ = ui.snapshot();
        }
        ui.mouse_up();
    }
    ui.leave().settle();
    Some(ui.snapshot().unwrap().data)
}

#[test]
fn glass_a_binding_moves_draws_as_glass_laid_there() {
    // Whole inside the stage, and cut by a rounded corner of it.
    for at in [(70.0, 30.0), (-10.0, -8.0)] {
        let (Some(laid), Some(moved)) = (lens_at(at, false), lens_at(at, true)) else {
            return;
        };
        let apart = laid
            .iter()
            .zip(&moved)
            .filter(|(a, b)| a.abs_diff(**b) > 2)
            .count();
        assert_eq!(apart, 0, "{at:?}: {apart} channels differ");
    }
}
