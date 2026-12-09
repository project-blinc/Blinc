#![cfg(feature = "headless")]
//! A gradient with more than two stops paints each stop where it sits. A fill is probed along a
//! 300 px bar at (20, 20), on a black page.

use blinc_layout::prelude::*;
use blinc_recorder::Headless;
use blinc_theme::{ColorScheme, HybridTheme};

/// The bar's left edge, and its width.
const LEFT: u32 = 20;
const WIDTH: u32 = 300;

/// The pixel at `share` of the way along the bar, for the fill `background`.
fn along(background: &str, shares: &[f32]) -> Option<Vec<[u8; 4]>> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let mut ui = Headless::new(360, 100).ok()?;
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    ui.css(&format!(
        ".page {{ padding: 20px; background: #000000; }} \
         .b {{ width: {WIDTH}px; height: 40px; background: {background}; }}"
    ));
    ui.mount(move |_| {
        div()
            .w_full()
            .h_full()
            .class("page")
            .child(div().class("b"))
    });
    ui.settle();
    let frame = ui.snapshot().ok()?;
    Some(
        shares
            .iter()
            .map(|share| {
                let x = LEFT + (share * WIDTH as f32) as u32;
                frame
                    .get_pixel(x.min(LEFT + WIDTH - 1), 40)
                    .expect("a pixel")
            })
            .collect(),
    )
}

fn near(pixel: [u8; 4], rgb: [u8; 3], slack: u8) -> bool {
    (0..3).all(|i| pixel[i].abs_diff(rgb[i]) <= slack)
}

// The theme stylesheet is process-wide, and concurrent sessions in one process can lose it, so
// every case runs in one test.
#[test]
fn a_middle_stop_is_painted_where_it_sits() {
    let Some(pixels) = along(
        "linear-gradient(90deg, #ff0000 0%, #0000ff 50%, #00ff00 100%)",
        &[0.02, 0.5, 0.98],
    ) else {
        return;
    };
    eprintln!("three stops at 2%, 50%, 98%: {pixels:?}");
    assert!(
        near(pixels[0], [255, 0, 0], 12),
        "the first stop: {:?}",
        pixels[0]
    );
    assert!(
        near(pixels[1], [0, 0, 255], 12),
        "the middle stop: {:?}",
        pixels[1]
    );
    assert!(
        near(pixels[2], [0, 255, 0], 12),
        "the last stop: {:?}",
        pixels[2]
    );
}

#[test]
fn stops_that_do_not_span_the_line_leave_it_flat_outside_them() {
    let Some(pixels) = along(
        "linear-gradient(90deg, #ff0000 30%, #0000ff 70%)",
        &[0.1, 0.5, 0.9],
    ) else {
        return;
    };
    eprintln!("two stops at 30%, 70%, probed at 10%, 50%, 90%: {pixels:?}");
    assert!(
        near(pixels[0], [255, 0, 0], 12),
        "before the first stop: {:?}",
        pixels[0]
    );
    assert!(
        near(pixels[2], [0, 0, 255], 12),
        "after the last stop: {:?}",
        pixels[2]
    );
}

#[test]
fn stops_outside_the_box_are_kept() {
    let Some(pixels) = along(
        "linear-gradient(90deg, #ff0000 -100%, #0000ff 100%)",
        &[0.02, 0.5, 0.98],
    ) else {
        return;
    };
    eprintln!("-100% to 100%, probed at 2%, 50%, 98%: {pixels:?}");
    // The line runs from -100% to 100% of the box, so the box shows its second half: the left
    // edge is halfway between the stops, and the right edge is the last stop.
    assert!(
        near(pixels[0], [125, 0, 130], 24),
        "the left edge: {:?}",
        pixels[0]
    );
    assert!(
        near(pixels[1], [64, 0, 191], 24),
        "the middle: {:?}",
        pixels[1]
    );
    assert!(
        near(pixels[2], [3, 0, 252], 24),
        "the right edge: {:?}",
        pixels[2]
    );
}
