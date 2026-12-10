//! Built-in themes

mod blinc;
pub mod platform;
pub mod universal;

pub use blinc::*;
pub use universal::{DefaultTheme, ExpressiveTheme, HybridTheme, RestrainedTheme};

use crate::theme::ThemeBundle;

/// Blinc's default theme: [`DefaultTheme`], the Universal Hybrid theme, which looks the same on
/// every platform. The runners install it when the app has not set a theme. For the look of the
/// host OS, pass [`platform::platform_theme_bundle`] to `run_with_theme`.
pub fn default_theme_bundle() -> ThemeBundle {
    DefaultTheme::bundle()
}
