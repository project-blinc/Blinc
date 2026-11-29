#![cfg(feature = "headless")]
//! The rim of liquid glass is tuned by CSS: `glass-aberration` parts its colours, and eases with a
//! transition.

use blinc_core::Color;
use blinc_layout::Material;
use blinc_layout::div::{Div, div};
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
