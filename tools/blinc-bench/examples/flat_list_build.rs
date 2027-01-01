#![allow(deprecated, dead_code)]
//! What a flat list of children costs before its first frame.
//!
//! ```text
//! ROWS=30000 cargo run --release -p blinc-bench --example flat_list_build
//! ```
//!
//! Prints the time to build the element tree, to lay it out and to paint the first frame, for a
//! scroll container holding `ROWS` rows (default 30000) as plain children.

use blinc_app::prelude::*;
use blinc_core::Color;
use std::time::Instant;

fn rows() -> usize {
    std::env::var("ROWS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30_000)
}

fn row(i: usize) -> Div {
    let hue = (i % 11) as f32 / 11.0;
    div()
        .w_full()
        .h(26.0)
        .mb(1.0)
        .px(3.0)
        .rounded(8.0)
        .bg(Color::rgb(0.18 + 0.3 * hue, 0.4, 0.88 - 0.35 * hue))
        .border(1.0, Color::rgba(1.0, 1.0, 1.0, 0.18))
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            text(format!("Row {i}"))
                .size(14.0)
                .weight(FontWeight::SemiBold)
                .color(Color::WHITE),
        )
        .child(
            text(format!("{:.1}%", (i % 1000) as f32 / 10.0))
                .size(12.0)
                .color(Color::rgba(1.0, 1.0, 1.0, 0.7)),
        )
}

fn main() {
    use blinc_recorder::Headless;
    if !Headless::available() {
        eprintln!("no GPU adapter");
        return;
    }
    blinc_theme::ThemeState::init_default();
    let total = rows();
    let mut ui = Headless::new(480, 800).expect("a session");
    let started = Instant::now();
    let build = std::sync::Arc::new(std::sync::Mutex::new(0.0f64));
    let b = build.clone();
    ui.mount(move |_| {
        let t = Instant::now();
        let mut list = div().flex_col().w_full().p(2.0);
        for i in 0..total {
            list = list.child(row(i));
        }
        let tree = div()
            .w(480.0)
            .h(800.0)
            .child(scroll().w_full().h_full().child(list));
        *b.lock().unwrap() = t.elapsed().as_secs_f64() * 1000.0;
        tree
    });
    let mounted = started.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    ui.settle();
    let settled = t.elapsed().as_secs_f64() * 1000.0;
    let nodes = ui.tree().layout().len();
    println!(
        "{total} rows, {nodes} nodes: builder {:.0} ms, mount total {mounted:.0} ms, settle {settled:.0} ms",
        *build.lock().unwrap()
    );
}
