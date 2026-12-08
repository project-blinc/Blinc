#![cfg(feature = "headless")]
//! Each theme bundle, in both schemes, reaches the screen: a swatch painted from a theme
//! variable has the color of the token. The probes read pixels, so fonts do not matter, and the
//! Linux and Windows themes run on any host. The page is 380 by 100, with five 60 pixel swatches
//! 10 pixels apart that start at (10, 20).

use blinc_core::Color;
use blinc_layout::prelude::*;
use blinc_recorder::Headless;
use blinc_theme::themes::platform::{
    linux::LinuxTheme, macos::MacOSTheme, web::WebTheme, windows::WindowsTheme,
};
use blinc_theme::*;

const SWATCHES: [(&str, ColorToken); 5] = [
    ("--surface", ColorToken::Surface),
    ("--surface-elevated", ColorToken::SurfaceElevated),
    ("--primary", ColorToken::Primary),
    ("--text-primary", ColorToken::TextPrimary),
    ("--border-focus", ColorToken::BorderFocus),
];

fn bundles() -> Vec<(&'static str, ThemeBundle)> {
    vec![
        ("macos", MacOSTheme::bundle()),
        ("windows", WindowsTheme::bundle()),
        ("linux", LinuxTheme::bundle()),
        ("web", WebTheme::bundle()),
        ("hybrid", HybridTheme::bundle()),
        ("restrained", RestrainedTheme::bundle()),
        ("expressive", ExpressiveTheme::bundle()),
    ]
}

fn expected(color: Color) -> [u8; 3] {
    [color.r, color.g, color.b].map(|v| (v * 255.0).round() as u8)
}

fn near(pixel: [u8; 4], rgb: [u8; 3]) -> bool {
    (0..3).all(|i| pixel[i].abs_diff(rgb[i]) <= 3)
}

// The theme stylesheet is process-wide, and concurrent sessions in one process can lose it, so
// every theme runs in one test.
#[test]
fn a_theme_variable_paints_the_color_of_its_token() {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return;
    }
    let mut css = String::from(
        ".page { display: flex; flex-direction: row; gap: 10px; padding: 20px 10px; background: var(--background); }\n",
    );
    for (i, (variable, _)) in SWATCHES.iter().enumerate() {
        css.push_str(&format!(
            ".s{i} {{ width: 60px; height: 60px; background: var({variable}); }}\n"
        ));
    }
    for (name, bundle) in bundles() {
        for (scheme, theme, color_scheme) in [
            ("light", bundle.light.clone(), ColorScheme::Light),
            ("dark", bundle.dark.clone(), ColorScheme::Dark),
        ] {
            let Ok(mut ui) = Headless::new(380, 100) else {
                return;
            };
            ui.theme(bundle.clone(), color_scheme);
            ui.css(&css);
            ui.mount(|_| {
                let mut page = div().w_full().h_full().class("page");
                for i in 0..SWATCHES.len() {
                    page = page.child(div().class(format!("s{i}")));
                }
                page
            });
            ui.settle();
            let frame = ui.snapshot().expect("a frame");
            let colors = theme.colors();
            let page = colors.get(ColorToken::Background);
            assert!(page.a == 1.0, "{name} {scheme}: an opaque page is assumed");
            let at = |x: u32, y: u32| frame.get_pixel(x, y).expect("a pixel");
            assert!(
                near(at(3, 3), expected(page)),
                "{name} {scheme}: the page is {:?}, expected {:?}",
                at(3, 3),
                expected(page)
            );
            for (i, (variable, token)) in SWATCHES.iter().enumerate() {
                let color = colors.get(*token);
                assert!(color.a == 1.0, "{name} {scheme}: {variable} is not opaque");
                let x = 10 + 70 * i as u32 + 30;
                assert!(
                    near(at(x, 50), expected(color)),
                    "{name} {scheme}: {variable} paints {:?}, expected {:?}",
                    at(x, 50),
                    expected(color)
                );
            }
        }
    }
}
