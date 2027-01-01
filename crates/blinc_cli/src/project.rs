//! Project creation and scaffolding
//!
//! Creates opinionated workspace structure for Blinc projects:
//! - .blincproj       - Project configuration
//! - src/             - Source files
//! - plugins/         - Local plugins
//! - platforms/       - Platform-specific code
//!   ├── android/
//!   ├── ios/
//!   ├── macos/
//!   ├── windows/
//!   ├── linux/
//!   └── wasm/
//! - assets/          - Static assets

use anyhow::Result;
use std::fs;
use std::path::Path;

use crate::config::BlincProject;

/// Create a new Blinc project with full workspace structure
pub fn create_project(path: &Path, name: &str, template: &str, org: &str) -> Result<()> {
    // Create directory structure
    fs::create_dir_all(path.join("src"))?;
    fs::create_dir_all(path.join("assets"))?;
    fs::create_dir_all(path.join("plugins"))?;

    // Create platform directories
    fs::create_dir_all(path.join("platforms/android"))?;
    fs::create_dir_all(path.join("platforms/ios"))?;
    fs::create_dir_all(path.join("platforms/macos"))?;
    fs::create_dir_all(path.join("platforms/windows"))?;
    fs::create_dir_all(path.join("platforms/linux"))?;
    fs::create_dir_all(path.join("platforms/wasm"))?;

    // Create .blincproj
    let project = BlincProject::new(name).with_all_platforms(name, org);
    fs::write(path.join(".blincproj"), project.to_toml()?)?;

    // Create main file based on template
    let main_content = match template {
        "minimal" => template_minimal(name),
        "counter" => template_counter(name),
        _ => template_default(name),
    };

    fs::write(path.join("src/main.blinc"), main_content)?;

    // Create platform entry points
    create_platform_files(path, name)?;

    // Create plugins README
    fs::write(
        path.join("plugins/README.md"),
        r#"# Plugins

Place your local Blinc plugins here. Each plugin should be in its own directory.

## Creating a Plugin

```bash
cd plugins
blinc plugin new my_plugin
```

## Using a Plugin

Add to your `.blincproj`:

```toml
[[dependencies.plugins]]
name = "my_plugin"
path = "plugins/my_plugin"
```
"#,
    )?;

    // Create .gitignore
    fs::write(
        path.join(".gitignore"),
        r#"# Blinc build artifacts
/target/
*.zrtl

# Platform-specific build outputs
/platforms/android/build/
/platforms/android/.gradle/
/platforms/ios/build/
/platforms/ios/Pods/
/platforms/macos/build/
/platforms/windows/build/
/platforms/linux/build/

# IDE
.idea/
.vscode/
*.swp
*.swo

# OS
.DS_Store
Thumbs.db

# Secrets
*.keystore
*.jks
*.p12
*.mobileprovision
"#,
    )?;

    // Create README
    fs::write(
        path.join("README.md"),
        format!(
            r#"# {name}

A Blinc UI application.

## Development

```bash
blinc dev
```

## Build

```bash
# Desktop (current platform)
blinc build --release

# Mobile
blinc build --target android --release
blinc build --target ios --release

# Web (WASM)
blinc build --target wasm --release
```

## Project Structure

```
{name}/
├── .blincproj           # Project configuration
├── src/
│   └── main.blinc       # Application entry point
├── assets/              # Static assets (images, fonts, etc.)
├── plugins/             # Local plugins
└── platforms/           # Platform-specific code
    ├── android/         # Android project files
    ├── ios/             # iOS/Xcode project files
    ├── macos/           # macOS app bundle config
    ├── windows/         # Windows executable config
    ├── linux/           # Linux desktop config
    └── wasm/            # Web/WASM build files
```

## Configuration

Edit `.blincproj` to configure:
- Project metadata (name, version, description)
- Platform-specific settings (package IDs, SDK versions)
- Dependencies (plugins, external packages)
"#,
        ),
    )?;

    Ok(())
}

/// Create platform-specific files
fn create_platform_files(path: &Path, name: &str) -> Result<()> {
    let package_name = name.replace(['-', ' '], "_").to_lowercase();

    // Android
    create_android_files(path, name, &package_name)?;

    // iOS
    create_ios_files(path, name, &package_name)?;

    // macOS
    create_macos_files(path, name, &package_name)?;

    // Windows
    create_windows_files(path, name)?;

    // Linux
    create_linux_files(path, name)?;

    // WASM/Web
    create_wasm_files(path, name)?;

    Ok(())
}

fn create_android_files(path: &Path, name: &str, package_name: &str) -> Result<()> {
    let android_path = path.join("platforms/android");

    // Create basic Android structure
    fs::create_dir_all(android_path.join("app/src/main/java"))?;
    fs::create_dir_all(android_path.join("app/src/main/res/values"))?;

    // settings.gradle.kts
    fs::write(
        android_path.join("settings.gradle.kts"),
        format!(
            r#"rootProject.name = "{name}"
include(":app")
"#
        ),
    )?;

    // build.gradle.kts (root)
    fs::write(
        android_path.join("build.gradle.kts"),
        r#"// Top-level build file for Blinc Android project
plugins {
    id("com.android.application") version "8.2.0" apply false
    id("org.jetbrains.kotlin.android") version "1.9.20" apply false
}
"#,
    )?;

    // app/build.gradle.kts
    fs::write(
        android_path.join("app/build.gradle.kts"),
        format!(
            r#"plugins {{
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}}

android {{
    namespace = "com.example.{package_name}"
    compileSdk = 35

    defaultConfig {{
        applicationId = "com.example.{package_name}"
        minSdk = 24
        targetSdk = 35
        versionCode = 1
        versionName = "1.0.0"
    }}

    buildTypes {{
        release {{
            isMinifyEnabled = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }}
    }}

    compileOptions {{
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }}

    kotlinOptions {{
        jvmTarget = "17"
    }}
}}

dependencies {{
    // Blinc runtime will be added here
}}
"#
        ),
    )?;

    // AndroidManifest.xml
    fs::write(
        android_path.join("app/src/main/AndroidManifest.xml"),
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">

    <application
        android:allowBackup="true"
        android:label="{name}"
        android:supportsRtl="true"
        android:theme="@style/Theme.Blinc">

        <activity
            android:name=".MainActivity"
            android:launchMode="singleTask"
            android:exported="true"
            android:configChanges="orientation|screenSize|screenLayout|smallestScreenSize|keyboardHidden|keyboard|navigation|uiMode|density|colorMode|fontScale|locale|layoutDirection|touchscreen|mcc|mnc">
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>

    </application>

</manifest>
"#
        ),
    )?;

    // MainActivity.kt placeholder
    let package_path = format!("com/example/{}", package_name);
    fs::create_dir_all(android_path.join(format!("app/src/main/java/{}", package_path)))?;
    fs::write(
        android_path.join(format!(
            "app/src/main/java/{}/MainActivity.kt",
            package_path
        )),
        format!(
            r#"package com.example.{package_name}

import android.app.Activity
import android.os.Bundle

/**
 * Main entry point for the Blinc Android application.
 * The Blinc runtime will initialize and render the UI here.
 */
class MainActivity : Activity() {{
    override fun onCreate(savedInstanceState: Bundle?) {{
        super.onCreate(savedInstanceState)
        // Blinc runtime initialization will be added here
    }}
}}
"#
        ),
    )?;

    // res/values/themes.xml
    fs::write(
        android_path.join("app/src/main/res/values/themes.xml"),
        r#"<?xml version="1.0" encoding="utf-8"?>
<resources>
    <style name="Theme.Blinc" parent="android:Theme.Material.Light.NoActionBar">
        <item name="android:windowFullscreen">false</item>
    </style>
</resources>
"#,
    )?;

    // gradle.properties
    fs::write(
        android_path.join("gradle.properties"),
        r#"# Blinc Android project properties
org.gradle.jvmargs=-Xmx2048m -Dfile.encoding=UTF-8
android.useAndroidX=true
kotlin.code.style=official
android.nonTransitiveRClass=true
"#,
    )?;

    // proguard-rules.pro
    fs::write(
        android_path.join("app/proguard-rules.pro"),
        r#"# Blinc ProGuard rules
# Keep Blinc runtime classes
-keep class blinc.** { *; }

# Keep native methods
-keepclasseswithmembernames class * {
    native <methods>;
}
"#,
    )?;

    // README
    fs::write(
        android_path.join("README.md"),
        format!(
            r#"# {name} - Android

Android platform files for {name}.

## Building

```bash
# From project root
blinc build --target android --release

# Or using Gradle directly
cd platforms/android
./gradlew assembleRelease
```

## Requirements

- Android SDK with API 35
- Gradle 8.x
- JDK 17+

## Configuration

Edit `app/build.gradle.kts` to modify:
- Package name
- Min/Target SDK versions
- Build settings
"#
        ),
    )?;

    Ok(())
}

fn create_ios_files(path: &Path, name: &str, package_name: &str) -> Result<()> {
    let ios_path = path.join("platforms/ios");

    // Create Xcode project structure
    let xcodeproj = ios_path.join(format!("{}.xcodeproj", name));
    fs::create_dir_all(&xcodeproj)?;
    fs::create_dir_all(ios_path.join(name))?;

    // Info.plist
    fs::write(
        ios_path.join(format!("{}/Info.plist", name)),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>{name}</string>
    <key>CFBundleIdentifier</key>
    <string>com.example.{package_name}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>{name}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>1.0.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSRequiresIPhoneOS</key>
    <true/>
    <key>UILaunchStoryboardName</key>
    <string>LaunchScreen</string>
    <key>UIRequiredDeviceCapabilities</key>
    <array>
        <string>arm64</string>
    </array>
    <key>UISupportedInterfaceOrientations</key>
    <array>
        <string>UIInterfaceOrientationPortrait</string>
        <string>UIInterfaceOrientationLandscapeLeft</string>
        <string>UIInterfaceOrientationLandscapeRight</string>
    </array>
    <key>MinimumOSVersion</key>
    <string>15.0</string>
</dict>
</plist>
"#
        ),
    )?;

    // AppDelegate.swift
    fs::write(
        ios_path.join(format!("{}/AppDelegate.swift", name)),
        r#"import UIKit

@main
class AppDelegate: UIResponder, UIApplicationDelegate {
    var window: UIWindow?

    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
    ) -> Bool {
        window = UIWindow(frame: UIScreen.main.bounds)
        window?.rootViewController = BlincViewController()
        window?.makeKeyAndVisible()
        return true
    }
}

/// View controller that hosts the Blinc rendering surface
class BlincViewController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        // Blinc runtime initialization will be added here
    }
}
"#,
    )?;

    // LaunchScreen.storyboard
    fs::write(
        ios_path.join(format!("{}/LaunchScreen.storyboard", name)),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<document type="com.apple.InterfaceBuilder3.CocoaTouch.Storyboard.XIB" version="3.0" toolsVersion="21701" targetRuntime="iOS.CocoaTouch" propertyAccessControl="none" useAutolayout="YES" launchScreen="YES" useTraitCollections="YES" useSafeAreas="YES" colorMatched="YES" initialViewController="01J-lp-oVM">
    <device id="retina6_1" orientation="portrait" appearance="light"/>
    <dependencies>
        <deployment identifier="iOS"/>
        <plugIn identifier="com.apple.InterfaceBuilder.IBCocoaTouchPlugin" version="21678"/>
        <capability name="Safe area layout guides" minToolsVersion="9.0"/>
        <capability name="documents saved in the Xcode 8 format" minToolsVersion="8.0"/>
    </dependencies>
    <scenes>
        <scene sceneID="EHf-IW-A2E">
            <objects>
                <viewController id="01J-lp-oVM" sceneMemberID="viewController">
                    <view key="view" contentMode="scaleToFill" id="Ze5-6b-2t3">
                        <rect key="frame" x="0.0" y="0.0" width="414" height="896"/>
                        <autoresizingMask key="autoresizingMask" widthSizable="YES" heightSizable="YES"/>
                        <viewLayoutGuide key="safeArea" id="6Tk-OE-BBY"/>
                        <color key="backgroundColor" systemColor="systemBackgroundColor"/>
                    </view>
                </viewController>
                <placeholder placeholderIdentifier="IBFirstResponder" id="iYj-Kq-Ea1" userLabel="First Responder" sceneMemberID="firstResponder"/>
            </objects>
        </scene>
    </scenes>
</document>
"#,
    )?;

    // README
    fs::write(
        ios_path.join("README.md"),
        format!(
            r#"# {name} - iOS

iOS platform files for {name}.

## Building

```bash
# From project root
blinc build --target ios --release
```

## Requirements

- Xcode 15+
- iOS SDK 15.0+
- Apple Developer account (for device deployment)

## Configuration

Edit `{name}/Info.plist` to modify:
- Bundle identifier
- Version information
- Required capabilities
"#
        ),
    )?;

    Ok(())
}

fn create_macos_files(path: &Path, name: &str, package_name: &str) -> Result<()> {
    let macos_path = path.join("platforms/macos");

    // Info.plist for macOS app bundle
    fs::write(
        macos_path.join("Info.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>{name}</string>
    <key>CFBundleIdentifier</key>
    <string>com.example.{package_name}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>{name}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>1.0.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
</dict>
</plist>
"#
        ),
    )?;

    // Entitlements
    fs::write(
        macos_path.join("entitlements.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>com.apple.security.app-sandbox</key>
    <true/>
    <key>com.apple.security.files.user-selected.read-only</key>
    <true/>
    <key>com.apple.security.network.client</key>
    <true/>
</dict>
</plist>
"#,
    )?;

    // README
    fs::write(
        macos_path.join("README.md"),
        format!(
            r#"# {name} - macOS

macOS platform files for {name}.

## Building

```bash
# From project root
blinc build --target macos --release
```

## App Bundle Structure

The build will create `{name}.app` with:
```
{name}.app/
├── Contents/
│   ├── Info.plist
│   ├── MacOS/
│   │   └── {name}     # Executable
│   └── Resources/
│       └── ...        # Assets
```

## Configuration

Edit `Info.plist` to modify:
- Bundle identifier
- Version information
- Minimum macOS version

Edit `entitlements.plist` to modify:
- App sandbox settings
- Hardened runtime capabilities
"#
        ),
    )?;

    Ok(())
}

fn create_windows_files(path: &Path, name: &str) -> Result<()> {
    let windows_path = path.join("platforms/windows");

    // Windows resource file
    fs::write(
        windows_path.join("app.rc"),
        format!(
            r#"// Windows Resource File for {name}

#include <windows.h>

// Version info
VS_VERSION_INFO VERSIONINFO
FILEVERSION     1,0,0,0
PRODUCTVERSION  1,0,0,0
FILEFLAGSMASK   VS_FFI_FILEFLAGSMASK
FILEFLAGS       0
FILEOS          VOS__WINDOWS32
FILETYPE        VFT_APP
FILESUBTYPE     VFT2_UNKNOWN
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904E4"
        BEGIN
            VALUE "CompanyName",      "\0"
            VALUE "FileDescription",  "{name}\0"
            VALUE "FileVersion",      "1.0.0\0"
            VALUE "InternalName",     "{name}\0"
            VALUE "LegalCopyright",   "\0"
            VALUE "OriginalFilename", "{name}.exe\0"
            VALUE "ProductName",      "{name}\0"
            VALUE "ProductVersion",   "1.0.0\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1252
    END
END

// Application icon
// 1 ICON "icon.ico"
"#
        ),
    )?;

    // Windows manifest
    fs::write(
        windows_path.join("app.manifest"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
    <assemblyIdentity
        version="1.0.0.0"
        processorArchitecture="*"
        name="{name}"
        type="win32"
    />
    <description>{name}</description>
    <dependency>
        <dependentAssembly>
            <assemblyIdentity
                type="win32"
                name="Microsoft.Windows.Common-Controls"
                version="6.0.0.0"
                processorArchitecture="*"
                publicKeyToken="6595b64144ccf1df"
                language="*"
            />
        </dependentAssembly>
    </dependency>
    <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
        <application>
            <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
            <supportedOS Id="{{1f676c76-80e1-4239-95bb-83d0f6d0da78}}"/>
            <supportedOS Id="{{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}}"/>
            <supportedOS Id="{{35138b9a-5d96-4fbd-8e2d-a2440225f93a}}"/>
            <supportedOS Id="{{e2011457-1546-43c5-a5fe-008deee3d3f0}}"/>
        </application>
    </compatibility>
    <application xmlns="urn:schemas-microsoft-com:asm.v3">
        <windowsSettings>
            <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
            <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
        </windowsSettings>
    </application>
</assembly>
"#
        ),
    )?;

    // README
    fs::write(
        windows_path.join("README.md"),
        format!(
            r#"# {name} - Windows

Windows platform files for {name}.

## Building

```bash
# From project root
blinc build --target windows --release
```

## Configuration

- `app.rc` - Windows resource file (version info, icon)
- `app.manifest` - Application manifest (DPI awareness, dependencies)

## Adding an Icon

1. Place `icon.ico` in this directory
2. Uncomment the icon line in `app.rc`
3. Rebuild the project
"#
        ),
    )?;

    Ok(())
}

fn create_linux_files(path: &Path, name: &str) -> Result<()> {
    let linux_path = path.join("platforms/linux");
    let binary_name = name.to_lowercase().replace([' ', '-'], "_");

    // Desktop entry file
    fs::write(
        linux_path.join(format!("{}.desktop", binary_name)),
        format!(
            r#"[Desktop Entry]
Type=Application
Name={name}
Comment=A Blinc application
Exec={binary_name}
Icon={binary_name}
Terminal=false
Categories=Utility;
StartupWMClass={name}
"#
        ),
    )?;

    // AppStream metadata
    fs::write(
        linux_path.join(format!("{}.metainfo.xml", binary_name)),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<component type="desktop-application">
    <id>com.example.{binary_name}</id>
    <name>{name}</name>
    <summary>A Blinc application</summary>
    <metadata_license>CC0-1.0</metadata_license>
    <project_license>MIT</project_license>
    <description>
        <p>
            {name} is a cross-platform application built with Blinc.
        </p>
    </description>
    <launchable type="desktop-id">{binary_name}.desktop</launchable>
    <provides>
        <binary>{binary_name}</binary>
    </provides>
</component>
"#
        ),
    )?;

    // README
    fs::write(
        linux_path.join("README.md"),
        format!(
            r#"# {name} - Linux

Linux platform files for {name}.

## Building

```bash
# From project root
blinc build --target linux --release
```

## Installation

The desktop entry file can be installed to:
- User: `~/.local/share/applications/`
- System: `/usr/share/applications/`

```bash
# User installation
cp {binary_name}.desktop ~/.local/share/applications/
```

## Configuration

- `{binary_name}.desktop` - Desktop entry for app launchers
- `{binary_name}.metainfo.xml` - AppStream metadata for software centers
"#
        ),
    )?;

    Ok(())
}

fn create_wasm_files(path: &Path, name: &str) -> Result<()> {
    let wasm_path = path.join("platforms/wasm");
    let binary_name = name.to_lowercase().replace([' ', '-'], "_");

    // index.html - Main HTML entry point
    fs::write(
        wasm_path.join("index.html"),
        format!(
            r##"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0, maximum-scale=1.0, user-scalable=no">
    <meta name="theme-color" content="#000000">
    <meta name="description" content="{name} - A Blinc Application">
    <title>{name}</title>
    <link rel="manifest" href="manifest.json">
    <style>
        * {{
            margin: 0;
            padding: 0;
            box-sizing: border-box;
        }}
        html, body {{
            width: 100%;
            height: 100%;
            overflow: hidden;
            background: #000;
        }}
        #blinc-canvas {{
            width: 100%;
            height: 100%;
            display: block;
        }}
        .loading {{
            position: fixed;
            top: 50%;
            left: 50%;
            transform: translate(-50%, -50%);
            color: #fff;
            font-family: system-ui, sans-serif;
            font-size: 18px;
        }}
    </style>
</head>
<body>
    <div id="loading" class="loading">Loading...</div>
    <canvas id="blinc-canvas"></canvas>

    <script type="module">
        // Import WASM module
        import init, {{ run }} from './{binary_name}.js';

        async function main() {{
            try {{
                // Initialize WASM module
                await init();

                // Hide loading indicator
                document.getElementById('loading').style.display = 'none';

                // Run the application
                run();
            }} catch (error) {{
                console.error('Failed to start application:', error);
                document.getElementById('loading').textContent =
                    'Failed to load. Please ensure your browser supports WebGPU or WebGL2.';
            }}
        }}

        main();
    </script>
</body>
</html>
"##
        ),
    )?;

    // manifest.json - PWA manifest
    fs::write(
        wasm_path.join("manifest.json"),
        format!(
            r##"{{
    "name": "{name}",
    "short_name": "{name}",
    "description": "A Blinc Application",
    "start_url": "/",
    "display": "standalone",
    "orientation": "any",
    "background_color": "#000000",
    "theme_color": "#000000",
    "icons": [
        {{
            "src": "icons/icon-192.png",
            "sizes": "192x192",
            "type": "image/png"
        }},
        {{
            "src": "icons/icon-512.png",
            "sizes": "512x512",
            "type": "image/png"
        }}
    ]
}}
"##
        ),
    )?;

    // service-worker.js - Basic service worker for offline support
    fs::write(
        wasm_path.join("service-worker.js"),
        format!(
            r#"// {name} Service Worker
const CACHE_NAME = '{binary_name}-v1';
const ASSETS = [
    '/',
    '/index.html',
    '/{binary_name}.js',
    '/{binary_name}_bg.wasm',
];

self.addEventListener('install', (event) => {{
    event.waitUntil(
        caches.open(CACHE_NAME)
            .then((cache) => cache.addAll(ASSETS))
    );
}});

self.addEventListener('fetch', (event) => {{
    event.respondWith(
        caches.match(event.request)
            .then((response) => response || fetch(event.request))
    );
}});
"#
        ),
    )?;

    // Create icons directory
    fs::create_dir_all(wasm_path.join("icons"))?;

    // README
    fs::write(
        wasm_path.join("README.md"),
        format!(
            r#"# {name} - Web (WASM)

Web/WASM platform files for {name}.

## Building

```bash
# From project root
blinc build --target wasm --release
```

## Development Server

```bash
# Start development server with hot reload
blinc dev --target wasm
```

## Files

- `index.html` - HTML entry point
- `manifest.json` - PWA manifest
- `service-worker.js` - Service worker for offline support
- `icons/` - PWA icons (add your icons here)

## Browser Requirements

- WebGPU support (preferred) or WebGL2 fallback
- Minimum browser versions:
  - Chrome 89+
  - Firefox 89+
  - Safari 15+
  - Edge 89+

## GPU Backend

The application uses WebGPU when available, with automatic fallback to WebGL2.
Configure the preferred backend in `.blincproj`:

```toml
[platforms.wasm]
gpu_backend = "webgpu"  # or "webgl"
```
"#
        ),
    )?;

    Ok(())
}

/// Create a new ZRTL plugin project
pub fn create_plugin_project(path: &Path, name: &str) -> Result<()> {
    fs::create_dir_all(path.join("src"))?;

    // Create Cargo.toml for the plugin
    fs::write(
        path.join("Cargo.toml"),
        format!(
            r#"[package]
name = "{}"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib", "staticlib"]

[dependencies]
# Add your plugin dependencies here

[features]
default = []
"#,
            name
        ),
    )?;

    // Create lib.rs
    fs::write(
        path.join("src/lib.rs"),
        format!(
            r#"//! {} - Blinc ZRTL Plugin
//!
//! This plugin can be loaded dynamically or compiled statically.

/// Plugin initialization - called when the plugin is loaded
#[unsafe(no_mangle)]
pub extern "C" fn plugin_init() {{
    // Initialize your plugin here
}}

/// Plugin cleanup - called when the plugin is unloaded
#[unsafe(no_mangle)]
pub extern "C" fn plugin_cleanup() {{
    // Clean up resources here
}}

/// Example exported function
#[unsafe(no_mangle)]
pub extern "C" fn hello() -> *const std::ffi::c_char {{
    static HELLO: &[u8] = b"Hello from {}!\0";
    HELLO.as_ptr() as *const std::ffi::c_char
}}
"#,
            name, name
        ),
    )?;

    // Create README
    fs::write(
        path.join("README.md"),
        format!(
            r#"# {}

A Blinc ZRTL plugin.

## Building

### Dynamic (.zrtl)
```bash
blinc plugin build --mode dynamic
```

### Static
```bash
blinc plugin build --mode static
```

## Usage

Import in your Blinc application:

```blinc
import {} from "{}.zrtl"
```
"#,
            name, name, name
        ),
    )?;

    Ok(())
}

fn template_default(name: &str) -> String {
    format!(
        r#"// {name} - Blinc Application
//
// State lives in the FSM's `context` block: transitions mutate it and
// the `@stateful` view re-renders. For props that update in place
// without a subtree rebuild, bind a signal directly to the prop — see
// `reactive_dsl.blinc` in the blinc_dsl_core examples.

fsm AppFsm {{
    context {{
        count: i32 = 0
    }}
    state Idle
    initial Idle
    on Idle.Increment -> Idle {{ ctx.count += 1 }}
    on Idle.Reset     -> Idle {{ ctx.count = 0 }}
}}

component App {{
    style {{
        .card {{
            background: #1e293b;
            border-radius: 16px;
            padding: 28px;
            gap: 16px;
            color: #f8fafc;
            flex-direction: column;
        }}
        .row {{ gap: 12px; flex-direction: row }}
        .btn {{ background: #3b82f6; border-radius: 10px; padding: 14px }}
        .btn-reset {{ background: #ef4444; border-radius: 10px; padding: 14px }}
        .btn *, .btn-reset * {{ pointer-events: none }}
    }}

    @stateful @fsm([AppFsm]) view {{
        Div(class = "card") {{
            Text("Welcome to {name}")
            Text(f"Count: {{AppFsm.count.get()}}")
            Div(class = "row") {{
                Div(class = "btn", on_click = || {{ AppFsm.trigger("Increment") }}) {{
                    Text("+1")
                }}
                Div(class = "btn-reset", on_click = || {{ AppFsm.trigger("Reset") }}) {{
                    Text("Reset")
                }}
            }}
        }}
    }}
}}

view {{ App() }}
"#
    )
}

fn template_minimal(name: &str) -> String {
    format!(
        r#"// {name} - Minimal Blinc Application

component App {{
    style {{
        .root {{
            background: #0f172a;
            padding: 32px;
            border-radius: 16px;
            color: #f8fafc;
        }}
    }}

    view {{
        Div(class = "root") {{
            Text("Hello, Blinc!")
        }}
    }}
}}

view {{ App() }}
"#
    )
}

fn template_counter(name: &str) -> String {
    format!(
        r#"// {name} - Counter Example
//
// FSM-driven state: `context` owns `count`, each transition mutates
// it, and `@stateful @fsm([...])` re-renders the view when the FSM
// advances. `f"..."` reads the value at render time.

fsm CounterFsm {{
    context {{
        count: i32 = 0
    }}
    state Idle
    initial Idle
    on Idle.Increment -> Idle {{ ctx.count += 1 }}
    on Idle.Decrement -> Idle {{ ctx.count -= 1 }}
    on Idle.Reset     -> Idle {{ ctx.count = 0 }}
}}

component Counter {{
    style {{
        .card {{
            background: #1e293b;
            border-radius: 16px;
            padding: 28px;
            gap: 16px;
            color: #f8fafc;
            flex-direction: column;
            align-items: center;
        }}
        .row {{ gap: 12px; flex-direction: row; align-items: center }}
        .btn {{ background: #3b82f6; border-radius: 10px; padding: 14px }}
        .btn-reset {{ background: #ef4444; border-radius: 10px; padding: 14px }}
        .btn *, .btn-reset * {{ pointer-events: none }}
    }}

    @stateful @fsm([CounterFsm]) view {{
        Div(class = "card") {{
            Text(f"Count: {{CounterFsm.count.get()}}")
            Div(class = "row") {{
                Div(class = "btn", on_click = || {{ CounterFsm.trigger("Decrement") }}) {{
                    Text("-1")
                }}
                Div(class = "btn", on_click = || {{ CounterFsm.trigger("Increment") }}) {{
                    Text("+1")
                }}
                Div(class = "btn-reset", on_click = || {{ CounterFsm.trigger("Reset") }}) {{
                    Text("Reset")
                }}
            }}
        }}
    }}
}}

view {{ Counter() }}
"#
    )
}

/// Create a new Rust-first Blinc project
///
/// This creates a native Rust project with Cargo.toml instead of .blinc DSL files.
/// Ideal for testing mobile platforms with full control over the Rust code.
/// The release line of the Blinc crates that a generated project uses: `0.7` for this CLI.
fn release_line() -> String {
    env!("CARGO_PKG_VERSION")
        .split('.')
        .take(2)
        .collect::<Vec<_>>()
        .join(".")
}

/// A `[dependencies]` line for a Blinc crate. With a checkout path it points into `dir` of the
/// checkout, and without one it names the crates.io release line.
fn blinc_dependency(checkout: Option<&str>, name: &str, dir: &str, options: &str) -> String {
    let options = if options.is_empty() {
        String::new()
    } else {
        format!(", {options}")
    };
    match checkout {
        Some(root) => format!("{name} = {{ path = \"{root}/{dir}/{name}\"{options} }}"),
        None if options.is_empty() => format!("{name} = \"{}\"", release_line()),
        None => format!("{name} = {{ version = \"{}\"{options} }}", release_line()),
    }
}

pub fn create_rust_project(path: &Path, name: &str, org: &str) -> Result<()> {
    let package_name = name.replace(['-', ' '], "_").to_lowercase();

    // `BLINC_PATH` points the project at a local Blinc checkout. Without it, the project depends
    // on the crates.io release line of this CLI.
    let blinc_path = std::env::var("BLINC_PATH").ok();
    let dep = |name: &str, dir: &str, options: &str| {
        blinc_dependency(blinc_path.as_deref(), name, dir, options)
    };
    let dep_core = dep("blinc_core", "crates", "");
    let dep_layout = dep("blinc_layout", "crates", "");
    let dep_app_android = dep(
        "blinc_app",
        "crates",
        r#"default-features = false, features = ["android"]"#,
    );
    let dep_app_ios = dep(
        "blinc_app",
        "crates",
        r#"default-features = false, features = ["ios"]"#,
    );
    let dep_app_desktop = dep("blinc_app", "crates", "");
    let dep_platform_android = dep("blinc_platform_android", "extensions", "");
    let dep_platform_ios = dep("blinc_platform_ios", "extensions", "");
    let dep_platform_desktop = dep("blinc_platform_desktop", "extensions", "");
    let build_section = match &blinc_path {
        Some(root) => format!("\n[build]\nblinc_path = \"{root}\"\n"),
        None => String::new(),
    };

    // Create directory structure
    fs::create_dir_all(path.join("src"))?;
    fs::create_dir_all(path.join("platforms/android/app/src/main/kotlin/com/blinc"))?;
    fs::create_dir_all(path.join("platforms/ios/BlincApp"))?;

    // Create Cargo.toml
    fs::write(
        path.join("Cargo.toml"),
        format!(
            r#"[package]
name = "{package_name}"
version = "0.1.0"
edition = "2024"

[lib]
name = "{package_name}"
path = "src/main.rs"
crate-type = ["cdylib", "staticlib", "rlib"]

[[bin]]
name = "{package_name}_desktop"
path = "src/main.rs"
required-features = ["desktop"]

[dependencies]
{dep_core}
{dep_layout}
tracing = "0.1"
tracing-subscriber = "0.3"

[target.'cfg(target_os = "android")'.dependencies]
{dep_app_android}
{dep_platform_android}
android-activity = {{ version = "0.6", features = ["native-activity"] }}
log = "0.4"
android_logger = "0.14"

[target.'cfg(target_os = "ios")'.dependencies]
{dep_app_ios}
{dep_platform_ios}

[target.'cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))'.dependencies]
{dep_app_desktop}
{dep_platform_desktop}

[features]
default = ["desktop"]
desktop = []
android = []
ios = []

[profile.release]
lto = "thin"
opt-level = "z"
strip = true

[profile.dev]
opt-level = 1

[package.metadata.android]
package = "{org}.{package_name}"
apk_label = "{name}"
target_sdk_version = 34
min_sdk_version = 24

[package.metadata.android.application]
theme = "@android:style/Theme.DeviceDefault.NoActionBar.Fullscreen"
"#
        ),
    )?;

    // Create src/main.rs
    fs::write(
        path.join("src/main.rs"),
        format!(
            r#"//! {name}
//!
//! A Blinc UI application with desktop, Android, and iOS support.

// The library target compiles this file too, and there `main` and the UI functions are unused.
#![allow(dead_code)]

use blinc_app::prelude::*;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use blinc_app::windowed::WindowedApp;
use blinc_app::windowed::WindowedContext;
use blinc_core::reactive::{{computed, Signal}};
use blinc_layout::IntoReactive;

/// A button that changes the count by `delta`.
fn counter_button(label: &'static str, count: Signal<i32>, delta: i32) -> impl ElementBuilder {{
    div()
        .w(80.0)
        .h(50.0)
        .rounded(8.0)
        .bg(Color::rgba(0.3, 0.3, 0.4, 1.0))
        .items_center()
        .justify_center()
        .cursor(CursorStyle::Pointer)
        .on_click(move |_| count.update(|n| n + delta))
        .child(text(label).size(24.0).color(Color::WHITE))
}}

/// The count, bound to the signal: only this text changes when the count does.
fn counter_display(count: Signal<i32>) -> impl ElementBuilder {{
    let label = computed(move |g| format!("Count: {{}}", g.get(count).unwrap_or(0)));
    Text::bound(label.into_reactive())
        .size(48.0)
        .color(Color::rgba(0.4, 0.8, 1.0, 1.0))
}}

/// Main application UI
fn app_ui(ctx: &mut WindowedContext) -> impl ElementBuilder + use<> {{
    let count = ctx.use_signal(0_i32);

    div()
        .w(ctx.width)
        .h(ctx.height)
        .bg(Color::rgba(0.1, 0.1, 0.15, 1.0))
        .flex_col()
        .items_center()
        .justify_center()
        .gap(5.0)
        .child(text("{name}").size(32.0).color(Color::WHITE))
        .child(counter_display(count))
        .child(
            div()
                .flex_row()
                .gap(4.0)
                .child(counter_button("-", count, -1))
                .child(counter_button("+", count, 1)),
        )
}}

// =============================================================================
// Desktop Entry Point
// =============================================================================

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn main() -> Result<()> {{
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();

    let config = WindowConfig::new("{name}").size(400, 600);

    WindowedApp::run(config, |ctx| app_ui(ctx))
}}

// =============================================================================
// Android Entry Point
// =============================================================================

#[cfg(target_os = "android")]
use android_activity::AndroidApp;

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {{
    use android_logger::Config;
    use log::LevelFilter;

    android_logger::init_once(
        Config::default()
            .with_max_level(LevelFilter::Info)
            .with_tag("{package_name}"),
    );

    log::info!("Starting {name} on Android");

    blinc_platform_android::init_android_native_bridge(&app).expect("Failed to initialize native bridge");
    blinc_app::AndroidApp::run(app, |ctx| app_ui(ctx)).expect("Failed to run Android app");
}}

#[cfg(target_os = "android")]
fn main() {{}}

// =============================================================================
// iOS Entry Point
// =============================================================================

#[cfg(target_os = "ios")]
fn main() {{}}
"#
        ),
    )?;

    // Create blinc.toml
    fs::write(
        path.join("blinc.toml"),
        format!(
            r#"# Blinc Project Configuration (Rust)
# Generated by: blinc new --rust

[project]
name = "{name}"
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
{build_section}"#
        ),
    )?;

    // Create Android platform files
    create_rust_android_files(path, name, &package_name, org)?;

    // Create iOS platform files
    create_rust_ios_files(path, name, &package_name, org)?;

    // Create README
    fs::write(
        path.join("README.md"),
        format!(
            r#"# {name}

A Blinc UI application with cross-platform support for desktop, Android, and iOS.

## Quick Start

### Desktop

```bash
cargo run --features desktop
```

### Android

```bash
# Build Rust library
cargo ndk -t arm64-v8a build --lib

# Build and install APK
cd platforms/android
./gradlew installDebug
```

### iOS

```bash
# Build Rust library
cargo lipo --release

# Open Xcode project and run
```

## Project Structure

```
{name}/
├── Cargo.toml           # Rust project configuration
├── blinc.toml           # Blinc toolchain configuration
├── src/
│   └── main.rs          # Application code
└── platforms/
    ├── android/         # Android Gradle project
    └── ios/             # iOS Swift files
```
"#
        ),
    )?;

    // Create .gitignore
    fs::write(
        path.join(".gitignore"),
        r#"# Rust
/target/
Cargo.lock

# Android
/platforms/android/.gradle/
/platforms/android/build/
/platforms/android/app/build/
/platforms/android/app/src/main/jniLibs/
*.apk

# iOS
/platforms/ios/build/
*.xcworkspace
*.xcuserdata

# IDE
.idea/
.vscode/
*.swp

# OS
.DS_Store
"#,
    )?;

    Ok(())
}

fn create_rust_android_files(path: &Path, name: &str, package_name: &str, org: &str) -> Result<()> {
    crate::mobile::write_android(path, name, package_name, org)
}

fn create_rust_ios_files(path: &Path, name: &str, package_name: &str, org: &str) -> Result<()> {
    let ios_path = path.join("platforms/ios");
    let app_path = ios_path.join("BlincApp");
    let xcodeproj = ios_path.join("BlincApp.xcodeproj");

    fs::create_dir_all(&app_path)?;
    fs::create_dir_all(&xcodeproj)?;
    fs::create_dir_all(ios_path.join("libs/device"))?;
    fs::create_dir_all(ios_path.join("libs/simulator"))?;

    crate::mobile::write_ios_sources(&ios_path, name, package_name, org)?;

    // build-ios.sh
    fs::write(
        ios_path.join("build-ios.sh"),
        format!(
            r#"#!/bin/bash
# Build script for {name} iOS

set -e

SCRIPT_DIR="$(cd "$(dirname "${{BASH_SOURCE[0]}}")" && pwd)"
cd "$SCRIPT_DIR/../.."

LIB_NAME="lib{package_name}.a"
TARGET_ARM64="aarch64-apple-ios"
TARGET_SIM_ARM64="aarch64-apple-ios-sim"

BUILD_MODE="${{1:-debug}}"
CARGO_FLAGS=""
TARGET_DIR="debug"

if [ "$BUILD_MODE" = "release" ]; then
    CARGO_FLAGS="--release"
    TARGET_DIR="release"
    echo "Building in RELEASE mode..."
else
    echo "Building in DEBUG mode..."
fi

# Ensure iOS targets are installed
if ! rustup target list --installed | grep -q "$TARGET_ARM64"; then
    rustup target add "$TARGET_ARM64"
fi
if ! rustup target list --installed | grep -q "$TARGET_SIM_ARM64"; then
    rustup target add "$TARGET_SIM_ARM64"
fi

# Build for device and simulator
echo "Building for device ($TARGET_ARM64)..."
cargo build --features ios $CARGO_FLAGS --target "$TARGET_ARM64"

echo "Building for simulator ($TARGET_SIM_ARM64)..."
cargo build --features ios $CARGO_FLAGS --target "$TARGET_SIM_ARM64"

# Copy libraries
LIBS_DIR="$SCRIPT_DIR/libs"
mkdir -p "$LIBS_DIR/device" "$LIBS_DIR/simulator"
cp "target/$TARGET_ARM64/$TARGET_DIR/$LIB_NAME" "$LIBS_DIR/device/"
cp "target/$TARGET_SIM_ARM64/$TARGET_DIR/$LIB_NAME" "$LIBS_DIR/simulator/"

echo ""
echo "Build complete! Libraries at:"
echo "  Device:    $LIBS_DIR/device/$LIB_NAME"
echo "  Simulator: $LIBS_DIR/simulator/$LIB_NAME"
echo ""
echo "Open BlincApp.xcodeproj in Xcode to build and run."
"#
        ),
    )?;

    // README
    fs::write(
        ios_path.join("README.md"),
        format!(
            r#"# {name} - iOS

## Building

1. Build the Rust library:

```bash
cd platforms/ios
./build-ios.sh        # Debug build
./build-ios.sh release  # Release build
```

2. Open in Xcode:

```bash
open BlincApp.xcodeproj
```

3. Select target and run (Cmd+R)

## Requirements

- Xcode 15+
- iOS 15+ deployment target
- Rust iOS targets: `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`
"#
        ),
    )?;

    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
#[path = "project/tests/ios.rs"]
mod ios_tests;

#[cfg(test)]
#[path = "project/tests/android.rs"]
mod android_tests;

#[cfg(test)]
#[path = "project/tests/templates.rs"]
mod template_tests;
