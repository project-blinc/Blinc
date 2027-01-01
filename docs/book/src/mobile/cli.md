# CLI Reference

The Blinc CLI simplifies creating and building mobile projects.

## Creating a Project

### New Project

```bash
blinc new my-app --rust
```

This creates a new Blinc project with:
- A `Cargo.toml` that depends on the Blinc crates on crates.io and has the features for each target
- Android and iOS projects under `platforms/`, with the Gradle wrapper for Android
- A counter app in `src/main.rs`

The project uses the same release line as the CLI. CLI 0.7 writes `0.7` requirements for the Blinc crates.

### Options

```bash
blinc new <name> [options]

Options:
  --rust              Create a Rust project with Android and iOS platforms
  --org <prefix>      Package prefix (default: com.example)
  --template <type>   Template of a .blinc project (default, minimal, counter)
```

To build a new project against a local Blinc checkout, set `BLINC_PATH` to the checkout before you run `blinc new`. The dependencies then point into that checkout.

## Building

### Build for Android

```bash
blinc build android
```

Options:

```bash
blinc build android [options]

Options:
  --release           Build in release mode
  --target <arch>     Target architecture (arm64-v8a, armeabi-v7a, x86_64, x86)
  --all-targets       Build for all architectures
```

### Build for iOS

```bash
blinc build ios
```

Options:

```bash
blinc build ios [options]

Options:
  --release           Build in release mode
  --device            Build for physical device only
  --simulator         Build for simulator only
```

## Running

### Run on Android

```bash
blinc run android
```

This will:
1. Build the native library
2. Build the APK with Gradle
3. Install on connected device/emulator
4. Launch the app

Options:

```bash
blinc run android [options]

Options:
  --release           Run release build
  --device <id>       Target specific device (from adb devices)
  --no-install        Build only, don't install
```

### Run on iOS

```bash
blinc run ios
```

This will:
1. Build the static library
2. Open Xcode project
3. Build and run on selected target

Options:

```bash
blinc run ios [options]

Options:
  --release           Run release build
  --simulator <name>  Target specific simulator
  --device            Run on physical device
```

## Project Configuration

### blinc.toml

The project configuration file:

```toml
[project]
name = "my-app"
version = "0.1.0"
template = "rust"
entry = "Cargo.toml"

[targets]
default = "desktop"
supported = ["desktop", "android", "ios"]

[targets.desktop]
enabled = true
command = "cargo run --features desktop"

[targets.android]
enabled = true
platform_dir = "platforms/android"

[targets.ios]
enabled = true
platform_dir = "platforms/ios"

[build]
blinc_path = "../blinc"  # Only when BLINC_PATH was set
```

### Configuration Options

| Key | Description | Default |
|-----|-------------|---------|
| `project.name` | Project name | Required |
| `project.version` | Version string | "0.1.0" |
| `project.template` | Template type | "rust" |
| `targets.default` | Default build target | "desktop" |
| `targets.supported` | List of supported platforms | ["desktop"] |
| `build.blinc_path` | Path to a local Blinc checkout. It is set only when `BLINC_PATH` was set | None |

## Cleaning

```bash
# Clean all build artifacts
blinc clean

# Clean specific platform
blinc clean android
blinc clean ios
```

## Checking Configuration

```bash
# Validate project configuration
blinc check

# Check specific platform setup
blinc check android
blinc check ios
```

This verifies:
- Required tools are installed
- Environment variables are set
- Project configuration is valid
