# Changelog

All notable changes to `blinc_cli` will be documented in this file.

## [Unreleased]

## [0.7.1] - 2027-01-01

- `blinc new --rust` writes dependencies on the crates.io release line of the CLI, such as `blinc_core = "0.7"`. It wrote paths into a Blinc checkout, so a project from an installed CLI did not build. `BLINC_PATH` still points a project at a checkout.
- The generated `blinc_app` dependency turns off the default features on Android and iOS and selects the `android` or `ios` feature.
- The generated counter app uses signals, and it builds. It used `State`, and it did not build.
- The Android project has Android Gradle Plugin 8.7.3, Kotlin 1.9.25 and SDK 35, with uncompressed libraries, so an APK installs on Android 16. It has the Gradle wrapper, and its activity sets an opaque pixel format for the Pixel 10 Pro.
- The iOS project has the native bridge for haptics, clipboard, the edit menu and the device calls. It has a scene delegate and the scene settings of `Info.plist`. The app delegate registers the bridge, and the view controller loads each TTF font of the app bundle.
- The Android and iOS files are copies of `mobile/example`, and tests fail when a copy drifts from the example app.
