#![cfg(feature = "headless")]
//! A gradient with more than two stops paints each stop where it sits. A fill is probed along a
//! 300 px bar at (20, 20), on a black page.

use blinc_core::{Brush, Color, DrawContext, Gradient, GradientStop, Path, Point, Rect, Stroke};
use blinc_layout::canvas::canvas;
use blinc_layout::prelude::*;
use blinc_recorder::Headless;
use blinc_theme::{ColorScheme, HybridTheme};

/// The bar's left edge, and its width.
const LEFT: u32 = 20;
const WIDTH: u32 = 300;

/// The pixel at `share` of the way along the bar, for the fill `background`.
fn along(background: &str, shares: &[f32]) -> Option<Vec<[u8; 4]>> {
    along_with(background, "", shares)
}

/// [`along`] for a bar that `extra` also styles.
fn along_with(background: &str, extra: &str, shares: &[f32]) -> Option<Vec<[u8; 4]>> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let mut ui = Headless::new(360, 100).ok()?;
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    ui.css(&format!(
        ".page {{ padding: 20px; background: #000000; }} \
         .b {{ width: {WIDTH}px; height: 40px; background: {background}; {extra} }}"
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

/// What a canvas of `WIDTH` by `height` paints with the three stops of the bar tests: red at the
/// start, blue in the middle, green at the end of a line across the canvas.
#[derive(Clone, Copy)]
enum Shape {
    PathFill,
    RadialPathFill,
    Stroke,
    CircleFill,
    /// A notch with rounded corners, which has its own primitive and pipeline.
    NotchFill,
    /// A rect drawn with the native per-side border call, which has its own primitive.
    SideBorderFill,
    /// A path fill under half opacity, with two stops.
    FadedTwoStops,
    /// A path fill under half opacity, with three stops.
    FadedThreeStops,
}

fn three_stops() -> Vec<GradientStop> {
    vec![
        GradientStop::new(0.0, Color::rgb(1.0, 0.0, 0.0)),
        GradientStop::new(0.5, Color::rgb(0.0, 0.0, 1.0)),
        GradientStop::new(1.0, Color::rgb(0.0, 1.0, 0.0)),
    ]
}

fn paint(ctx: &mut dyn DrawContext, shape: Shape, height: f32) {
    let w = WIDTH as f32;
    let across =
        Gradient::linear_with_stops(Point::new(0.0, 0.0), Point::new(w, 0.0), three_stops());
    match shape {
        Shape::PathFill => {
            let path = Path::rect(Rect::new(0.0, 0.0, w, height));
            ctx.fill_path(&path, Brush::Gradient(across));
        }
        Shape::RadialPathFill => {
            let path = Path::rect(Rect::new(0.0, 0.0, w, height));
            let radial =
                Gradient::radial_with_stops(Point::new(0.0, height / 2.0), w, three_stops());
            ctx.fill_path(&path, Brush::Gradient(radial));
        }
        Shape::Stroke => {
            let line = Path::new()
                .move_to(0.0, height / 2.0)
                .line_to(w, height / 2.0);
            ctx.stroke_path(&line, &Stroke::new(height / 2.0), Brush::Gradient(across));
        }
        Shape::FadedTwoStops | Shape::FadedThreeStops => {
            let stops = match shape {
                Shape::FadedTwoStops => vec![
                    GradientStop::new(0.0, Color::rgb(1.0, 0.0, 0.0)),
                    GradientStop::new(1.0, Color::rgb(0.0, 1.0, 0.0)),
                ],
                _ => three_stops(),
            };
            let faded =
                Gradient::linear_with_stops(Point::new(0.0, 0.0), Point::new(w, 0.0), stops);
            ctx.push_opacity(0.5);
            ctx.fill_path(
                &Path::rect(Rect::new(0.0, 0.0, w, height)),
                Brush::Gradient(faded),
            );
            ctx.pop_opacity();
        }
        Shape::NotchFill => {
            ctx.fill_notch(
                Rect::new(0.0, 0.0, w, height),
                [6.0; 4],
                [0.0; 4],
                [0.0; 4],
                [0.0; 4],
                None,
                None,
                Brush::Gradient(across),
            );
        }
        Shape::SideBorderFill => {
            ctx.fill_rect_with_per_side_border(
                Rect::new(0.0, 0.0, w, height),
                blinc_core::CornerRadius::uniform(0.0),
                Brush::Gradient(across),
                [4.0, 0.0, 0.0, 0.0],
                Color::rgb(1.0, 1.0, 1.0),
            );
        }
        Shape::CircleFill => {
            ctx.fill_circle(
                Point::new(w / 2.0, height / 2.0),
                w / 2.0,
                Brush::Gradient(across),
            );
        }
    }
}

/// The pixels of a `WIDTH` by `height` canvas painted as `shape`, at 2%, 50% and 98% of the way
/// across its middle row.
fn canvas_along(shape: Shape, height: f32) -> Option<Vec<[u8; 4]>> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let mut ui = Headless::new(WIDTH + 40, height as u32 + 40).ok()?;
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    ui.css(".page { padding: 20px; background: #000000; }");
    ui.mount(move |_| {
        div().w_full().h_full().class("page").child(
            canvas(move |ctx, _| paint(ctx, shape, height))
                .w(WIDTH as f32)
                .h(height),
        )
    });
    ui.settle();
    let frame = ui.snapshot().ok()?;
    let y = 20 + (height / 2.0) as u32;
    Some(
        [0.02f32, 0.5, 0.98]
            .iter()
            .map(|share| {
                let x = LEFT + (share * WIDTH as f32) as u32;
                frame
                    .get_pixel(x.min(LEFT + WIDTH - 1), y)
                    .expect("a pixel")
            })
            .collect(),
    )
}

fn red_blue_green(name: &str, pixels: &[[u8; 4]]) {
    eprintln!("{name}: {pixels:?}");
    assert!(
        near(pixels[0], [255, 0, 0], 40),
        "{name}, the first stop: {:?}",
        pixels[0]
    );
    assert!(
        near(pixels[1], [0, 0, 255], 20),
        "{name}, the middle stop: {:?}",
        pixels[1]
    );
    assert!(
        near(pixels[2], [0, 255, 0], 40),
        "{name}, the last stop: {:?}",
        pixels[2]
    );
}

#[test]
fn a_path_fill_paints_a_middle_stop_where_it_sits() {
    let Some(pixels) = canvas_along(Shape::PathFill, 40.0) else {
        return;
    };
    red_blue_green("path fill", &pixels);
}

#[test]
fn a_radial_path_fill_paints_a_middle_stop_where_it_sits() {
    let Some(pixels) = canvas_along(Shape::RadialPathFill, 40.0) else {
        return;
    };
    red_blue_green("radial path fill", &pixels);
}

#[test]
fn a_stroke_paints_a_middle_stop_where_it_sits() {
    let Some(pixels) = canvas_along(Shape::Stroke, 40.0) else {
        return;
    };
    red_blue_green("stroke", &pixels);
}

#[test]
fn a_circle_fill_paints_a_middle_stop_where_it_sits() {
    let Some(pixels) = canvas_along(Shape::CircleFill, 300.0) else {
        return;
    };
    red_blue_green("circle fill", &pixels);
}

#[test]
fn a_notch_fill_paints_a_middle_stop_where_it_sits() {
    let Some(pixels) = canvas_along(Shape::NotchFill, 40.0) else {
        return;
    };
    red_blue_green("notch fill", &pixels);
}

#[test]
fn a_native_per_side_border_rect_paints_a_middle_stop_where_it_sits() {
    let Some(pixels) = canvas_along(Shape::SideBorderFill, 40.0) else {
        return;
    };
    red_blue_green("per-side border rect", &pixels);
}

#[test]
fn a_css_box_with_a_side_border_paints_a_middle_stop_where_it_sits() {
    let Some(pixels) = along_with(
        "linear-gradient(90deg, #ff0000 0%, #0000ff 50%, #00ff00 100%)",
        "border-top: 4px solid #ffffff;",
        &[0.02, 0.5, 0.98],
    ) else {
        return;
    };
    red_blue_green("css box with a side border", &pixels);
}

#[test]
fn a_path_fill_under_opacity_fades_with_two_stops_and_with_three() {
    let Some(two) = canvas_along(Shape::FadedTwoStops, 40.0) else {
        return;
    };
    let Some(three) = canvas_along(Shape::FadedThreeStops, 40.0) else {
        return;
    };
    eprintln!("half opacity, two stops: {two:?}, three stops: {three:?}");
    // Red at half opacity over black.
    assert!(near(two[0], [127, 0, 0], 30), "two stops: {:?}", two[0]);
    assert!(
        near(three[0], [127, 0, 0], 30),
        "three stops: {:?}",
        three[0]
    );
}
