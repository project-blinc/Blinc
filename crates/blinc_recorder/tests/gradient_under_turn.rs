#![cfg(feature = "headless")]
//! A gradient follows its box under a CSS transform. A rect with a gradient background and a
//! canvas path of the same rectangle with the same gradient are each compared with the CSS
//! model: the colour at a point is the ramp at the point's place in the box's own frame, which
//! is the point mapped back through the transform.

use blinc_core::{Brush, Color, Gradient, Path, Point};
use blinc_layout::canvas::canvas;
use blinc_layout::prelude::*;
use blinc_recorder::Headless;
use blinc_theme::{BlincTheme, ColorScheme};

const BAR_W: f32 = 160.0;
const BAR_H: f32 = 30.0;
/// Radius of the radial gradient, from the centre of the bar.
const RADIUS: f32 = 60.0;
const CELL: (u32, u32) = (300, 170);

/// The most a channel may differ from the model. The pixels that match sit within half a level.
const TOLERANCE: f64 = 2.0;

const RED: [f64; 3] = [255.0, 0.0, 0.0];
const BLUE: [f64; 3] = [0.0, 0.0, 255.0];

#[derive(Clone, Copy, PartialEq)]
enum Ramp {
    /// Red at the left edge to blue at the right, along the box's long axis.
    Linear,
    /// Red at the centre to blue at `RADIUS`.
    Radial,
}

/// A transform from a stylesheet, the matrix it makes from the box's frame to the screen, and the
/// gradient to compare under it.
struct Case {
    name: &'static str,
    rule: &'static str,
    /// `[[a, c], [b, d]]`: screen x = a x + c y, screen y = b x + d y, about the centre.
    matrix: [[f64; 2]; 2],
    ramp: Ramp,
    /// Whether the canvas path is compared as well as the rect. A path fill draws a radial
    /// gradient as a circle in screen space, which is the ellipse CSS draws only when the map
    /// keeps angles.
    path: bool,
}

fn cases() -> Vec<Case> {
    let turn = 35f64.to_radians();
    let skew = 20f64.to_radians();
    vec![
        Case {
            name: "not turned",
            rule: "",
            matrix: [[1.0, 0.0], [0.0, 1.0]],
            ramp: Ramp::Linear,
            path: true,
        },
        Case {
            name: "turned 35 degrees",
            rule: "rotate(35deg)",
            matrix: [[turn.cos(), -turn.sin()], [turn.sin(), turn.cos()]],
            ramp: Ramp::Linear,
            path: true,
        },
        Case {
            name: "turned 35 degrees, radial",
            rule: "rotate(35deg)",
            matrix: [[turn.cos(), -turn.sin()], [turn.sin(), turn.cos()]],
            ramp: Ramp::Radial,
            path: true,
        },
        Case {
            name: "scaled 1.5 by 2, radial",
            rule: "scale(1.5, 2)",
            matrix: [[1.5, 0.0], [0.0, 2.0]],
            ramp: Ramp::Radial,
            path: false,
        },
        Case {
            name: "scaled 1.5 by 2",
            rule: "scale(1.5, 2)",
            matrix: [[1.5, 0.0], [0.0, 2.0]],
            ramp: Ramp::Linear,
            path: true,
        },
        Case {
            name: "skewed 20 degrees",
            rule: "skewX(20deg)",
            matrix: [[1.0, skew.tan()], [0.0, 1.0]],
            ramp: Ramp::Linear,
            path: true,
        },
        Case {
            name: "skewed 20 degrees, radial",
            rule: "skewX(20deg)",
            matrix: [[1.0, skew.tan()], [0.0, 1.0]],
            ramp: Ramp::Radial,
            path: false,
        },
    ]
}

/// Top left corner of a bar: the rect in the left column of its row, the path in the right.
fn corner(row: usize, path: bool) -> (f32, f32) {
    let (w, h) = (CELL.0 as f32, CELL.1 as f32);
    (
        if path { w } else { 0.0 } + (w - BAR_W) / 2.0,
        row as f32 * h + (h - BAR_H) / 2.0,
    )
}

fn stylesheet(cases: &[Case]) -> String {
    let mut css = format!(
        ".bar {{ position: absolute; width: {BAR_W}px; height: {BAR_H}px; }}\n\
         .linear {{ background: linear-gradient(90deg, #ff0000, #0000ff); }}\n"
    );
    for (row, case) in cases.iter().enumerate() {
        let (rect, path) = (corner(row, false), corner(row, true));
        css += &format!(
            "#rect-{row} {{ left: {}px; top: {}px; }}\n#path-{row} {{ left: {}px; top: {}px; }}\n",
            rect.0, rect.1, path.0, path.1
        );
        if !case.rule.is_empty() {
            css += &format!(".turn-{row} {{ transform: {}; }}\n", case.rule);
        }
    }
    css
}

fn brush(ramp: Ramp) -> Brush {
    let (red, blue) = (Color::rgb(1.0, 0.0, 0.0), Color::rgb(0.0, 0.0, 1.0));
    Brush::Gradient(match ramp {
        Ramp::Linear => Gradient::linear(Point::new(0.0, 0.0), Point::new(BAR_W, 0.0), red, blue),
        Ramp::Radial => Gradient::radial(Point::new(BAR_W / 2.0, BAR_H / 2.0), RADIUS, red, blue),
    })
}

fn session(cases: &[Case]) -> Option<Headless> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let (w, h) = (CELL.0 * 2, CELL.1 * cases.len() as u32);
    let mut ui = Headless::new(w, h).ok()?;
    ui.theme(
        BlincTheme::bundle().with_css(stylesheet(cases)),
        ColorScheme::Light,
    );
    let ramps: Vec<(bool, Ramp)> = cases.iter().map(|c| (!c.rule.is_empty(), c.ramp)).collect();
    ui.mount(move |_| {
        let mut page = div().w(w as f32).h(h as f32).bg(Color::WHITE);
        for (row, &(turned, ramp)) in ramps.iter().enumerate() {
            let turn = format!("turn-{row}");
            let mut rect = div().id(format!("rect-{row}")).class("bar");
            rect = match ramp {
                Ramp::Linear => rect.class("linear"),
                Ramp::Radial => rect.background(brush(ramp)),
            };
            // A canvas takes no selector, so a box with the rule holds it and turns it.
            let fill = canvas(move |ctx, _| {
                let bar = Path::new()
                    .move_to(0.0, 0.0)
                    .line_to(BAR_W, 0.0)
                    .line_to(BAR_W, BAR_H)
                    .line_to(0.0, BAR_H)
                    .close();
                ctx.fill_path(&bar, brush(ramp));
            })
            .redraw_while(|| false)
            .w(BAR_W)
            .h(BAR_H);
            let mut path = div().id(format!("path-{row}")).class("bar").child(fill);
            if turned {
                rect = rect.class(&turn);
                path = path.class(&turn);
            }
            page = page.child(rect).child(path);
        }
        page
    });
    ui.leave().settle();
    Some(ui)
}

/// What a comparison found.
struct Report {
    checked: u32,
    worst: f64,
    first_bad: Option<String>,
}

/// Compares the pixels inside a bar, at each pixel's centre, with the ramp at the pixel's place
/// in the bar's own frame. `centre` is the centre of the bar on the screen.
fn compare(ui: &mut Headless, centre: (f64, f64), case: &Case) -> Report {
    let frame = ui.snapshot().unwrap();
    let [[a, c], [b, d]] = case.matrix;
    let det = a * d - b * c;
    let (half_w, half_h) = (f64::from(BAR_W) / 2.0, f64::from(BAR_H) / 2.0);
    // The antialiased edge of the bar is not compared.
    let margin = 2.5;
    let mut report = Report {
        checked: 0,
        worst: 0.0,
        first_bad: None,
    };
    for y in 0..frame.height {
        for x in 0..frame.width {
            let (dx, dy) = (f64::from(x) + 0.5 - centre.0, f64::from(y) + 0.5 - centre.1);
            // The pixel in the bar's own frame, from the centre of the bar.
            let (lx, ly) = ((d * dx - c * dy) / det, (-b * dx + a * dy) / det);
            if lx.abs() > half_w - margin || ly.abs() > half_h - margin {
                continue;
            }
            let t = match case.ramp {
                Ramp::Linear => (lx + half_w) / f64::from(BAR_W),
                Ramp::Radial => (lx.hypot(ly) / f64::from(RADIUS)).min(1.0),
            };
            let want = [0, 1, 2].map(|i| RED[i] + (BLUE[i] - RED[i]) * t);
            let got = frame.get_pixel(x, y).unwrap();
            let off = (0..3)
                .map(|i| (f64::from(got[i]) - want[i]).abs())
                .fold(0.0, f64::max);
            report.worst = report.worst.max(off);
            if off > TOLERANCE && report.first_bad.is_none() {
                report.first_bad = Some(format!(
                    "at {x},{y}: {got:?}, CSS gives {want:?} (t = {t:.3})"
                ));
            }
            report.checked += 1;
        }
    }
    report
}

#[test]
fn a_gradient_follows_its_box_under_a_transform_in_a_rect_and_in_a_path() {
    let cases = cases();
    let Some(mut ui) = session(&cases) else {
        return;
    };
    let mut failures = Vec::new();
    for (row, case) in cases.iter().enumerate() {
        for path in [false, true] {
            if path && !case.path {
                continue;
            }
            let (left, top) = corner(row, path);
            let centre = (f64::from(left + BAR_W / 2.0), f64::from(top + BAR_H / 2.0));
            let what = format!("{} {}", if path { "path" } else { "rect" }, case.name);
            let report = compare(&mut ui, centre, case);
            eprintln!(
                "{what}: {} pixels, worst channel error {:.2}",
                report.checked, report.worst
            );
            if report.checked < 1000 {
                failures.push(format!("{what}: only {} pixels", report.checked));
            }
            if let Some(bad) = report.first_bad {
                failures.push(format!("{what} {bad}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
