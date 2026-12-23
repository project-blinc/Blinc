//! Complex SVG Demo
//!
//! Displays an SVG at various sizes to test rasterization quality,
//! anti-aliasing, and HiDPI scaling.
//!
//! Run with: cargo run -p blinc_app_examples --example complex_svg_demo

use blinc_app::prelude::*;
use blinc_app::windowed::WindowedContext;
use blinc_core::Color;
use blinc_theme::{ColorToken, ThemeState};

/// The SVG to display (will be provided later)
const SVG_CONTENT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" 
     viewBox="0 0 240 179.2" 
     width="600" 
     height="448">
  <title>Fennec Fox Silhouette</title>
  <g transform="translate(0, 179.2) scale(0.01, -0.01)" fill="white">
    <path d="M5385 15919 c-230 -29 -420 -190 -559 -474 -94 -191 -143 -357 -196
-665 -32 -190 -82 -570 -100 -770 -13 -148 -27 -563 -23 -670 7 -165 44 -663
58 -780 44 -370 151 -910 241 -1210 108 -363 247 -690 474 -1120 63 -120 64
-123 106 -375 49 -296 76 -396 149 -555 34 -74 84 -198 110 -275 134 -397 200
-523 370 -703 89 -94 193 -180 390 -317 149 -104 267 -199 326 -262 70 -73
186 -256 233 -368 134 -315 146 -336 267 -469 93 -103 174 -214 204 -279 21
-43 25 -68 25 -142 0 -79 -5 -104 -40 -204 -41 -117 -48 -167 -30 -202 9 -16
22 -19 83 -19 44 0 78 -5 85 -12 20 -20 14 -62 -23 -163 -63 -174 -50 -206 93
-226 92 -13 101 -35 57 -131 -14 -29 -25 -67 -25 -84 0 -30 4 -34 68 -59 97
-40 185 -82 202 -97 35 -29 69 -86 85 -142 17 -58 17 -109 -1 -241 -8 -67 14
-90 253 -248 236 -157 335 -213 694 -391 129 -64 259 -130 289 -147 30 -16 89
-48 130 -71 112 -60 239 -137 295 -178 28 -20 102 -74 165 -120 249 -181 360
-288 427 -410 139 -255 364 -463 606 -561 48 -20 69 -36 112 -90 105 -130 252
-244 384 -299 143 -58 260 -81 447 -87 420 -13 688 92 910 357 65 77 71 82
198 144 100 49 151 81 217 138 165 142 274 275 344 423 41 86 166 205 375 357
324 234 529 354 985 577 235 115 466 245 630 354 108 72 245 188 251 213 4 13
1 54 -6 90 -31 161 29 308 149 368 25 13 80 36 121 50 41 15 78 33 82 39 15
23 8 72 -17 125 -42 90 -35 104 66 125 35 8 79 22 98 31 33 18 33 19 28 69 -3
29 -22 87 -41 129 -69 148 -63 168 53 168 42 0 82 4 90 9 22 14 8 111 -34 236
-34 102 -37 117 -33 200 6 127 41 186 253 430 106 122 117 141 201 335 81 188
104 236 161 322 96 145 228 265 508 460 284 198 478 413 575 637 20 47 69 179
108 293 39 114 94 258 123 320 88 194 98 235 155 598 l27 175 132 265 c180
361 223 457 310 696 99 269 153 463 219 774 75 353 129 745 168 1225 16 204
16 787 0 945 -61 591 -131 998 -219 1265 -104 319 -308 572 -518 645 -304 106
-688 -34 -1150 -419 -324 -271 -785 -736 -1189 -1201 -212 -244 -444 -505
-641 -720 -165 -182 -438 -495 -629 -724 -170 -203 -318 -366 -610 -671 -148
-154 -376 -396 -507 -537 -131 -141 -259 -273 -284 -294 -62 -51 -117 -56
-206 -20 -119 47 -164 31 -272 -101 -64 -79 -108 -116 -165 -140 -39 -16 -117
-14 -297 7 -44 5 -136 16 -205 25 -351 42 -591 39 -1010 -11 -124 -15 -263
-28 -310 -28 -119 -1 -155 18 -260 140 -45 53 -96 104 -114 115 -43 26 -103
24 -168 -6 -29 -14 -67 -25 -84 -25 -75 0 -178 82 -324 260 -68 83 -370 405
-725 773 -251 260 -308 322 -458 502 -167 200 -328 385 -597 685 -91 102 -192
217 -225 255 -33 39 -103 117 -155 175 -52 58 -153 173 -225 255 -311 360
-502 566 -754 813 -152 149 -412 391 -516 478 -194 164 -449 324 -627 395
-109 43 -274 63 -393 48z m4830 -9327 c159 -47 267 -112 390 -236 95 -95 151
-177 233 -341 80 -158 105 -249 106 -385 1 -121 10 -114 -107 -73 l-79 27
-176 -17 c-98 -10 -216 -17 -263 -17 -166 0 -377 56 -514 136 -93 54 -229 186
-292 282 -70 105 -133 290 -148 435 l-7 68 75 34 c93 43 237 92 308 104 30 6
133 8 229 6 138 -2 190 -7 245 -23z m3802 7 c100 -19 280 -82 331 -115 27 -18
28 -54 7 -175 -27 -157 -72 -264 -164 -393 -113 -159 -293 -276 -511 -331
-129 -33 -343 -45 -454 -25 -39 7 -123 13 -186 14 -107 1 -120 -1 -178 -28
-34 -16 -65 -26 -68 -23 -11 11 -5 152 10 227 47 245 251 570 440 705 90 63
198 114 300 141 124 32 318 33 473 3z m-1894 -2694 c142 -30 265 -113 314
-212 22 -46 28 -74 31 -147 7 -156 -36 -274 -138 -376 -65 -65 -144 -109 -266
-149 -73 -23 -93 -34 -111 -61 -44 -63 -22 -159 39 -179 58 -19 169 -31 336
-38 89 -3 162 -9 162 -13 0 -11 -130 -50 -218 -65 -163 -29 -337 -37 -522 -25
-258 16 -396 38 -495 80 -40 17 -39 17 165 23 233 6 326 24 367 72 27 31 30
88 9 139 -12 30 -23 36 -97 61 -187 62 -295 137 -361 252 -78 135 -95 297 -44
409 35 77 80 122 176 172 111 59 166 68 415 70 114 1 192 -3 238 -13z"/>
  </g>
</svg>"#;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::INFO.into()),
        )
        .init();

    let config = WindowConfig::new("Complex SVG Demo")
        .size(1200, 800)
        .resizable(true)
        .fullscreen(false);

    blinc_app::windowed::WindowedApp::run(config, build_ui)
}

pub fn build_ui(ctx: &mut WindowedContext) -> impl ElementBuilder + use<> {
    let theme = ThemeState::get();
    let bg = theme.color(ColorToken::Background);

    div()
        .w(ctx.width)
        .h(ctx.height)
        .bg(bg)
        .flex_col()
        .child(header())
        .child(
            scroll().w_full().h(ctx.height - 60.0).child(
                div()
                    .w_full()
                    .p(24.0)
                    .flex_col()
                    .gap(32.0)
                    .child(size_comparison_section())
                    .child(tinted_section())
                    .child(grid_section()),
            ),
        )
}

fn header() -> Div {
    let theme = ThemeState::get();

    div()
        .w_full()
        .h(60.0)
        .bg(theme.color(ColorToken::Surface))
        .flex_row()
        .items_center()
        .px(24.0)
        .child(
            text("Complex SVG Demo")
                .size(24.0)
                .weight(FontWeight::Bold)
                .color(theme.color(ColorToken::TextPrimary)),
        )
}

fn section_card(title: &str) -> Div {
    let theme = ThemeState::get();

    div()
        .w_full()
        .bg(theme.color(ColorToken::Surface))
        .rounded(12.0)
        .p(20.0)
        .flex_col()
        .gap(16.0)
        .child(
            text(title)
                .size(18.0)
                .weight(FontWeight::SemiBold)
                .color(theme.color(ColorToken::TextPrimary)),
        )
}

/// Section showing the SVG at various sizes
fn size_comparison_section() -> Div {
    let theme = ThemeState::get();
    let text_secondary = theme.color(ColorToken::TextSecondary);
    let icon_color = theme.color(ColorToken::TextPrimary);

    section_card("Size Comparison").child(
        div()
            .flex_row()
            .flex_wrap()
            .gap(24.0)
            .items_end()
            .child(svg_with_label(16.0, "16px", icon_color, text_secondary))
            .child(svg_with_label(20.0, "20px", icon_color, text_secondary))
            .child(svg_with_label(24.0, "24px", icon_color, text_secondary))
            .child(svg_with_label(32.0, "32px", icon_color, text_secondary))
            .child(svg_with_label(48.0, "48px", icon_color, text_secondary))
            .child(svg_with_label(64.0, "64px", icon_color, text_secondary))
            .child(svg_with_label(96.0, "96px", icon_color, text_secondary))
            .child(svg_with_label(128.0, "128px", icon_color, text_secondary))
            .child(svg_with_label(256.0, "256px", icon_color, text_secondary)),
    )
}

fn svg_with_label(size: f32, label: &str, icon_color: Color, text_color: Color) -> Div {
    div()
        .flex_col()
        .items_center()
        .gap_px(8.0)
        .child(
            div()
                .w(size)
                .h(size)
                .flex()
                .items_center()
                .justify_center()
                .child(svg(SVG_CONTENT).square(size).color(icon_color)),
        )
        .child(text(label).size(12.0).color(text_color))
}

/// Section showing the SVG with different tint colors
fn tinted_section() -> Div {
    let theme = ThemeState::get();
    let text_secondary = theme.color(ColorToken::TextSecondary);

    let colors = [
        (Color::WHITE, "White"),
        (Color::from_hex(0x3b82f6), "Blue"),
        (Color::from_hex(0x10b981), "Green"),
        (Color::from_hex(0xf59e0b), "Amber"),
        (Color::from_hex(0xef4444), "Red"),
        (Color::from_hex(0x8b5cf6), "Purple"),
        (Color::from_hex(0xec4899), "Pink"),
        (Color::from_hex(0x6b7280), "Gray"),
    ];

    let mut row = div().flex_row().flex_wrap().gap(24.0);

    for (color, name) in colors {
        row = row.child(
            div()
                .flex_col()
                .items_center()
                .gap(8.0)
                .child(
                    div()
                        .w(48.0)
                        .h(48.0)
                        .rounded(8.0)
                        .bg(Color::from_hex(0x1f2937))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg(SVG_CONTENT).square(32.0).color(color)),
                )
                .child(text(name).size(12.0).color(text_secondary)),
        );
    }

    section_card("Tinted Colors").child(row)
}

/// Section showing a grid of SVGs to test batch rendering
fn grid_section() -> Div {
    let theme = ThemeState::get();
    let icon_color = theme.color(ColorToken::TextPrimary);

    let mut grid = div().flex_row().flex_wrap().gap(8.0);

    // Create a 10x10 grid of small SVGs
    for _ in 0..100 {
        grid = grid.child(
            div()
                .w(24.0)
                .h(24.0)
                .flex()
                .items_center()
                .justify_center()
                .child(svg(SVG_CONTENT).square(20.0).color(icon_color)),
        );
    }

    section_card("Grid Rendering (100 icons)").child(grid)
}
