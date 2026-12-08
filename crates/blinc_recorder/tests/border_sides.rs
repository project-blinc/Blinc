#![cfg(feature = "headless")]
//! A border on one side paints that side and no other. A top border alone used to paint all four
//! sides, because the shaders read a width on the top and nothing else as one width for every
//! side. The sides are probed in the middle of each band, in a 200 by 100 box at (20, 20).

use blinc_core::Color;
use blinc_layout::prelude::*;
use blinc_recorder::Headless;
use blinc_theme::{ColorScheme, HybridTheme};

/// The middle of the top, right, bottom and left bands of a 3 px border.
const PROBES: [(u32, u32); 4] = [(120, 21), (218, 70), (120, 118), (21, 70)];

fn paint(css: &str, build: impl Fn() -> Div + 'static) -> Option<[[u8; 4]; 4]> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let mut ui = Headless::new(260, 160).ok()?;
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    ui.css(css);
    ui.mount(move |_| div().w_full().h_full().class("page").child(build()));
    ui.settle();
    let frame = ui.snapshot().ok()?;
    Some(PROBES.map(|(x, y)| frame.get_pixel(x, y).expect("a pixel")))
}

fn near(pixel: [u8; 4], rgb: [u8; 3]) -> bool {
    (0..3).all(|i| pixel[i].abs_diff(rgb[i]) <= 3)
}

const WHITE: [u8; 3] = [255, 255, 255];
const RED: [u8; 3] = [255, 0, 0];
const BLACK: [u8; 3] = [0, 0, 0];
const GREY: [u8; 3] = [51, 51, 51];

// The theme stylesheet is process-wide, and concurrent sessions in one process can lose it, so
// every case runs in one test.
#[test]
fn a_border_on_one_side_paints_only_that_side() {
    // The rule, and the colours of the top, right, bottom and left bands.
    let cases: [(&str, [[u8; 3]; 4]); 8] = [
        (
            "border-top: 3px solid #ffffff;",
            [WHITE, BLACK, BLACK, BLACK],
        ),
        (
            "border-right: 3px solid #ffffff;",
            [BLACK, WHITE, BLACK, BLACK],
        ),
        (
            "border-bottom: 3px solid #ffffff;",
            [BLACK, BLACK, WHITE, BLACK],
        ),
        (
            "border-left: 3px solid #ffffff;",
            [BLACK, BLACK, BLACK, WHITE],
        ),
        (
            "border-top: 3px solid #ffffff; background: #333333;",
            [WHITE, GREY, GREY, GREY],
        ),
        (
            "border-top: 3px solid #ffffff; border-radius: 8px;",
            [WHITE, BLACK, BLACK, BLACK],
        ),
        (
            "border-top-width: 3px; border-top-color: #ffffff;",
            [WHITE, BLACK, BLACK, BLACK],
        ),
        (
            "border-top: 3px solid #ffffff; border-bottom: 3px solid #ff0000;",
            [WHITE, BLACK, RED, BLACK],
        ),
    ];
    for (rule, bands) in cases {
        let css = format!(
            ".page {{ padding: 20px; background: #000000; }} \
             .b {{ width: 200px; height: 100px; {rule} }}"
        );
        let Some(pixels) = paint(&css, || div().class("b")) else {
            return;
        };
        for (side, (pixel, band)) in ["top", "right", "bottom", "left"]
            .iter()
            .zip(pixels.into_iter().zip(bands))
        {
            assert!(
                near(pixel, band),
                "`{rule}`: the {side} band is {pixel:?}, expected {band:?}"
            );
        }
    }
}

#[test]
fn a_top_border_set_from_rust_paints_only_the_top() {
    let css = ".page { padding: 20px; background: #000000; } .b { width: 200px; height: 100px; }";
    let Some(pixels) = paint(css, || div().class("b").border_top(3.0, Color::WHITE)) else {
        return;
    };
    let expected = [WHITE, BLACK, BLACK, BLACK];
    for (side, (pixel, band)) in ["top", "right", "bottom", "left"]
        .iter()
        .zip(pixels.into_iter().zip(expected))
    {
        assert!(near(pixel, band), "the {side} band is {pixel:?}");
    }
}
