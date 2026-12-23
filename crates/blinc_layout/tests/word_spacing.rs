//! `word_spacing` widens each word separator, in what a text measures and in what is drawn.

#![cfg(feature = "text_measurer")]

use blinc_layout::css_parser::Stylesheet;
use blinc_layout::div::{GenericFont, div};
use blinc_layout::renderer::{ElementType, RenderTree};
use blinc_layout::text::text;
use blinc_layout::text_measure::{TextLayoutOptions, measure_text_with_options};
use blinc_text::TextRenderer;
use blinc_text::layout::LayoutOptions;
use blinc_text::registry::GenericFont as TextGeneric;

const SIZE: f32 = 16.0;
const SPACING: f32 = 10.0;
const TEXT: &str = "one two\u{a0}three";

fn width(spacing: f32, max_width: Option<f32>) -> (f32, u32) {
    let mut o = TextLayoutOptions::new();
    o.generic_font = GenericFont::System;
    o.word_spacing = spacing;
    o.max_width = max_width;
    let m = measure_text_with_options(TEXT, SIZE, &o);
    (m.width, m.line_count)
}

#[test]
fn each_separator_adds_the_spacing_to_what_is_measured_and_drawn() {
    blinc_layout::text_measurer::init_text_measurer();
    let added = width(SPACING, None).0 - width(0.0, None).0;
    assert!((added - 2.0 * SPACING).abs() < 0.01, "measured {added}");

    let mut renderer = TextRenderer::new();
    let mut last_x = |word_spacing: f32| {
        let options = {
            let mut value = LayoutOptions::default();
            value.word_spacing = word_spacing;
            value
        };
        renderer
            .prepare_text_with_style(
                TEXT,
                SIZE,
                [1.0; 4],
                &options,
                None,
                TextGeneric::System,
                400,
                false,
            )
            .ok()
            .and_then(|p| p.glyphs.last().map(|g| g.bounds[0]))
    };
    let (Some(plain), Some(spaced)) = (last_x(0.0), last_x(SPACING)) else {
        eprintln!("SKIP: renderer unavailable");
        return;
    };
    // Glyphs sit on whole or half pixels.
    assert!(
        (spaced - plain - 2.0 * SPACING).abs() < 1.0,
        "the last glyph moved {}",
        spaced - plain
    );
}

#[test]
fn spaced_words_wrap_where_they_no_longer_fit() {
    blinc_layout::text_measurer::init_text_measurer();
    let fits = width(0.0, None).0 + 1.0;
    assert_eq!(width(0.0, Some(fits)).1, 1);
    assert!(width(SPACING, Some(fits)).1 > 1);
}

#[test]
fn a_text_box_that_does_not_wrap_holds_its_spacing() {
    blinc_layout::text_measurer::init_text_measurer();
    let box_width = |word: f32, letter: f32| {
        let element = text(TEXT)
            .size(SIZE)
            .no_wrap()
            .word_spacing(word)
            .letter_spacing(letter);
        let mut tree = RenderTree::from_element(&element);
        tree.compute_layout(800.0, 100.0);
        tree.get_absolute_bounds(tree.root().unwrap())
            .unwrap()
            .width
    };
    let plain = box_width(0.0, 0.0);
    let words = box_width(SPACING, 0.0) - plain;
    assert!((words - 2.0 * SPACING).abs() <= 1.0, "words added {words}");
    let letters = box_width(0.0, 2.0) - plain;
    let expected = 2.0 * TEXT.chars().count() as f32;
    assert!((letters - expected).abs() <= 1.0, "letters added {letters}");
}

/// The `word_spacing` the first text under `host` is measured at under `css`,
/// and the width of its box.
fn styled(host: &impl blinc_layout::div::ElementBuilder, css: &str) -> (f32, f32) {
    blinc_layout::text_measurer::init_text_measurer();
    let mut tree = RenderTree::from_element(host);
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.compute_layout(800.0, 200.0);
    let mut stack = vec![tree.root().unwrap()];
    while let Some(id) = stack.pop() {
        if let Some(ElementType::Text(t)) = tree.get_render_node(id).map(|n| &n.element_type) {
            let spacing = t.word_spacing;
            return (spacing, tree.get_absolute_bounds(id).unwrap().width);
        }
        stack.extend(tree.layout_tree.children(id));
    }
    panic!("no text node");
}

#[test]
fn a_rule_spaces_the_words_of_a_text_and_of_what_a_container_holds() {
    for no_wrap in [false, true] {
        let label = || {
            let label = text(TEXT).size(SIZE).class("label");
            if no_wrap { label.no_wrap() } else { label }
        };
        let host = || {
            div()
                .w(800.0)
                .flex_row()
                .items_start()
                .child(div().class("box").flex_row().child(label()))
        };
        let (_, plain) = styled(&host(), "");
        for css in [
            ".label { word-spacing: 10px }",
            ".box { word-spacing: 10px }",
        ] {
            let (spacing, width) = styled(&host(), css);
            assert_eq!(spacing, SPACING, "{css}, no_wrap={no_wrap}");
            assert!(
                (width - plain - 2.0 * SPACING).abs() <= 1.0,
                "{css}, no_wrap={no_wrap}: {width} from {plain}"
            );
        }
        assert_eq!(styled(&host(), ".box { word-spacing: normal }").0, 0.0);
    }
}

#[test]
fn a_call_on_the_text_beats_a_container_and_yields_to_its_own_rule() {
    let host = div().w(800.0).child(
        div()
            .class("box")
            .child(text(TEXT).class("label").word_spacing(3.0)),
    );
    assert_eq!(styled(&host, ".box { word-spacing: 10px }").0, 3.0);
    assert_eq!(styled(&host, ".label { word-spacing: 10px }").0, SPACING);
}

mod estimator {
    use super::*;

    #[test]
    fn the_estimator_counts_each_separator() {
        let added = width(SPACING, None).0 - width(0.0, None).0;
        assert!(
            (added - 2.0 * SPACING).abs() < 0.01,
            "estimator added {added}"
        );
    }
}
