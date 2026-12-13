#![cfg(feature = "headless")]
//! A linear gradient follows the long axis of its box when a CSS rotate turns the box. A rect
//! with a gradient background and a canvas path of the same rectangle with the same gradient
//! are each compared with the CSS model: the colour at a point is the ramp at the point's
//! distance along the turned axis.

use blinc_core::{Brush, Color, Gradient, Path, Point};
use blinc_layout::canvas::canvas;
use blinc_layout::prelude::*;
use blinc_recorder::Headless;
use blinc_theme::{BlincTheme, ColorScheme};

const BAR_W: f32 = 160.0;
const BAR_H: f32 = 30.0;
const W: u32 = 300;
const H: u32 = 370;

// The theme stylesheet is process-wide, and concurrent sessions in one process can
// lose it, so every case shares one sheet and one test.
const CSS: &str = "
    .bar { position: absolute; width: 160px; height: 30px; }
    .turned { transform: rotate(35deg); }
    #rect { left: 50px; top: 100px; background: linear-gradient(90deg, #ff0000, #0000ff); }
    #path { left: 50px; top: 230px; }
    #rect-flat { left: 50px; top: 10px; background: linear-gradient(90deg, #ff0000, #0000ff); }
    #path-flat { left: 50px; top: 330px; }
";

const RED: [f64; 3] = [255.0, 0.0, 0.0];
const BLUE: [f64; 3] = [0.0, 0.0, 255.0];

fn session() -> Option<Headless> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let mut ui = Headless::new(W, H).ok()?;
    ui.theme(BlincTheme::bundle().with_css(CSS), ColorScheme::Light);
    ui.mount(|_| {
        // A canvas takes no selector, so a box with the rule holds it and turns it.
        let path_bar = |id: &str| {
            let fill = canvas(|ctx, _| {
                let bar = Path::new()
                    .move_to(0.0, 0.0)
                    .line_to(BAR_W, 0.0)
                    .line_to(BAR_W, BAR_H)
                    .line_to(0.0, BAR_H)
                    .close();
                let ramp = Gradient::linear(
                    Point::new(0.0, 0.0),
                    Point::new(BAR_W, 0.0),
                    Color::rgb(1.0, 0.0, 0.0),
                    Color::rgb(0.0, 0.0, 1.0),
                );
                ctx.fill_path(&bar, Brush::Gradient(ramp));
            })
            .redraw_while(|| false)
            .w(BAR_W)
            .h(BAR_H);
            div().id(id).class("bar").child(fill)
        };
        div()
            .w(W as f32)
            .h(H as f32)
            .bg(Color::WHITE)
            .child(div().id("rect").class("bar").class("turned"))
            .child(path_bar("path").class("turned"))
            .child(div().id("rect-flat").class("bar"))
            .child(path_bar("path-flat"))
    });
    ui.leave().settle();
    Some(ui)
}

/// Checks the pixels inside a bar, at each pixel's centre, against the ramp at the pixel's
/// distance along the bar's long axis. `centre` is the bar's centre and `turn` its rotation in
/// radians. Returns how many pixels were compared and the largest channel error.
fn compare(ui: &mut Headless, what: &str, centre: (f64, f64), turn: f64) -> (u32, f64) {
    let frame = ui.snapshot().unwrap();
    let (cos, sin) = (turn.cos(), turn.sin());
    let (half_w, half_h) = (f64::from(BAR_W) / 2.0, f64::from(BAR_H) / 2.0);
    // The antialiased edge of the bar is not compared.
    let margin = 2.0;
    let (mut checked, mut worst) = (0, 0.0f64);
    for y in 0..H {
        for x in 0..W {
            let (dx, dy) = (f64::from(x) + 0.5 - centre.0, f64::from(y) + 0.5 - centre.1);
            let (along, across) = (dx * cos + dy * sin, -dx * sin + dy * cos);
            if along.abs() > half_w - margin || across.abs() > half_h - margin {
                continue;
            }
            let t = (along + half_w) / f64::from(BAR_W);
            let want = [0, 1, 2].map(|i| RED[i] + (BLUE[i] - RED[i]) * t);
            let got = frame.get_pixel(x, y).unwrap();
            let off = (0..3)
                .map(|i| (f64::from(got[i]) - want[i]).abs())
                .fold(0.0, f64::max);
            worst = worst.max(off);
            assert!(
                off <= 4.0,
                "{what} at {x},{y}: {got:?}, CSS gives {want:?} (t = {t:.3})"
            );
            checked += 1;
        }
    }
    assert!(checked > 1000, "{what}: only {checked} pixels");
    (checked, worst)
}

#[test]
fn a_gradient_follows_the_turned_box_in_a_rect_and_in_a_path() {
    let Some(mut ui) = session() else {
        return;
    };
    let turn = 35f64.to_radians();
    let (cx, half_h) = (50.0 + f64::from(BAR_W) / 2.0, f64::from(BAR_H) / 2.0);
    for (what, top, turn) in [
        ("a rect, not turned", 10.0, 0.0),
        ("a path, not turned", 330.0, 0.0),
        ("a rect turned 35 degrees", 100.0, turn),
        ("a path turned 35 degrees", 230.0, turn),
    ] {
        let (checked, worst) = compare(&mut ui, what, (cx, top + half_h), turn);
        eprintln!("{what}: {checked} pixels, worst channel error {worst}");
    }
}
