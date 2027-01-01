# Changelog

All notable changes to `blinc_theme` will be documented in this file.

## [Unreleased]

## [0.7.0] - 2027-01-01

### Fixed
- The step that ends the blend after a scheme change asks for a rebuild, as each step before it does. Before, the tree stayed built with colors just short of the new scheme until the next rebuild.
- `detect_system_color_scheme()` reads the system on Android and iOS. It always returned light there. Android reads `Configuration.uiMode` of the activity through JNI, so the activity must list `uiMode` in `android:configChanges`. iOS reads `userInterfaceStyle` of the key window, so a style that the app forces in `Info.plist` is the one reported, and a thread other than the main thread gets light.

### Added
- `default_theme_bundle()` returns Blinc's default theme, `DefaultTheme`, which is the Universal Hybrid theme. It looks the same on every platform.
- `MacOSTheme`, `WindowsTheme`, `LinuxTheme` and `WebTheme` build on every host. The build included each of them only on its own platform, so a test on another host had no way to render them. `platform_theme_bundle()` still picks the one for the platform the program is built for.
- The Windows color scheme reads `AppsUseLightTheme` from the registry. It always reported light before.
- `detect_reduced_motion` tells whether the user asked the system for less motion. It reads macOS Reduce Motion, the GNOME `enable-animations` setting and the browser `prefers-reduced-motion` query. It returns `None` where it cannot tell, such as on Windows, iOS and Android.

### Changed
- Text in every built-in theme has a contrast of at least 4.5 to 1 on the page, the surface and the elevated surface, in light and dark. Before, secondary text, links and white text on the primary color fell short in the macOS, Linux, Windows and Restrained themes. Each of those colors moved a small step darker or lighter. In the macOS and Linux light themes, the accent colors moved with the link: `primary` with its hover and active colors, `border_focus`, `selection` and `accent`. `theme_contrast.rs` tests every pair.
- `ThemeState::init_default` installs `default_theme_bundle()` where it installed the theme of the host OS. An app that wants the host's theme passes `platform_theme_bundle()` to `ThemeState::init`.
- `BLINC_DEBUG_COLOR_TOKEN` is read once per process instead of on each colour lookup.

### Removed
- `themes::platform::ios::IOSTheme` and `themes::platform::android::AndroidTheme`. They only wrapped `BlincTheme` with a TODO. `platform_theme_bundle()` now returns `ExpressiveTheme::bundle()` on iOS and Android, Blinc's own theme; the old themes were `BlincTheme` (Hybrid) underneath.

### Fixed
- The Linux theme names its UI sans from the shared `blinc_core::system_fonts::LINUX_SANS` list (Adwaita Sans first), so it and the text registry resolve the same families in the same order. The previous list named Cantarell first and left out Noto Sans and Adwaita Sans.
- Runtime overrides apply to `ThemeState::colors()`, `spacing()` and `radii()` and to the CSS variable map. Before, spacing and radius overrides changed only `spacing_value(token)` and `radius(token)`, and colour overrides skipped `colors()`, so `--space-*` and `--radius-*` kept the theme's values.

## [0.6.0] - 2026-11-04

### Added
- `--chart-1` to `--chart-5` and `--chart-baseline`: a palette for charts, one per scheme, in the CSS variable map (`chart_palette(scheme)`).
- **Universal HID variants — `RestrainedTheme`, `HybridTheme`, `ExpressiveTheme`** plus `DefaultTheme` alias (= `HybridTheme`). Three considered cross-platform synthesis variants with per-variant `RadiusTokens` ladders, `ShapeTokens` (superellipse smoothing), and semantic-easing assignments. `cn_bundle()` defaults to `HybridTheme` when the platform doesn't match a built-in.
- **`ShapeTokens`** (`corner_smoothing`, `corner_exponent`, `smoothing_threshold`). Theme-driven squircle smoothing applied per-corner at paint time via a new `resolve_corner_shape` helper. Defaults to `is_off()` so existing themes (BlincTheme, platform themes) keep circular corners unchanged.
- **`--focus-ring`, `--focus-ring-error`, `--focus-ring-success` CSS variables** — alpha-tinted (35 %) variants of `BorderFocus` / `BorderError` / `Success`, derived at frame time so user-written CSS can reference the same soft halo colour the focus ring uses.
- **Semantic easing CSS variables** — `--ease-default`, `--ease-in`, `--ease-out`, `--ease-in-out`, `--ease-emphasized`, `--ease-decelerated`, `--ease-accelerated` derived from the active variant's `AnimationTokens`. Lets framework-level CSS rules (in `cn`) and user stylesheets resolve to the same easings the Rust API uses.
- **`cubic-bezier()` parsing** in the CSS animation-timing path, so `transition: opacity 200ms cubic-bezier(0.4, 0.0, 0.2, 1.0)` resolves correctly against the variant tokens.

### Changed
- `radius_default` bumped per variant so it lands at or above each variant's `smoothing_threshold`. Pre-fix, components consuming `--radius-default` (cn::button / cn::input / cn::card) all fell back to a true circle and never picked up the variant squircle.
- `HybridTheme` swapped in as the no-match fallback (was `BlincTheme`). `BlincTheme` is still available as a named opt-in theme.

## [0.4.0] - 2026-04-05

### Changed
- Version bump to align with workspace 0.4.0 release
