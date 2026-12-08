//! `@media` queries: a page that changes with the window width and never reads the width.
//!
//! The cards stack below 700 px, sit in a row from 700 px, and get more room from 1000 px. The
//! label under the title shows which block applies. The build reads no size and the window says so
//! with `rebuild_on_resize: false`, so a resize inside one range only lays the page out again.
//!
//! The spacing comes from `:root` variables that a block changes at 1000 px. The lines under the
//! cards show what the device reports: the pointer, the color scheme and the motion setting.
//!
//! ```bash
//! cargo run -p blinc_app_examples --example media_queries_demo --release
//! ```

use blinc_app::prelude::*;
use blinc_app::windowed::{WindowedApp, WindowedContext};

const STYLESHEET: &str = r#"
    :root { --page-gap: 16px; --card-padding: 16px; --card-bg: #23253a; }

    .page {
        display: flex;
        flex-direction: column;
        gap: var(--page-gap);
        padding: 16px;
        background: #14151c;
    }
    .title { font-size: 22px; color: #ffffff; }
    .range { font-size: 14px; color: #9aa3b5; }
    .row { display: flex; flex-direction: column; gap: 12px; }
    .card {
        flex-grow: 1;
        padding: var(--card-padding);
        border-radius: 12px;
        background: var(--card-bg);
    }
    .card-title { font-size: 16px; color: #ffffff; }
    .card-body { font-size: 13px; color: #b8c0d4; }

    .in-narrow { display: block; }
    .in-medium, .in-wide { display: none; }

    .device { display: none; font-size: 14px; color: #9aa3b5; }
    @media (pointer: fine) { .with-mouse { display: block; } }
    @media (pointer: coarse) { .with-touch { display: block; } }
    @media (prefers-color-scheme: dark) { .dark-scheme { display: block; } }
    @media (prefers-color-scheme: light) { .light-scheme { display: block; } }
    @media (prefers-reduced-motion: reduce) { .less-motion { display: block; } }

    @media (min-width: 700px) {
        .row { flex-direction: row; }
        .in-narrow { display: none; }
        .in-medium { display: block; }
    }

    @media (min-width: 1000px) {
        :root { --page-gap: 24px; --card-padding: 28px; --card-bg: #2c2f4a; }
        .page { padding: 32px; }
        .title { font-size: 28px; }
        .in-medium { display: none; }
        .in-wide { display: block; }

        @media (pointer: fine) {
            .title { color: #9fd0ff; }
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

fn build_ui(ctx: &mut WindowedContext) -> impl ElementBuilder + use<> {
    if ctx.rebuild_count == 0 {
        ctx.add_css(STYLESHEET);
    }

    div()
        .w_full()
        .h_full()
        .class("page")
        .child(text("Media queries").class("title"))
        .child(
            div()
                .child(text("Under 700 px: cards stack").class("range in-narrow"))
                .child(text("700 px to 999 px: cards in a row").class("range in-medium"))
                .child(
                    text("1000 px and up: cards in a row with more room").class("range in-wide"),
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
                .child(text("Pointer: mouse").class("device with-mouse"))
                .child(text("Pointer: finger").class("device with-touch"))
                .child(text("Color scheme: dark").class("device dark-scheme"))
                .child(text("Color scheme: light").class("device light-scheme"))
                .child(text("Reduced motion: on").class("device less-motion")),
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
