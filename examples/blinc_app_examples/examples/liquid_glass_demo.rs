//! Liquid glass demo
//!
//! Liquid glass with chromatic aberration: panels whose colours part at the rim from not at all
//! to the most, over discs and type, and a lens to drag with its rim, blur and tint on dials.
//!
//! Run with `cargo run -p blinc_app_examples --features cn --example liquid_glass_demo`.

use blinc_app::{
    prelude::*,
    windowed::{WindowedApp, WindowedContext},
};
use blinc_cn::{cn, cn_bundle};
use blinc_core::{Color, Transform, reactive::Signal};
use blinc_layout::prelude::NoState;

const WIDTH: f32 = 880.0;
const RANGE_HEIGHT: f32 = 250.0;
const LENS_HEIGHT: f32 = 340.0;
const PHOTO: &str =
    "examples/blinc_app_examples/examples/assets/stormy-plains-illuminated-stockcake.webp";
/// The aberrations the row of panels shows.
const RANGE: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

pub fn theme_bundle() -> ThemeBundle {
    cn_bundle().with_css(
        r#"
        .glass-demo { background: var(--background); color: var(--text-primary); }
        .glass-demo-heading { font-size: 22px; font-weight: 600; }
        .glass-demo-caption { color: var(--text-secondary); font-size: 13px; }
    "#,
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::INFO.into()),
        )
        .init();
    WindowedApp::run_with_theme(
        WindowConfig {
            title: "Liquid glass".into(),
            width: 928,
            height: 960,
            ..Default::default()
        },
        theme_bundle(),
        blinc_theme::ColorScheme::Dark,
        build_ui,
    )
}

/// What the lens takes from its dials, and where it is.
#[derive(Clone, Copy)]
struct Lens {
    at: Signal<(f32, f32)>,
    aberration: Signal<f32>,
    bevel: Signal<f32>,
    blur: Signal<f32>,
    tint: Signal<f32>,
    shape: Signal<String>,
}

impl Lens {
    /// Width, height and corner radius of the chosen shape.
    fn shape(&self) -> (f32, f32, f32) {
        match self.shape.get().as_str() {
            "pill" => (320.0, 110.0, 55.0),
            "slab" => (280.0, 180.0, 44.0),
            _ => (190.0, 190.0, 95.0),
        }
    }
}

pub fn build_ui(ctx: &mut WindowedContext) -> impl ElementBuilder + use<> {
    let lens = Lens {
        at: ctx.use_signal((300.0, 80.0)),
        aberration: ctx.use_signal(0.6),
        bevel: ctx.use_signal(1.0),
        blur: ctx.use_signal(0.0),
        tint: ctx.use_signal(0.04),
        shape: ctx.use_signal("circle".to_string()),
    };
    // Where the lens was when a drag began.
    let grabbed = ctx.use_signal((300.0_f32, 80.0_f32));

    scroll().w(ctx.width).h(ctx.height).child(
        div()
            .class("glass-demo")
            .w_full()
            .p(6.0)
            .flex_col()
            .gap(4.0)
            .child(text("Chromatic aberration, 0 to 1").class("glass-demo-heading"))
            .child(
                text("Each rim bends what is behind it. Its colours part further as aberration rises.")
                    .class("glass-demo-caption"),
            )
            .child(range_stage())
            .child(text("A lens to drag").class("glass-demo-heading"))
            .child(
                text("Drag across the picture. The dials set the rim, the blur and the tint.")
                    .class("glass-demo-caption"),
            )
            .child(lens_stage(lens, grabbed))
            .child(dials(lens)),
    )
}

/// Nearly clear liquid glass: the rim shows what the dials do.
fn glass(aberration: f32, bevel: f32, blur: f32, tint: f32) -> GlassMaterial {
    GlassMaterial::new()
        .blur(blur)
        .tint_rgba(1.0, 1.0, 1.0, tint)
        .aberration(aberration)
        .bevel(bevel)
        .border(1.2)
}

/// A rounded disc of `colour` centred at `(x, y)`.
fn disc(x: f32, y: f32, radius: f32, colour: u32) -> Div {
    div()
        .absolute()
        .left(x - radius)
        .top(y - radius)
        .w(radius * 2.0)
        .h(radius * 2.0)
        .rounded(radius)
        .bg(Color::from_hex(colour))
}

/// A line of white type, which shows the rim's bending and colour fringes best.
fn line(top: f32, size: f32, words: &str) -> Div {
    div().absolute().left(24.0).top(top).child(
        text(words)
            .size(size)
            .weight(FontWeight::Bold)
            .color(Color::WHITE)
            .no_wrap(),
    )
}

/// A white rule across a stage.
fn rule(top: f32) -> Div {
    div()
        .absolute()
        .left(0.0)
        .top(top)
        .w(WIDTH)
        .h(2.0)
        .bg(Color::rgba(1.0, 1.0, 1.0, 0.9))
}

fn range_stage() -> Div {
    let discs = [
        (60.0, 50.0, 60.0, 0x2563eb),
        (200.0, 180.0, 70.0, 0xdc2626),
        (330.0, 40.0, 50.0, 0xf59e0b),
        (460.0, 200.0, 65.0, 0x16a34a),
        (600.0, 60.0, 70.0, 0x9333ea),
        (720.0, 190.0, 55.0, 0x0891b2),
        (850.0, 50.0, 60.0, 0xdb2777),
    ];
    let mut stage = div()
        .relative()
        .w(WIDTH)
        .h(RANGE_HEIGHT)
        .rounded(16.0)
        .overflow_clip()
        .bg(Color::from_hex(0x0b1020));
    for (x, y, radius, colour) in discs {
        stage = stage.child(disc(x, y, radius, colour));
    }
    stage = stage
        .child(rule(70.0))
        .child(line(94.0, 34.0, "Light bends at the edge of the glass"))
        .child(rule(176.0));
    let (width, gap) = (152.0, 18.0);
    let first = (WIDTH - width * RANGE.len() as f32 - gap * (RANGE.len() - 1) as f32) / 2.0;
    for (n, aberration) in RANGE.into_iter().enumerate() {
        stage = stage.child(
            div()
                .absolute()
                .left(first + n as f32 * (width + gap))
                .top(45.0)
                .w(width)
                .h(160.0)
                .rounded(28.0)
                .effect(glass(aberration, 1.0, 0.0, 0.04))
                .flex_col()
                .justify_end()
                .items_center()
                .pb(3.0)
                .child(
                    text(format!("aberration {aberration}"))
                        .size(13.0)
                        .weight(FontWeight::SemiBold)
                        .color(Color::WHITE),
                ),
        );
    }
    stage
}

fn lens_stage(lens: Lens, grabbed: Signal<(f32, f32)>) -> Div {
    // The dials rebuild the lens; its place is bound, so a drag only moves it.
    let layer = stateful::<NoState>()
        .deps([
            lens.aberration.id(),
            lens.bevel.id(),
            lens.blur.id(),
            lens.tint.id(),
            lens.shape.id(),
        ])
        .on_state(move |_| {
            let (width, height, radius) = lens.shape();
            div().w(WIDTH).h(LENS_HEIGHT).child(
                div()
                    .absolute()
                    .left(0.0)
                    .top(0.0)
                    .bind_transform_from(lens.at, |(x, y)| Transform::translate(x, y))
                    .w(width)
                    .h(height)
                    .rounded(radius)
                    .shadow_lg()
                    .effect(glass(
                        lens.aberration.get(),
                        lens.bevel.get(),
                        lens.blur.get(),
                        lens.tint.get(),
                    )),
            )
        });
    div()
        .relative()
        .w(WIDTH)
        .h(LENS_HEIGHT)
        .rounded(16.0)
        .overflow_clip()
        .cursor_grab()
        .on_mouse_down(move |_| grabbed.set(lens.at.get()))
        .on_drag(move |event| {
            let (width, height, _) = lens.shape();
            let (x, y) = grabbed.get();
            // Half of the lens may leave the picture.
            lens.at.set((
                (x + event.drag_delta_x).clamp(-width / 2.0, WIDTH - width / 2.0),
                (y + event.drag_delta_y).clamp(-height / 2.0, LENS_HEIGHT - height / 2.0),
            ));
        })
        .child(img(PHOTO).size(WIDTH, LENS_HEIGHT).cover())
        .child(rule(60.0))
        .child(rule(286.0))
        .child(line(92.0, 38.0, "Liquid glass bends"))
        .child(line(142.0, 38.0, "what is behind it,"))
        .child(line(192.0, 38.0, "most at its rim."))
        .child(div().absolute().left(0.0).top(0.0).child(layer))
}

/// A slider with its name and value.
fn dial(name: &str, value: Signal<f32>, min: f32, max: f32, step: f32) -> Div {
    div().w(420.0).child(
        cn::slider(value)
            .label(name)
            .min(min)
            .max(max)
            .step(step)
            .show_value(),
    )
}

fn dials(lens: Lens) -> Div {
    div()
        .w(WIDTH)
        .flex_row()
        .flex_wrap()
        .gap(4.0)
        .child(dial("Aberration", lens.aberration, 0.0, 1.0, 0.05))
        .child(dial(
            "Bevel (below 0 curves inward)",
            lens.bevel,
            -1.0,
            1.0,
            0.05,
        ))
        .child(dial("Blur (px)", lens.blur, 0.0, 24.0, 1.0))
        .child(dial("Tint", lens.tint, 0.0, 0.6, 0.02))
        .child(
            cn::toggle_group(lens.shape)
                .item(cn::toggle_item("circle").label("Circle"))
                .item(cn::toggle_item("pill").label("Pill"))
                .item(cn::toggle_item("slab").label("Slab")),
        )
}
