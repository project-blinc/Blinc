//! `FontRegistry::load_font_file` maps a font file once.

use std::path::Path;

use blinc_text::FontRegistry;

fn fixture() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/notosansarabic/font.ttf")
}

#[test]
fn a_font_file_adds_its_faces_and_a_second_load_adds_none() {
    let mut registry = FontRegistry::new();
    let added = registry.load_font_file(fixture());
    assert!(added > 0, "the file holds a face");

    let generation = registry.generation();
    assert_eq!(registry.load_font_file(fixture()), 0, "already mapped");
    assert_eq!(registry.generation(), generation, "nothing changed");
}

#[test]
fn a_file_that_is_not_there_adds_nothing() {
    let mut registry = FontRegistry::new();
    let generation = registry.generation();
    assert_eq!(registry.load_font_file("/no/such/font.ttf"), 0);
    assert_eq!(registry.generation(), generation);
}

#[test]
fn loading_a_file_changes_what_a_lookup_can_answer() {
    let mut registry = FontRegistry::new();
    let before = registry.generation();
    registry.load_font_file(fixture());
    assert_ne!(registry.generation(), before);
}
