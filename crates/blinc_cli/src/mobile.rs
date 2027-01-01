//! The Android and iOS projects that `blinc new --rust` writes.
//!
//! The files come from `templates/`. The app in `mobile/example` is their reference, and the
//! tests in `project/tests` fail when a template drifts from it.

use anyhow::Result;
use std::fs;
use std::path::Path;

/// The names that the templates hold as `{{TOKEN}}` text.
struct Names<'a> {
    display: &'a str,
    lib: &'a str,
    application_id: String,
}

impl Names<'_> {
    fn render(&self, template: &str) -> String {
        template
            .replace("{{APPLICATION_ID}}", &self.application_id)
            .replace("{{LIB_NAME}}", self.lib)
            .replace("{{DISPLAY_NAME}}", self.display)
    }
}

fn write(path: &Path, content: impl AsRef<[u8]>) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, content)?;
    Ok(())
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<()> {
    Ok(())
}

/// Write `platforms/android` for the project at `path`.
pub fn write_android(path: &Path, name: &str, package_name: &str, org: &str) -> Result<()> {
    let names = Names {
        display: name,
        lib: package_name,
        application_id: format!("{org}.{package_name}"),
    };
    let android = path.join("platforms/android");
    let app = android.join("app");
    let kotlin = app.join("src/main/kotlin/com/blinc");

    write(
        &android.join("settings.gradle.kts"),
        names.render(include_str!("../templates/android/settings.gradle.kts")),
    )?;
    write(
        &android.join("build.gradle.kts"),
        include_str!("../templates/android/build.gradle.kts"),
    )?;
    write(
        &android.join("gradle.properties"),
        include_str!("../templates/android/gradle.properties"),
    )?;
    write(
        &app.join("build.gradle.kts"),
        names.render(include_str!("../templates/android/app.build.gradle.kts")),
    )?;
    write(
        &app.join("src/main/AndroidManifest.xml"),
        names.render(include_str!("../templates/android/AndroidManifest.xml")),
    )?;
    write(
        &kotlin.join("MainActivity.kt"),
        names.render(include_str!("../templates/android/MainActivity.kt")),
    )?;
    write(
        &kotlin.join("BlincNativeBridge.kt"),
        include_str!("../templates/android/BlincNativeBridge.kt"),
    )?;
    write(
        &kotlin.join("BlincIme.kt"),
        include_str!("../templates/android/BlincIme.kt"),
    )?;
    write(
        &kotlin.join("BlincAccessibility.kt"),
        include_str!("../templates/android/BlincAccessibility.kt"),
    )?;

    // The Gradle wrapper, so that a project builds without a Gradle install.
    write(
        &android.join("gradle/wrapper/gradle-wrapper.properties"),
        include_str!("../templates/android/gradle-wrapper.properties"),
    )?;
    write(
        &android.join("gradle/wrapper/gradle-wrapper.jar"),
        include_bytes!("../templates/android/gradle-wrapper.jar"),
    )?;
    write(
        &android.join("gradlew"),
        include_str!("../templates/android/gradlew"),
    )?;
    make_executable(&android.join("gradlew"))?;
    write(
        &android.join("gradlew.bat"),
        include_str!("../templates/android/gradlew.bat"),
    )?;
    Ok(())
}

/// Write the Swift sources, the plist and the Xcode project of `platforms/ios`.
pub fn write_ios_sources(ios: &Path, name: &str, package_name: &str, org: &str) -> Result<()> {
    let names = Names {
        display: name,
        lib: package_name,
        application_id: format!("{org}.{package_name}"),
    };
    let app = ios.join("BlincApp");

    for (file, content) in [
        (
            "AppDelegate.swift",
            include_str!("../templates/ios/AppDelegate.swift"),
        ),
        (
            "SceneDelegate.swift",
            include_str!("../templates/ios/SceneDelegate.swift"),
        ),
        (
            "BlincMetalView.swift",
            include_str!("../templates/ios/BlincMetalView.swift"),
        ),
        (
            "BlincNativeBridge.swift",
            include_str!("../templates/ios/BlincNativeBridge.swift"),
        ),
        (
            "BlincAccessibility.swift",
            include_str!("../templates/ios/BlincAccessibility.swift"),
        ),
        (
            "Blinc-Bridging-Header.h",
            include_str!("../templates/ios/Blinc-Bridging-Header.h"),
        ),
    ] {
        write(&app.join(file), content)?;
    }
    write(
        &app.join("BlincViewController.swift"),
        names.render(include_str!("../templates/ios/BlincViewController.swift")),
    )?;
    write(
        &app.join("Info.plist"),
        names.render(include_str!("../templates/ios/Info.plist")),
    )?;
    write(
        &ios.join("BlincApp.xcodeproj/project.pbxproj"),
        names.render(include_str!("../templates/ios/project.pbxproj")),
    )?;
    Ok(())
}
