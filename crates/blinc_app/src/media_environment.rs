//! What the device reports for the `@media` features beyond the size.

use std::sync::OnceLock;

use blinc_layout::css_parser::{MediaEnvironment, PointerAccuracy, SchemePreference};
use blinc_theme::{ColorScheme, ThemeState};

/// The environment that a window sets on its trees, so that the media features `hover`, `pointer`,
/// `resolution`, `prefers-color-scheme` and `prefers-reduced-motion` match. `scale_factor` is the
/// number of device pixels for each logical pixel.
///
/// - The pointer follows the platform: a mouse on a desktop, a finger on a phone or tablet. A
///   browser answers for itself.
/// - The colour scheme is the one of the app's theme, which follows the system until the app sets
///   one. Without a theme it is the system's.
/// - Reduced motion is the system setting, read once. It is not reported where the platform
///   offers no reading, which is Windows, iOS and Android for now.
pub fn media_environment(scale_factor: f64) -> MediaEnvironment {
    let (hover, pointer) = main_pointer();
    let scheme = ThemeState::try_get()
        .map(ThemeState::scheme)
        .unwrap_or_else(system_scheme);
    MediaEnvironment {
        hover,
        pointer,
        resolution: Some(scale_factor as f32),
        color_scheme: Some(match scheme {
            ColorScheme::Light => SchemePreference::Light,
            ColorScheme::Dark => SchemePreference::Dark,
        }),
        reduced_motion: reduced_motion(),
    }
}

fn system_scheme() -> ColorScheme {
    static SCHEME: OnceLock<ColorScheme> = OnceLock::new();
    *SCHEME.get_or_init(blinc_theme::detect_system_color_scheme)
}

fn reduced_motion() -> Option<bool> {
    static SETTING: OnceLock<Option<bool>> = OnceLock::new();
    *SETTING.get_or_init(blinc_theme::detect_reduced_motion)
}

#[cfg(any(target_os = "ios", target_os = "android"))]
fn main_pointer() -> (Option<bool>, Option<PointerAccuracy>) {
    (Some(false), Some(PointerAccuracy::Coarse))
}

#[cfg(target_arch = "wasm32")]
fn main_pointer() -> (Option<bool>, Option<PointerAccuracy>) {
    use blinc_theme::platform::matches_media;
    let pointer = [
        ("(pointer: fine)", PointerAccuracy::Fine),
        ("(pointer: coarse)", PointerAccuracy::Coarse),
        ("(pointer: none)", PointerAccuracy::None),
    ]
    .into_iter()
    .find(|(query, _)| matches_media(query) == Some(true))
    .map(|(_, accuracy)| accuracy);
    (matches_media("(hover: hover)"), pointer)
}

#[cfg(not(any(target_os = "ios", target_os = "android", target_arch = "wasm32")))]
fn main_pointer() -> (Option<bool>, Option<PointerAccuracy>) {
    (Some(true), Some(PointerAccuracy::Fine))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_resolution_is_the_scale_factor() {
        assert_eq!(media_environment(2.0).resolution, Some(2.0));
        assert_eq!(media_environment(1.5).resolution, Some(1.5));
    }

    #[test]
    fn a_scheme_is_always_reported() {
        assert!(media_environment(1.0).color_scheme.is_some());
    }

    #[cfg(not(any(target_os = "ios", target_os = "android", target_arch = "wasm32")))]
    #[test]
    fn a_desktop_has_a_mouse() {
        let environment = media_environment(1.0);
        assert_eq!(environment.hover, Some(true));
        assert_eq!(environment.pointer, Some(PointerAccuracy::Fine));
    }
}
