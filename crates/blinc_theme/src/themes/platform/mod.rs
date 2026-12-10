//! Platform-native themes
//!
//! Each platform has a theme that follows its design language:
//! - macOS: Aqua/Big Sur
//! - Windows: Fluent Design System 2
//! - Linux: Adwaita (GNOME)
//! - Web: [`web::WebTheme`]
//! - iOS and Android: Blinc's Universal HID Expressive
//!   ([`crate::themes::ExpressiveTheme`]). There is no iOS or Android theme.
//!
//! Every theme builds on every host, so a test on one machine can render all of them.
//! [`platform_theme_bundle`] picks the one for the platform the program is built for.
//! It is not the default of a runner: that is [`crate::themes::default_theme_bundle`].

pub mod linux;
pub mod macos;
pub mod web;
pub mod windows;

use crate::theme::ThemeBundle;

/// The theme bundle for the platform this program is built for. An app that wants the look of
/// the host OS passes it to `run_with_theme`.
pub fn platform_theme_bundle() -> ThemeBundle {
    #[cfg(target_os = "macos")]
    {
        return macos::MacOSTheme::bundle();
    }

    #[cfg(target_os = "windows")]
    {
        return windows::WindowsTheme::bundle();
    }

    #[cfg(target_os = "linux")]
    {
        return linux::LinuxTheme::bundle();
    }

    #[cfg(any(target_os = "ios", target_os = "android"))]
    {
        return crate::themes::ExpressiveTheme::bundle();
    }

    #[cfg(target_arch = "wasm32")]
    {
        return web::WebTheme::bundle();
    }

    // Any other target gets the default theme.
    #[allow(unreachable_code)]
    {
        crate::themes::HybridTheme::bundle()
    }
}
