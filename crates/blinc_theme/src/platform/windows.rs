//! Windows color scheme detection

use crate::theme::ColorScheme;

#[cfg(target_os = "windows")]
const PERSONALIZE_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// Detect the system color scheme on Windows from the `AppsUseLightTheme` value of the user's
/// personalization settings. Windows versions without the value, and a failed read, are light.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn detect_color_scheme() -> ColorScheme {
    registry_output()
        .and_then(|output| parse_apps_use_light_theme(&output))
        .unwrap_or(ColorScheme::Light)
}

#[cfg(target_os = "windows")]
fn registry_output() -> Option<String> {
    use std::os::windows::process::CommandExt;

    // Keeps a console window from flashing up for a program that has none.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = std::process::Command::new("reg")
        .args(["query", PERSONALIZE_KEY, "/v", "AppsUseLightTheme"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(not(target_os = "windows"))]
fn registry_output() -> Option<String> {
    None
}

/// The scheme in the output of `reg query <key> /v AppsUseLightTheme`, whose line reads
/// `AppsUseLightTheme    REG_DWORD    0x0`. A value of zero is dark and any other is light.
fn parse_apps_use_light_theme(output: &str) -> Option<ColorScheme> {
    let line = output
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("AppsUseLightTheme"))?;
    let value = line.split_whitespace().last()?;
    let value = u32::from_str_radix(value.trim_start_matches("0x"), 16).ok()?;
    Some(if value == 0 {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\r\n";

    fn output(value: &str) -> String {
        format!("{KEY}    AppsUseLightTheme    REG_DWORD    {value}\r\n\r\n")
    }

    #[test]
    fn a_zero_is_dark() {
        assert_eq!(
            parse_apps_use_light_theme(&output("0x0")),
            Some(ColorScheme::Dark)
        );
    }

    #[test]
    fn a_one_is_light() {
        assert_eq!(
            parse_apps_use_light_theme(&output("0x1")),
            Some(ColorScheme::Light)
        );
    }

    #[test]
    fn a_line_with_other_whitespace_reads() {
        let tabbed = format!("{KEY}\tAppsUseLightTheme\tREG_DWORD\t0x0\n");
        assert_eq!(parse_apps_use_light_theme(&tabbed), Some(ColorScheme::Dark));
    }

    #[test]
    fn another_value_or_no_value_is_not_read() {
        let other = format!("{KEY}    SystemUsesLightTheme    REG_DWORD    0x0\r\n");
        assert_eq!(parse_apps_use_light_theme(&other), None);
        assert_eq!(parse_apps_use_light_theme(""), None);
        assert_eq!(parse_apps_use_light_theme(&output("not a number")), None);
    }

    #[test]
    fn a_host_without_the_registry_is_light() {
        #[cfg(not(target_os = "windows"))]
        assert_eq!(detect_color_scheme(), ColorScheme::Light);
    }
}
