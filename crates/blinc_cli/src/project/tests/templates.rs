//! The generated Android and iOS projects against `mobile/example`, the app that the templates
//! copy, and the dependency lines of the generated `Cargo.toml`.

use std::{
    fs,
    path::{Path, PathBuf},
};

fn example() -> Option<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mobile/example/platforms");
    dir.exists().then_some(dir)
}

fn generate(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("blinc-templates-{tag}-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    super::create_rust_android_files(&root, "example", "example", "com.blinc").unwrap();
    super::create_rust_ios_files(&root, "example", "example", "com.blinc").unwrap();
    root
}

#[test]
fn android_project_matches_the_example_app() {
    let Some(example) = example() else { return };
    let root = generate("android");
    let generated = root.join("platforms/android");
    for file in [
        "build.gradle.kts",
        "settings.gradle.kts",
        "gradle.properties",
        "gradlew",
        "gradlew.bat",
        "gradle/wrapper/gradle-wrapper.properties",
        "gradle/wrapper/gradle-wrapper.jar",
        "app/build.gradle.kts",
        "app/src/main/AndroidManifest.xml",
        "app/src/main/kotlin/com/blinc/MainActivity.kt",
        "app/src/main/kotlin/com/blinc/BlincNativeBridge.kt",
        "app/src/main/kotlin/com/blinc/BlincIme.kt",
        "app/src/main/kotlin/com/blinc/BlincAccessibility.kt",
    ] {
        assert_eq!(
            fs::read(example.join("android").join(file)).unwrap(),
            fs::read(generated.join(file)).unwrap(),
            "the Android template differs from the example app: {file}"
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn ios_sources_match_the_example_app() {
    let Some(example) = example() else { return };
    let root = generate("ios");
    let generated = root.join("platforms/ios/BlincApp");
    for file in [
        "AppDelegate.swift",
        "SceneDelegate.swift",
        "BlincMetalView.swift",
        "BlincViewController.swift",
        "BlincNativeBridge.swift",
        "Blinc-Bridging-Header.h",
    ] {
        assert_eq!(
            fs::read(example.join("ios/BlincApp").join(file)).unwrap(),
            fs::read(generated.join(file)).unwrap(),
            "the iOS template differs from the example app: {file}"
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn ios_project_compiles_every_source_and_opens_the_scene() {
    let root = generate("ios-project");
    let ios = root.join("platforms/ios");
    let project = fs::read_to_string(ios.join("BlincApp.xcodeproj/project.pbxproj")).unwrap();
    for file in [
        "AppDelegate.swift",
        "SceneDelegate.swift",
        "BlincViewController.swift",
        "BlincMetalView.swift",
        "BlincNativeBridge.swift",
        "BlincAccessibility.swift",
    ] {
        assert!(
            project.contains(&format!("{file} in Sources"))
                || project.contains(&format!("path = {file};")),
            "the Xcode project does not list {file}"
        );
        assert!(
            ios.join("BlincApp").join(file).exists(),
            "{file} is not written"
        );
    }
    let plist = fs::read_to_string(ios.join("BlincApp/Info.plist")).unwrap();
    assert!(plist.contains("UIApplicationSceneManifest"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn generated_files_keep_no_template_token() {
    let root = generate("tokens");
    let mut stack = vec![root.join("platforms")];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(text) = fs::read_to_string(&path) {
                assert!(
                    !text.contains("{{"),
                    "{} holds a template token",
                    path.display()
                );
            }
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn dependencies_name_the_release_line_of_the_cli() {
    let line = super::release_line();
    assert_eq!(
        super::blinc_dependency(None, "blinc_core", "crates", ""),
        format!("blinc_core = \"{line}\"")
    );
    assert_eq!(
        super::blinc_dependency(None, "blinc_app", "crates", "default-features = false"),
        format!("blinc_app = {{ version = \"{line}\", default-features = false }}")
    );
    assert_eq!(
        super::blinc_dependency(Some("/src/blinc"), "blinc_core", "crates", ""),
        "blinc_core = { path = \"/src/blinc/crates/blinc_core\" }"
    );
    // The release line is the one of the workspace that this CLI belongs to.
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    if let Ok(text) = fs::read_to_string(manifest) {
        let version = text
            .lines()
            .skip_while(|l| !l.starts_with("[workspace.package]"))
            .find_map(|l| l.strip_prefix("version = \""))
            .and_then(|v| v.split('"').next())
            .unwrap();
        let workspace: Vec<_> = version.split('.').take(2).collect();
        assert_eq!(line, workspace.join("."));
    }
}
