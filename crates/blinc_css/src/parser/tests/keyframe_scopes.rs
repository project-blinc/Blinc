//! `@keyframes` that read `var()`, `currentColor` and `em`, as the element that plays them gives
//! them.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::element_style::ElementStyle;
use crate::parser::*;

/// The scope of an element that the rules in `css` that set custom properties match.
fn scope_of(css: &str) -> CustomScope {
    let sheet = Stylesheet::parse_with_errors(css).stylesheet;
    let styles: Vec<&ElementStyle> = sheet.complex_rules().iter().map(|(_, s)| s).collect();
    CustomScope::inside(&CustomScope::new(), styles, &HashMap::new())
}

fn parse(css: &str) -> Stylesheet {
    let result = Stylesheet::parse_with_errors(css);
    assert!(result.errors.is_empty(), "{css}: {:?}", result.errors);
    result.stylesheet
}

const GROW: &str = "#a { animation: grow 100ms linear; } \
    @keyframes grow { from { opacity: 0.1; } to { opacity: var(--peak, 0.9); } }";

fn last_opacity(animation: &blinc_animation::MultiKeyframeAnimation) -> Option<f32> {
    animation.keyframes().last()?.properties.opacity
}

#[test]
fn a_keyframe_reads_a_custom_property_that_the_element_sets() {
    let sheet = parse(GROW);
    let scope = scope_of(".x { --peak: 0.4; }");
    let animation = sheet
        .resolve_keyframe_animation_in("a", None, &scope)
        .expect("animation");
    assert_eq!(last_opacity(&animation), Some(0.4));
}

#[test]
fn a_keyframe_keeps_its_fallback_where_the_element_sets_nothing() {
    let sheet = parse(GROW);
    let animation = sheet
        .resolve_keyframe_animation_in("a", None, &CustomScope::new())
        .expect("animation");
    assert_eq!(last_opacity(&animation), Some(0.9));
    let plain = sheet.resolve_keyframe_animation("a").expect("animation");
    assert_eq!(last_opacity(&plain), Some(0.9));
}

#[test]
fn a_keyframe_that_reads_nothing_the_scope_sets_is_not_copied() {
    let sheet = parse(GROW);
    let unrelated = scope_of(".x { --other: 1px; }");
    assert!(matches!(
        sheet.keyframes_in_scope("grow", &unrelated),
        Some(Cow::Borrowed(_))
    ));
    let related = scope_of(".x { --peak: 0.2; }");
    assert!(matches!(
        sheet.keyframes_in_scope("grow", &related),
        Some(Cow::Owned(_))
    ));
}

#[test]
fn a_keyframe_value_that_reads_an_unset_custom_property_is_not_reported() {
    let result = Stylesheet::parse_with_errors(
        "@keyframes k { to { opacity: var(--peak); } } #a { animation: k 1s; }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let animation = result
        .stylesheet
        .resolve_keyframe_animation_in("a", None, &scope_of(".x { --peak: 0.3; }"))
        .expect("animation");
    assert_eq!(last_opacity(&animation), Some(0.3));
}

#[test]
fn a_keyframe_reads_current_color_as_the_color_of_the_element() {
    let sheet = parse(
        "#a { animation: glow 1s; } \
         @keyframes glow { from { background-color: #000000; } to { background-color: currentColor; } }",
    );
    assert!(sheet.reads_current_color());
    assert!(sheet.keyframes_read_scopes());
    let scope = CustomScope::new().with_current_color("rgba(255, 0, 0, 1)");
    let animation = sheet
        .resolve_keyframe_animation_in("a", None, &scope)
        .expect("animation");
    assert_eq!(
        animation
            .keyframes()
            .last()
            .unwrap()
            .properties
            .background_color,
        Some([1.0, 0.0, 0.0, 1.0])
    );
}

#[test]
fn a_keyframe_reads_em_as_the_font_size_of_the_element() {
    let sheet = parse(
        "#a { animation: grow 1s; } \
         @keyframes grow { from { border-width: 0px; } to { border-width: 0.5em; } }",
    );
    assert!(sheet.reads_em());
    let scope = CustomScope::new().with_font_sizes(10.0, 20.0);
    let animation = sheet
        .resolve_keyframe_animation_in("a", None, &scope)
        .expect("animation");
    assert_eq!(
        animation
            .keyframes()
            .last()
            .unwrap()
            .properties
            .border_width,
        Some(10.0)
    );
}

#[test]
fn the_state_animation_is_read_in_the_scope_too() {
    let sheet = parse(&format!(
        "{GROW} #b:hover {{ animation: grow 100ms linear; }}"
    ));
    let scope = scope_of(".x { --peak: 0.6; }");
    let animation = sheet
        .resolve_keyframe_animation_in("b", Some(ElementState::Hover), &scope)
        .expect("animation");
    assert_eq!(last_opacity(&animation), Some(0.6));
}

#[test]
fn keyframes_read_scopes_only_for_values_that_an_element_gives() {
    assert!(!parse(GROW).keyframes_read_scopes(), "no rule sets --peak");
    assert!(parse(&format!("{GROW} .x {{ --peak: 0.4; }}")).keyframes_read_scopes());
    assert!(
        !parse(":root { --peak: 0.5; } @keyframes k { to { opacity: var(--peak); } }")
            .keyframes_read_scopes(),
        "a variable of :root is read when the sheet is parsed"
    );
    assert!(!parse("@keyframes k { to { opacity: 0.5; } }").keyframes_read_scopes());
}
