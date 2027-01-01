# Changelog

All notable changes to `blinc_platform_ios` will be documented in this file.

## [Unreleased]

## [0.7.0] - 2027-01-01

### Fixed
- `is_dark_mode()` returns whether the interface is dark. It always returned `false`. It reads the key window, and only the main thread can do that, so it is `false` on any other thread.
- An app with the Swift native bridge links again. The bridge and this crate both defined `blinc_free_string`, and the linker stopped at the duplicate symbol. Only the bridge defines it now. Rust frees the results of native calls with `free` itself.

### Input
- Native marked-text composition, candidate replacement and UTF-16 selection synchronize with Blinc editable widgets through the UIKit keyboard connection.

### Accessibility
- UIKit accessibility container and text-field proxies for GPU-rendered controls, with stable identities, semantic updates and assistive actions. Dynamic Type scales the UI and coordinates together.

### Changed
- `lookup_extern_fn` (the `dlsym` helper for iOS template hooks) wraps its `extern "C"` import as `unsafe extern "C" { … }` and adds explicit `unsafe { }` blocks around the `dlsym` + `transmute` calls so the body satisfies edition 2024's `unsafe_op_in_unsafe_fn`. Per-export `#[unsafe(no_mangle)]` syntax applied to all iOS native-bridge symbols.

## [0.4.0] - 2026-04-05

### Added
- Camera capture via AVCaptureSession with RGBA frame streaming to Rust (`blinc_dispatch_stream_data`)
- Audio recording via AVAudioEngine with PCM float streaming to Rust
- `BlincNativeBridge.swift` template: camera, audio, device, haptics, clipboard handlers

## [0.1.12] - 2025-01-19

### Changed
- Version bump to align with blinc_app improvements
- Improved integration with momentum scrolling system

## [0.1.1] - Initial Release

- Initial public release with iOS/UIKit integration
- Metal rendering support
- Touch input handling and asset loading
