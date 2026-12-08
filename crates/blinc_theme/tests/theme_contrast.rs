//! Every theme bundle, light and dark, against the contrast an interface needs.
//!
//! Text on a surface needs 4.5, which is WCAG AA for body text. The focus ring needs 3.0 and
//! placeholder text 2.0. A theme that falls short is listed in `BELOW_AA` with the ratio it has,
//! so it cannot get worse unnoticed, and the test fails when a listed pair reaches the target so
//! that its entry is removed. Colors with an alpha are laid over the background first.

use blinc_core::Color;
use blinc_theme::themes::platform::{
    linux::LinuxTheme, macos::MacOSTheme, web::WebTheme, windows::WindowsTheme,
};
use blinc_theme::*;

const TEXT: f32 = 4.5;
const FOCUS: f32 = 3.0;
const PLACEHOLDER: f32 = 2.0;
const HAIRLINE: f32 = 1.1;
const TOLERANCE: f32 = 0.015;

/// Theme, scheme, pair and the ratio it measures, for each pair below `TEXT`. git-bug 0ce27f8.
const BELOW_AA: &[(&str, &str, &str, f32)] = &[
    ("macos", "light", "text2/bg", 3.33),
    ("macos", "light", "text2/surface", 3.62),
    ("macos", "light", "text2/elevated", 3.26),
    ("macos", "light", "link/bg", 3.69),
    ("macos", "light", "link/surface", 4.02),
    ("macos", "light", "link/elevated", 3.62),
    ("macos", "light", "inverse/primary", 4.02),
    ("macos", "dark", "text2/elevated", 3.96),
    ("macos", "dark", "link/surface", 3.78),
    ("macos", "dark", "link/elevated", 3.12),
    ("windows", "light", "link/bg", 4.08),
    ("linux", "light", "link/bg", 3.61),
    ("linux", "light", "link/surface", 3.77),
    ("linux", "light", "link/elevated", 3.77),
    ("linux", "light", "inverse/primary", 3.77),
    ("linux", "dark", "link/bg", 4.12),
    ("linux", "dark", "link/surface", 4.42),
    ("linux", "dark", "link/elevated", 3.60),
    ("restrained", "light", "link/bg", 4.40),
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

fn over(fg: Color, bg: Color) -> Color {
    let mix = |f: f32, b: f32| f * fg.a + b * (1.0 - fg.a);
    Color::rgba(mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b), 1.0)
}

fn luminance(c: Color) -> f32 {
    let channel = |v: f32| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
}

fn contrast(fg: Color, bg: Color) -> f32 {
    let (a, b) = (luminance(over(fg, bg)), luminance(bg));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The pairs of text on a surface, as (name, ratio), for one scheme of a theme.
fn text_pairs(theme: &dyn Theme) -> Vec<(String, f32)> {
    let colors = theme.colors();
    let get = |token| colors.get(token);
    let page = over(get(ColorToken::Background), Color::WHITE);
    let mut pairs = Vec::new();
    for (name, ink) in [
        ("text1", ColorToken::TextPrimary),
        ("text2", ColorToken::TextSecondary),
        ("link", ColorToken::TextLink),
    ] {
        for (surface_name, surface) in [
            ("bg", ColorToken::Background),
            ("surface", ColorToken::Surface),
            ("elevated", ColorToken::SurfaceElevated),
        ] {
            let ratio = contrast(get(ink), over(get(surface), page));
            pairs.push((format!("{name}/{surface_name}"), ratio));
        }
    }
    let primary = over(get(ColorToken::Primary), page);
    pairs.push((
        "inverse/primary".to_string(),
        contrast(get(ColorToken::TextInverse), primary),
    ));
    pairs
}

fn schemes(bundle: &ThemeBundle) -> [(&'static str, &dyn Theme); 2] {
    [("light", &*bundle.light), ("dark", &*bundle.dark)]
}

#[test]
fn text_has_the_contrast_of_body_text_or_is_listed() {
    for (name, bundle) in bundles() {
        for (scheme, theme) in schemes(&bundle) {
            for (pair, ratio) in text_pairs(theme) {
                let listed = BELOW_AA
                    .iter()
                    .find(|(n, s, p, _)| *n == name && *s == scheme && *p == pair);
                match listed {
                    None => assert!(
                        ratio >= TEXT,
                        "{name} {scheme} {pair} is {ratio:.2}, below {TEXT}"
                    ),
                    Some((_, _, _, measured)) => {
                        assert!(
                            ratio < TEXT,
                            "{name} {scheme} {pair} now reaches {TEXT} ({ratio:.2}): remove it from BELOW_AA"
                        );
                        assert!(
                            ratio >= measured - TOLERANCE,
                            "{name} {scheme} {pair} fell from {measured} to {ratio:.2}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn every_listed_pair_exists() {
    for (name, scheme, pair, _) in BELOW_AA {
        let (_, bundle) = bundles()
            .into_iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("no theme {name}"));
        let (_, theme) = schemes(&bundle)
            .into_iter()
            .find(|(s, _)| s == scheme)
            .unwrap();
        assert!(
            text_pairs(theme).iter().any(|(p, _)| p == pair),
            "{name} {scheme} has no pair {pair}"
        );
    }
}

#[test]
fn the_default_theme_has_no_text_below_body_contrast() {
    assert!(BELOW_AA.iter().all(|(name, ..)| *name != "hybrid"));
    let default = default_theme_bundle();
    for (scheme, theme) in schemes(&default) {
        for (pair, ratio) in text_pairs(theme) {
            assert!(ratio >= TEXT, "default {scheme} {pair} is {ratio:.2}");
        }
    }
}

#[test]
fn the_focus_ring_stands_out_and_a_border_shows() {
    for (name, bundle) in bundles() {
        for (scheme, theme) in schemes(&bundle) {
            let colors = theme.colors();
            let page = over(colors.get(ColorToken::Background), Color::WHITE);
            let focus = contrast(colors.get(ColorToken::BorderFocus), page);
            assert!(focus >= FOCUS, "{name} {scheme} focus ring is {focus:.2}");
            let border = contrast(colors.get(ColorToken::Border), page);
            assert!(border >= HAIRLINE, "{name} {scheme} border is {border:.2}");
        }
    }
}

#[test]
fn placeholder_text_is_readable() {
    for (name, bundle) in bundles() {
        for (scheme, theme) in schemes(&bundle) {
            let colors = theme.colors();
            let page = over(colors.get(ColorToken::Background), Color::WHITE);
            let ratio = contrast(colors.get(ColorToken::TextTertiary), page);
            assert!(
                ratio >= PLACEHOLDER,
                "{name} {scheme} tertiary text is {ratio:.2}"
            );
        }
    }
}

#[test]
fn a_bundle_holds_a_light_and_a_dark_theme() {
    for (name, bundle) in bundles() {
        assert_eq!(bundle.light.color_scheme(), ColorScheme::Light, "{name}");
        assert_eq!(bundle.dark.color_scheme(), ColorScheme::Dark, "{name}");
    }
}

#[test]
fn the_default_theme_is_the_universal_hybrid_everywhere() {
    let default = default_theme_bundle();
    let hybrid = HybridTheme::bundle();
    assert_eq!(default.name, hybrid.name);
    for ((_, a), (_, b)) in schemes(&default).into_iter().zip(schemes(&hybrid)) {
        assert_eq!(
            a.colors().get(ColorToken::Primary),
            b.colors().get(ColorToken::Primary)
        );
    }
}
