//! `@media` queries: a page that changes with the window width and never reads the width.
//!
//! The cards stack below 700 px, sit in a row from 700 px, and get more room from 1000 px. The
//! label under the title shows which block applies. The build reads no size and the window says so
//! with `rebuild_on_resize: false`, so a resize inside one range only lays the page out again.
//!
//! The spacing comes from `:root` variables that a block changes at 1000 px. The chips under the
//! cards show what the device reports: the pointer, the color scheme and the motion setting.
//!
//! ```bash
//! cargo run -p blinc_app_examples --example media_queries_demo --release
//! ```

use blinc_app::prelude::*;
use blinc_app::windowed::{WindowedApp, WindowedContext};

const STYLESHEET: &str = r#"
    :root { --page-gap: 20px; --card-padding: 16px; --card-bg: var(--surface); }

    .page {
        display: flex;
        flex-direction: column;
        gap: var(--page-gap);
        padding: 24px;
        background: var(--background);
    }

    .header { display: flex; flex-direction: column; gap: 4px; }
    .title { font-size: 24px; color: var(--text-primary); }
    .range { font-size: 14px; color: var(--text-secondary); }
    .in-narrow { display: block; }
    .in-medium, .in-wide { display: none; }

    .row { display: flex; flex-direction: column; gap: 12px; }
    .card {
        flex-grow: 1;
        padding: var(--card-padding);
        border-radius: 12px;
        border: 1px solid var(--border);
        background: var(--card-bg);
    }
    .card-title { font-size: 16px; color: var(--text-primary); }
    .card-body { font-size: 13px; color: var(--text-secondary); }

    .section { display: flex; flex-direction: column; gap: 8px; }
    .section-title { font-size: 13px; color: var(--text-secondary); }
    .chips { display: flex; flex-direction: row; flex-wrap: wrap; gap: 8px; }
    .chip {
        display: none;
        padding: 6px 12px;
        border-radius: 999px;
        border: 1px solid var(--border);
        background: var(--surface);
    }
    .chip-text { font-size: 13px; color: var(--text-primary); }
    @media (pointer: fine) { .with-mouse { display: block; } }
    @media (pointer: coarse) { .with-touch { display: block; } }
    @media (prefers-color-scheme: dark) { .dark-scheme { display: block; } }
    @media (prefers-color-scheme: light) { .light-scheme { display: block; } }
    @media (prefers-reduced-motion: reduce) { .less-motion { display: block; } }

    @media (min-width: 700px) {
        .row { flex-direction: row; }
        .card { flex-basis: 0; min-width: 0; }
        .in-narrow { display: none; }
        .in-medium { display: block; }
    }

    @media (min-width: 1000px) {
        :root { --page-gap: 28px; --card-padding: 28px; --card-bg: var(--surface-elevated); }
        .page { padding: 32px; }
        .title { font-size: 30px; }
        .in-medium { display: none; }
        .in-wide { display: block; }

        @media (pointer: fine) {
            .title { color: var(--primary); }
        }
    }
"#;

fn card(title: &str, body: &str) -> Div {
    div()
        .class("card")
        .flex_col()
        .gap(2.0)
        .child(text(title).class("card-title"))
        .child(text(body).class("card-body"))
}

/// A rounded label that a block shows. It starts hidden.
fn chip(label: &str, shown_by: &str) -> Div {
    div()
        .class("chip")
        .class(shown_by)
        .child(text(label).class("chip-text"))
}

fn build_ui(ctx: &mut WindowedContext) -> impl ElementBuilder + use<> {
    if ctx.rebuild_count == 0 {
        ctx.add_css(STYLESHEET);
    }

    div()
        .w_full()
        .h_full()
        .class("page")
        .child(
            div()
                .class("header")
                .child(text("Media queries").class("title"))
                .child(
                    text("Under 700 px: cards stack")
                        .class("range")
                        .class("in-narrow"),
                )
                .child(
                    text("700 px to 999 px: cards in a row")
                        .class("range")
                        .class("in-medium"),
                )
                .child(
                    text("1000 px and up: cards in a row with more room")
                        .class("range")
                        .class("in-wide"),
                ),
        )
        .child(
            div()
                .class("row")
                .child(card("Layout", "Flex direction changes at 700 px."))
                .child(card(
                    "Spacing",
                    "Variables set the padding and gap, and a block changes them at 1000 px.",
                ))
                .child(card("Rules", "A rule that stops matching is dropped.")),
        )
        .child(
            div()
                .class("section")
                .child(text("This device reports").class("section-title"))
                .child(
                    div()
                        .class("chips")
                        .child(chip("Pointer: mouse", "with-mouse"))
                        .child(chip("Pointer: finger", "with-touch"))
                        .child(chip("Color scheme: dark", "dark-scheme"))
                        .child(chip("Color scheme: light", "light-scheme"))
                        .child(chip("Reduced motion: on", "less-motion")),
                ),
        )
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    let config = WindowConfig {
        title: "Media queries".to_string(),
        width: 800,
        height: 500,
        resizable: true,
        rebuild_on_resize: false,
        ..Default::default()
    };
    WindowedApp::run(config, build_ui)
}
