//! macOS color scheme and motion settings

use crate::theme::ColorScheme;

/// Detect the system color scheme on macOS
pub fn detect_color_scheme() -> ColorScheme {
    // Try reading from defaults
    // defaults read -g AppleInterfaceStyle returns "Dark" for dark mode
    // or exits with error for light mode
    if let Ok(output) = std::process::Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
    {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if stdout.trim().eq_ignore_ascii_case("dark") {
                return ColorScheme::Dark;
            }
        }
    }

    ColorScheme::Light
}

/// Whether the user turned on Reduce Motion in the accessibility settings. The system stores the
/// setting once it was changed, so a missing key means it is off. `None` when `defaults` cannot
/// run.
pub fn detect_reduced_motion() -> Option<bool> {
    let output = std::process::Command::new("defaults")
        .args(["read", "com.apple.universalaccess", "reduceMotion"])
        .output()
        .ok()?;
    if !output.status.success() {
        return Some(false);
    }
    Some(String::from_utf8_lossy(&output.stdout).trim() == "1")
}
