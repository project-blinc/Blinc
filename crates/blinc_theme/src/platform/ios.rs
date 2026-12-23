//! iOS color scheme detection

use objc2_foundation::MainThreadMarker;
use objc2_ui_kit::{
    UIApplication, UIScreen, UITraitEnvironment, UIUserInterfaceStyle, UIWindowScene,
};

use crate::theme::ColorScheme;

/// Detect the system color scheme on iOS.
///
/// This reads `UITraitCollection.userInterfaceStyle` of the key window, so a style that the app
/// forces with `UIUserInterfaceStyle` in its `Info.plist` is the one reported. Before a window
/// exists it reads the main screen, which follows the system. UIKit can be read only on the main
/// thread, so any other thread gets the light scheme.
#[allow(deprecated)] // `UIScreen::mainScreen` is the only screen before a window exists.
pub fn detect_color_scheme() -> ColorScheme {
    let Some(mtm) = MainThreadMarker::new() else {
        return ColorScheme::Light;
    };

    let app = UIApplication::sharedApplication(mtm);
    let mut style = None;
    'scenes: for scene in app.connectedScenes().iter() {
        let Ok(window_scene) = scene.downcast::<UIWindowScene>() else {
            continue;
        };
        for window in window_scene.windows().iter() {
            if window.isKeyWindow() {
                // Safety: a read of a trait collection on the main thread.
                style = Some(unsafe { window.traitCollection().userInterfaceStyle() });
                break 'scenes;
            }
        }
    }
    let style = style.unwrap_or_else(|| {
        // Safety: as above.
        unsafe {
            UIScreen::mainScreen(mtm)
                .traitCollection()
                .userInterfaceStyle()
        }
    });
    if style == UIUserInterfaceStyle::Dark {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    }
}
