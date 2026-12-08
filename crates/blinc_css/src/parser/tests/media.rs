//! `@media` queries and the sheets that hold them.

use super::super::*;
use std::collections::HashMap;

fn matches(query: &str, width: f32, height: f32) -> bool {
    MediaQueryList::parse(query)
        .unwrap_or_else(|e| panic!("`{query}` did not parse: {e}"))
        .matches(Viewport::new(width, height))
}

/// Whether the query matches a 100 by 100 window on a device that reports `environment`.
fn on_device(query: &str, environment: MediaEnvironment) -> bool {
    MediaQueryList::parse(query)
        .unwrap_or_else(|e| panic!("`{query}` did not parse: {e}"))
        .matches(Viewport::new(100.0, 100.0).with_environment(environment))
}

/// A mouse on a screen of 2 device pixels for each CSS pixel, with the dark scheme on.
fn desktop() -> MediaEnvironment {
    MediaEnvironment {
        hover: Some(true),
        pointer: Some(PointerAccuracy::Fine),
        resolution: Some(2.0),
        color_scheme: Some(SchemePreference::Dark),
        reduced_motion: Some(false),
    }
}

fn phone() -> MediaEnvironment {
    MediaEnvironment {
        hover: Some(false),
        pointer: Some(PointerAccuracy::Coarse),
        resolution: Some(3.0),
        color_scheme: Some(SchemePreference::Light),
        reduced_motion: Some(true),
    }
}

#[test]
fn min_and_max_width_are_inclusive() {
    assert!(matches("(min-width: 600px)", 600.0, 400.0));
    assert!(!matches("(min-width: 600px)", 599.0, 400.0));
    assert!(matches("(max-width: 600px)", 600.0, 400.0));
    assert!(!matches("(max-width: 600px)", 601.0, 400.0));
    assert!(matches("(min-height: 300px)", 100.0, 300.0));
    assert!(!matches("(max-height: 300px)", 100.0, 301.0));
}

#[test]
fn queries_join_with_and_or_not() {
    let q = "(min-width: 400px) and (max-width: 700px)";
    assert!(matches(q, 400.0, 100.0) && matches(q, 700.0, 100.0));
    assert!(!matches(q, 399.0, 100.0) && !matches(q, 701.0, 100.0));

    let q = "(width < 400px) or (width > 800px)";
    assert!(matches(q, 300.0, 100.0) && matches(q, 900.0, 100.0));
    assert!(!matches(q, 500.0, 100.0));

    let q = "not (width < 600px)";
    assert!(matches(q, 600.0, 100.0));
    assert!(!matches(q, 599.0, 100.0));
}

#[test]
fn a_comma_is_or() {
    let q = "(max-width: 500px), (min-width: 900px)";
    assert!(matches(q, 400.0, 100.0));
    assert!(matches(q, 1000.0, 100.0));
    assert!(!matches(q, 700.0, 100.0));
}

#[test]
fn media_types() {
    assert!(matches("all", 100.0, 100.0));
    assert!(matches("screen", 100.0, 100.0));
    assert!(matches("only screen and (min-width: 50px)", 100.0, 100.0));
    assert!(!matches("print", 100.0, 100.0));
    assert!(!matches("print and (min-width: 50px)", 100.0, 100.0));
    assert!(matches("not print", 100.0, 100.0));
    assert!(!matches("not screen", 100.0, 100.0));
    assert!(!matches("screen and (min-width: 500px)", 100.0, 100.0));
    assert!(matches("not screen and (min-width: 500px)", 100.0, 100.0));
}

#[test]
fn range_syntax() {
    assert!(matches("(width >= 600px)", 600.0, 100.0));
    assert!(!matches("(width > 600px)", 600.0, 100.0));
    assert!(matches("(width <= 600px)", 600.0, 100.0));
    assert!(matches("(width = 600px)", 600.0, 100.0));
    assert!(matches("(600px > width)", 500.0, 100.0));
    assert!(!matches("(600px > width)", 600.0, 100.0));

    let q = "(400px <= width <= 700px)";
    assert!(matches(q, 400.0, 100.0) && matches(q, 700.0, 100.0));
    assert!(!matches(q, 399.0, 100.0) && !matches(q, 701.0, 100.0));
    let q = "(400px < width < 700px)";
    assert!(!matches(q, 400.0, 100.0) && matches(q, 401.0, 100.0));
    let q = "(700px > width > 400px)";
    assert!(matches(q, 500.0, 100.0) && !matches(q, 700.0, 100.0));
}

#[test]
fn lengths_in_other_units() {
    assert!(matches("(min-width: 40em)", 640.0, 100.0));
    assert!(!matches("(min-width: 40em)", 639.0, 100.0));
    assert!(matches("(min-width: 40rem)", 640.0, 100.0));
    assert!(matches("(min-width: 1in)", 96.0, 100.0));
    assert!(matches("(min-width: 0)", 0.0, 100.0));
    assert!(matches("(min-width: 12pt)", 16.0, 100.0));
}

#[test]
fn orientation_and_aspect_ratio() {
    assert!(matches("(orientation: portrait)", 400.0, 800.0));
    assert!(matches("(orientation: portrait)", 500.0, 500.0));
    assert!(!matches("(orientation: portrait)", 800.0, 400.0));
    assert!(matches("(orientation: landscape)", 800.0, 400.0));

    assert!(matches("(min-aspect-ratio: 16/9)", 1920.0, 1080.0));
    assert!(!matches("(min-aspect-ratio: 16/9)", 1000.0, 1000.0));
    assert!(matches("(max-aspect-ratio: 1)", 1000.0, 1000.0));
    assert!(matches("(aspect-ratio >= 2)", 1000.0, 500.0));
}

#[test]
fn case_does_not_matter_in_keywords_and_names() {
    assert!(matches("SCREEN AND (MIN-WIDTH: 600PX)", 700.0, 100.0));
}

#[test]
fn a_feature_the_engine_does_not_know_never_matches() {
    assert!(!matches("(color-gamut: p3)", 100.0, 100.0));
    assert!(!matches("not (color-gamut: p3)", 100.0, 100.0));
    assert!(!matches("(prefers-contrast: more)", 100.0, 100.0));
    assert!(!matches("screen and (color-gamut: p3)", 100.0, 100.0));
    // An unknown part does not hide a known one that decides the answer.
    assert!(matches(
        "(color-gamut: p3) or (min-width: 50px)",
        100.0,
        100.0
    ));
    assert!(!matches(
        "(color-gamut: p3) and (min-width: 500px)",
        100.0,
        100.0
    ));
}

#[test]
fn a_feature_the_device_did_not_report_never_matches() {
    let none = MediaEnvironment::default();
    for query in [
        "(hover: hover)",
        "(hover: none)",
        "(pointer: fine)",
        "(min-resolution: 1dppx)",
        "(prefers-color-scheme: dark)",
        "(prefers-reduced-motion: reduce)",
        "(hover)",
        "(resolution)",
    ] {
        assert!(!on_device(query, none), "`{query}` matched");
        assert!(
            !on_device(&format!("not {query}"), none),
            "`not {query}` matched"
        );
    }
    assert!(on_device("(hover: hover) or (min-width: 50px)", none));
}

#[test]
fn hover_and_pointer_follow_the_device() {
    assert!(on_device("(hover: hover)", desktop()));
    assert!(!on_device("(hover: none)", desktop()));
    assert!(on_device("(hover)", desktop()));
    assert!(on_device("(pointer: fine)", desktop()));
    assert!(!on_device("(pointer: coarse)", desktop()));
    assert!(on_device("(pointer)", desktop()));
    assert!(on_device("(any-hover: hover)", desktop()));
    assert!(on_device("(any-pointer: fine)", desktop()));

    assert!(on_device("(hover: none)", phone()));
    assert!(!on_device("(hover)", phone()));
    assert!(on_device("(pointer: coarse)", phone()));
    assert!(on_device("not (hover: hover)", phone()));
    assert!(on_device("(hover: none) and (pointer: coarse)", phone()));

    let pen_free = MediaEnvironment {
        pointer: Some(PointerAccuracy::None),
        ..desktop()
    };
    assert!(on_device("(pointer: none)", pen_free));
    assert!(!on_device("(pointer)", pen_free));
}

#[test]
fn resolution_takes_dppx_x_dpi_and_dpcm() {
    assert!(on_device("(min-resolution: 2dppx)", desktop()));
    assert!(on_device("(min-resolution: 2x)", desktop()));
    assert!(on_device("(min-resolution: 192dpi)", desktop()));
    assert!(on_device("(min-resolution: 75dpcm)", desktop()));
    assert!(!on_device("(min-resolution: 3dppx)", desktop()));
    assert!(on_device("(max-resolution: 2.5x)", desktop()));
    assert!(!on_device("(max-resolution: 1.9x)", desktop()));
    assert!(on_device("(resolution: 2dppx)", desktop()));
    assert!(on_device("(resolution >= 1.5dppx)", desktop()));
    assert!(on_device("(1dppx < resolution < 3dppx)", desktop()));
    assert!(!on_device("(resolution < 2dppx)", desktop()));
    assert!(on_device("(resolution)", desktop()));
    assert!(on_device("(min-resolution: 3dppx)", phone()));
}

#[test]
fn the_scheme_and_the_motion_preference_follow_the_user() {
    assert!(on_device("(prefers-color-scheme: dark)", desktop()));
    assert!(!on_device("(prefers-color-scheme: light)", desktop()));
    assert!(on_device("not (prefers-color-scheme: light)", desktop()));
    assert!(on_device("(prefers-color-scheme)", desktop()));
    assert!(on_device("(prefers-color-scheme: light)", phone()));
    assert!(!on_device("(prefers-color-scheme: no-preference)", phone()));

    assert!(on_device(
        "(prefers-reduced-motion: no-preference)",
        desktop()
    ));
    assert!(!on_device("(prefers-reduced-motion: reduce)", desktop()));
    assert!(!on_device("(prefers-reduced-motion)", desktop()));
    assert!(on_device("(prefers-reduced-motion: reduce)", phone()));
    assert!(on_device("(prefers-reduced-motion)", phone()));
}

#[test]
fn a_device_feature_joins_a_size_feature() {
    let q = "(max-width: 600px) and (pointer: coarse)";
    assert!(on_device(q, phone()));
    assert!(!on_device(q, desktop()));
    let q = "(prefers-color-scheme: dark), (min-width: 5000px)";
    assert!(on_device(q, desktop()));
    assert!(!on_device(q, phone()));
}

#[test]
fn a_query_that_is_not_valid_does_not_parse() {
    for bad in [
        "",
        "(min-width: 600)",
        "(min-width: 600px",
        "(min-width: wide)",
        "(width >= 1px >= 2px)",
        "(1px < width > 2px)",
        "(1px = width = 2px)",
        "(min-width: 1px) and (max-width: 2px) or (x: y)",
        "(orientation: sideways)",
        "(hover: sometimes)",
        "(pointer: 5)",
        "(pointer)(hover)",
        "(prefers-color-scheme: purple)",
        "(prefers-reduced-motion: lots)",
        "(min-resolution: 2)",
        "(resolution: 2px)",
        "(resolution: dppx)",
        "(min-aspect-ratio: 16/0)",
        "(min-width: 4vw)",
        "(min-width: 1px) extra",
    ] {
        assert!(MediaQueryList::parse(bad).is_err(), "`{bad}` parsed");
    }
}

const SHEET: &str = "\
.a { opacity: 0.1; }\n\
@media (min-width: 600px) {\n\
    .a { opacity: 0.5; }\n\
    .a .b { opacity: 0.6; }\n\
}\n\
.c { opacity: 0.3; }\n";

fn opacity(sheet: &Stylesheet, class: &str) -> Option<f32> {
    sheet.get_class(class).and_then(|style| style.opacity)
}

#[test]
fn the_rules_of_a_block_are_not_in_the_sheet_until_it_is_resolved() {
    let sheet = Stylesheet::parse(SHEET).expect("css");
    assert!(sheet.has_media_queries());
    assert_eq!(opacity(&sheet, "a"), Some(0.1));
    assert_eq!(opacity(&sheet, "c"), Some(0.3));
    assert!(
        sheet
            .complex_rules()
            .iter()
            .all(|(s, _)| s.segments.len() == 1)
    );
    assert_eq!(sheet.media_matches(Viewport::new(500.0, 400.0)), [false]);
    assert_eq!(sheet.media_matches(Viewport::new(700.0, 400.0)), [true]);
}

#[test]
fn a_sheet_without_a_block_resolves_to_itself() {
    let sheet = Stylesheet::parse(".a { opacity: 0.1; }").expect("css");
    assert!(!sheet.has_media_queries());
    assert!(sheet.media_matches(Viewport::new(700.0, 400.0)).is_empty());
    assert!(sheet.resolve_media(&[]).is_none());
}

#[test]
fn a_block_that_does_not_match_resolves_to_the_sheet_itself() {
    let sheet = Stylesheet::parse(SHEET).expect("css");
    assert!(sheet.resolve_media(&[false]).is_none());
}

#[test]
fn a_matching_block_changes_the_rules_it_sets() {
    let sheet = Stylesheet::parse(SHEET).expect("css");
    let resolved = sheet.resolve_media(&[true]).expect("a block matches");
    assert_eq!(opacity(&resolved, "a"), Some(0.5));
    assert_eq!(opacity(&resolved, "c"), Some(0.3), "rules outside it stay");
    assert!(
        resolved
            .complex_rules()
            .iter()
            .any(|(s, _)| s.segments.len() == 2),
        "the descendant rule of the block is there"
    );
    assert!(!resolved.has_media_queries());
}

#[test]
fn rules_keep_their_order_around_a_block() {
    let after = Stylesheet::parse(
        ".a { opacity: 0.1; } @media (min-width: 1px) { .a { opacity: 0.5; } } .a { opacity: 0.9; }",
    )
    .expect("css");
    assert_eq!(
        opacity(&after.resolve_media(&[true]).unwrap(), "a"),
        Some(0.9),
        "a rule written after the block wins at the same specificity"
    );
    let before = Stylesheet::parse(
        ".a { opacity: 0.1; } .a { opacity: 0.9; } @media (min-width: 1px) { .a { opacity: 0.5; } }",
    )
    .expect("css");
    assert_eq!(
        opacity(&before.resolve_media(&[true]).unwrap(), "a"),
        Some(0.5)
    );
}

#[test]
fn several_blocks_are_matched_one_by_one() {
    let sheet = Stylesheet::parse(
        "@media (max-width: 500px) { .a { opacity: 0.1; } } \
         @media (min-width: 400px) { .a { opacity: 0.2; } }",
    )
    .expect("css");
    assert_eq!(
        sheet.media_matches(Viewport::new(450.0, 100.0)),
        [true, true]
    );
    assert_eq!(
        sheet.media_matches(Viewport::new(300.0, 100.0)),
        [true, false]
    );
    let both = sheet.resolve_media(&[true, true]).unwrap();
    assert_eq!(opacity(&both, "a"), Some(0.2), "the later block wins");
    let first = sheet.resolve_media(&[true, false]).unwrap();
    assert_eq!(opacity(&first, "a"), Some(0.1));
}

#[test]
fn keyframes_in_a_block_come_with_it() {
    let sheet = Stylesheet::parse(
        "@media (min-width: 100px) { @keyframes spin { from { opacity: 0; } to { opacity: 1; } } }",
    )
    .expect("css");
    assert!(!sheet.contains_keyframes("spin"));
    assert!(
        sheet
            .resolve_media(&[true])
            .unwrap()
            .contains_keyframes("spin")
    );
}

#[test]
fn a_merged_sheet_keeps_the_blocks_of_both() {
    let mut base = Stylesheet::parse(".a { opacity: 0.1; } .c { opacity: 0.3; }").expect("css");
    let later =
        Stylesheet::parse("@media (min-width: 100px) { .a { opacity: 0.5; } }").expect("css");
    base.merge(later);
    assert!(base.has_media_queries());
    assert_eq!(opacity(&base, "a"), Some(0.1));
    let resolved = base.resolve_media(&[true]).unwrap();
    assert_eq!(opacity(&resolved, "a"), Some(0.5));
    assert_eq!(opacity(&resolved, "c"), Some(0.3));

    let mut with_block =
        Stylesheet::parse("@media (min-width: 100px) { .a { opacity: 0.5; } }").expect("css");
    with_block.merge(Stylesheet::parse(".a { opacity: 0.8; }").expect("css"));
    assert_eq!(
        opacity(&with_block.resolve_media(&[true]).unwrap(), "a"),
        Some(0.8),
        "a rule merged in after the block wins"
    );
}

#[test]
fn a_component_sheet_keeps_its_blocks_below_the_application() {
    let component = Stylesheet::parse("@media (min-width: 100px) { .a { opacity: 0.5; } }")
        .expect("css")
        .into_component();
    let mut app = Stylesheet::parse(".a { opacity: 0.8; }").expect("css");
    let mut merged = component;
    merged.merge(std::mem::take(&mut app));
    assert!(merged.has_media_queries());
    assert_eq!(
        opacity(&merged.resolve_media(&[true]).unwrap(), "a"),
        Some(0.8)
    );
}

#[test]
fn id_rules_around_a_block_resolve_where_they_were_written() {
    let sheet = Stylesheet::parse(
        "#x { opacity: 0.1; } @media (min-width: 1px) { #x { opacity: 0.5; } #y { opacity: 0.6; } } \
         #z { opacity: 0.3; } #x { opacity: 0.9; }",
    )
    .expect("css");
    let id = |sheet: &Stylesheet, id: &str| sheet.get(id).and_then(|s| s.opacity);
    assert_eq!(id(&sheet, "x"), Some(0.9));
    assert_eq!(id(&sheet, "y"), None);
    let resolved = sheet.resolve_media(&[true]).unwrap();
    assert_eq!(id(&resolved, "x"), Some(0.9), "the last rule wins");
    assert_eq!(id(&resolved, "y"), Some(0.6));
    assert_eq!(
        id(&resolved, "z"),
        Some(0.3),
        "a rule after the block stays"
    );
}

#[test]
fn a_component_sheet_marks_the_rules_of_its_blocks() {
    let component = Stylesheet::parse(
        ".a .b { opacity: 0.5; } @media (min-width: 100px) { .a .b { opacity: 0.6; } }",
    )
    .expect("css")
    .into_component();
    let resolved = component.resolve_media(&[true]).unwrap();
    assert!(!resolved.complex_rules().is_empty());
    assert!(
        resolved
            .complex_rules()
            .iter()
            .all(|(_, style)| style.component)
    );
}

#[test]
fn a_sheet_with_only_a_block_is_not_empty() {
    let sheet =
        Stylesheet::parse("@media (min-width: 100px) { .a { opacity: 0.5; } }").expect("css");
    assert!(!sheet.is_empty());
}

#[test]
fn a_query_that_does_not_parse_skips_its_block_with_a_warning() {
    let result = Stylesheet::parse_with_errors(
        ".a { opacity: 0.1; } @media (min-width: 600) { .a { opacity: 0.5; } } .c { opacity: 0.3; }",
    );
    assert!(!result.stylesheet.has_media_queries());
    assert_eq!(opacity(&result.stylesheet, "a"), Some(0.1));
    assert_eq!(opacity(&result.stylesheet, "c"), Some(0.3));
    assert!(
        result
            .errors
            .iter()
            .any(|e| e.severity == Severity::Warning && e.message.contains("@media")),
        "{:?}",
        result.errors
    );
}

/// The sheet as a window of `width` by 400 sees it.
fn at(sheet: &Stylesheet, width: f32) -> Stylesheet {
    let matches = sheet.media_matches(Viewport::new(width, 400.0));
    sheet
        .resolve_media(&matches)
        .unwrap_or_else(|| sheet.clone())
}

#[test]
fn a_block_inside_a_block_needs_both_queries() {
    let result = Stylesheet::parse_with_errors(
        ".a { opacity: 0.1; } \
         @media (max-width: 500px) { @media (min-width: 400px) { .a { opacity: 0.5; } } }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let sheet = result.stylesheet;
    assert_eq!(opacity(&at(&sheet, 300.0), "a"), Some(0.1), "too narrow");
    assert_eq!(opacity(&at(&sheet, 450.0), "a"), Some(0.5), "both match");
    assert_eq!(
        opacity(&at(&sheet, 600.0), "a"),
        Some(0.1),
        "the outer fails"
    );
}

#[test]
fn rules_around_a_nested_block_keep_the_order_they_were_written_in() {
    let sheet = Stylesheet::parse(
        ".a { opacity: 0.1; } \
         @media (min-width: 400px) { \
             .a { opacity: 0.2; } \
             @media (min-width: 800px) { .a { opacity: 0.3; } } \
             .b { opacity: 0.6; } \
             .a { opacity: 0.4; } \
         }",
    )
    .expect("css");
    assert_eq!(opacity(&at(&sheet, 300.0), "a"), Some(0.1));
    let outer = at(&sheet, 500.0);
    assert_eq!(
        opacity(&outer, "a"),
        Some(0.4),
        "the last rule of the block"
    );
    assert_eq!(opacity(&outer, "b"), Some(0.6));
    let both = at(&sheet, 900.0);
    assert_eq!(
        opacity(&both, "a"),
        Some(0.4),
        "the rule after the nested block wins"
    );
}

#[test]
fn a_nested_block_wins_over_the_rules_before_it() {
    let sheet = Stylesheet::parse(
        "@media (min-width: 400px) { .a { opacity: 0.2; } \
         @media (min-width: 800px) { .a { opacity: 0.3; } } }",
    )
    .expect("css");
    assert_eq!(opacity(&at(&sheet, 500.0), "a"), Some(0.2));
    assert_eq!(opacity(&at(&sheet, 900.0), "a"), Some(0.3));
}

#[test]
fn blocks_nest_more_than_one_deep() {
    let sheet = Stylesheet::parse(
        "@media (min-width: 100px) { @media (min-width: 200px) { @media (min-width: 300px) { \
         .a { opacity: 0.5; } } } }",
    )
    .expect("css");
    assert_eq!(opacity(&at(&sheet, 250.0), "a"), None);
    assert_eq!(opacity(&at(&sheet, 350.0), "a"), Some(0.5));
}

#[test]
fn a_block_inside_a_layer_is_a_component_rule() {
    let result = Stylesheet::parse_with_errors(
        "@layer base { .p .q { opacity: 0.1; } @media (min-width: 400px) { .p .q { opacity: 0.2; } } }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let sheet = result.stylesheet;
    assert!(sheet.has_media_queries());
    assert_eq!(sheet.complex_rules().len(), 1);
    let resolved = at(&sheet, 500.0);
    assert_eq!(
        resolved.complex_rules().len(),
        2,
        "the rule of the block is there"
    );
    assert!(
        resolved
            .complex_rules()
            .iter()
            .all(|(_, style)| style.component),
        "it sits below the application's rules, as the rest of the layer does"
    );
    assert_eq!(at(&sheet, 300.0).complex_rules().len(), 1);
}

#[test]
fn a_layer_in_a_block_is_a_component_rule_too() {
    let sheet =
        Stylesheet::parse("@media (min-width: 400px) { @layer base { .p .q { opacity: 0.2; } } }")
            .expect("css");
    let resolved = at(&sheet, 500.0);
    assert_eq!(resolved.complex_rules().len(), 1);
    assert!(
        resolved
            .complex_rules()
            .iter()
            .all(|(_, style)| style.component)
    );
}

#[test]
fn a_block_in_a_layer_sits_after_the_rules_before_the_layer() {
    // The rules written before the layer come first, so the block wins over them in source order.
    let sheet = Stylesheet::parse(
        "#x { opacity: 0.8; } .a { opacity: 0.8; } \
         @layer base { @media (min-width: 400px) { #x { opacity: 0.2; } .a { opacity: 0.2; } } } \
         #y { opacity: 0.5; }",
    )
    .expect("css");
    let resolved = at(&sheet, 500.0);
    assert_eq!(resolved.get("x").and_then(|s| s.opacity), Some(0.2));
    assert_eq!(opacity(&resolved, "a"), Some(0.2));
    assert_eq!(resolved.get("y").and_then(|s| s.opacity), Some(0.5));
}

#[test]
fn a_block_after_a_layer_keeps_its_place() {
    let sheet = Stylesheet::parse(
        "@layer base { .a { opacity: 0.1; } @media (min-width: 400px) { .a { opacity: 0.2; } } } \
         @media (min-width: 400px) { .b { opacity: 0.5; } } .c { opacity: 0.3; }",
    )
    .expect("css");
    assert_eq!(
        sheet.media_matches(Viewport::new(500.0, 400.0)),
        [true, true]
    );
    let resolved = at(&sheet, 500.0);
    assert_eq!(opacity(&resolved, "a"), Some(0.2));
    assert_eq!(opacity(&resolved, "b"), Some(0.5));
    assert_eq!(opacity(&resolved, "c"), Some(0.3));
}

const TOKENS: &str = "\
:root { --o: 0.2; }\n\
.a { opacity: var(--o); }\n\
@media (min-width: 700px) { :root { --o: 0.9; } }\n";

#[test]
fn a_block_can_change_a_variable_the_rules_outside_it_read() {
    let result = Stylesheet::parse_with_errors(TOKENS);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let sheet = result.stylesheet;
    assert_eq!(opacity(&sheet, "a"), Some(0.2));
    assert_eq!(opacity(&at(&sheet, 500.0), "a"), Some(0.2));
    let wide = at(&sheet, 800.0);
    assert_eq!(opacity(&wide, "a"), Some(0.9));
    assert_eq!(wide.get_variable("o"), Some("0.9"));
    assert_eq!(
        sheet.get_variable("o"),
        Some("0.2"),
        "the sheet is unchanged"
    );
}

#[test]
fn a_block_variable_reaches_the_rules_of_its_own_block_and_others() {
    let sheet = Stylesheet::parse(
        ":root { --o: 0.2; }\n\
         .a { opacity: var(--o); }\n\
         @media (min-width: 700px) { :root { --o: 0.9; } .b { opacity: var(--o); } }\n\
         .c { opacity: var(--o); }",
    )
    .expect("css");
    let wide = at(&sheet, 800.0);
    assert_eq!(opacity(&wide, "a"), Some(0.9), "before the block");
    assert_eq!(opacity(&wide, "b"), Some(0.9), "in the block");
    assert_eq!(opacity(&wide, "c"), Some(0.9), "after the block");
    let narrow = at(&sheet, 500.0);
    assert_eq!(opacity(&narrow, "a"), Some(0.2));
    assert_eq!(opacity(&narrow, "c"), Some(0.2));
}

#[test]
fn a_variable_a_block_adds_needs_no_variable_outside() {
    let result = Stylesheet::parse_with_errors(
        ".a { opacity: 0.1; } @media (min-width: 700px) { :root { --o: 0.9; } .a { opacity: var(--o); } }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(opacity(&at(&result.stylesheet, 800.0), "a"), Some(0.9));
    assert_eq!(opacity(&at(&result.stylesheet, 500.0), "a"), Some(0.1));
}

#[test]
fn the_later_of_two_matching_blocks_sets_the_variable() {
    let sheet = Stylesheet::parse(
        ":root { --o: 0.2; } .a { opacity: var(--o); } \
         @media (min-width: 400px) { :root { --o: 0.5; } } \
         @media (min-width: 700px) { :root { --o: 0.9; } }",
    )
    .expect("css");
    assert_eq!(opacity(&at(&sheet, 500.0), "a"), Some(0.5));
    assert_eq!(opacity(&at(&sheet, 800.0), "a"), Some(0.9));
}

#[test]
fn a_variable_in_a_nested_block_needs_both_queries() {
    let sheet = Stylesheet::parse(
        ":root { --o: 0.2; } .a { opacity: var(--o); } \
         @media (min-width: 400px) { @media (min-width: 800px) { :root { --o: 0.7; } } }",
    )
    .expect("css");
    assert_eq!(opacity(&at(&sheet, 500.0), "a"), Some(0.2));
    assert_eq!(opacity(&at(&sheet, 900.0), "a"), Some(0.7));
}

#[test]
fn a_block_variable_keeps_the_variables_the_sheet_was_parsed_with() {
    let external = HashMap::from([("theme".to_string(), "0.4".to_string())]);
    let sheet = Stylesheet::parse_with_variables(
        ":root { --o: 0.2; } .a { opacity: var(--o); } .b { opacity: var(--theme); } \
         @media (min-width: 700px) { :root { --o: 0.9; } }",
        &external,
    )
    .expect("css");
    let wide = at(&sheet, 800.0);
    assert_eq!(opacity(&wide, "a"), Some(0.9));
    assert_eq!(opacity(&wide, "b"), Some(0.4));
}

#[test]
fn merged_sheets_each_change_their_own_variables() {
    let first = Stylesheet::parse(
        ":root { --a: 0.2; } .a { opacity: var(--a); } @media (min-width: 1px) { :root { --a: 0.9; } }",
    )
    .expect("css");
    let second = Stylesheet::parse(
        ":root { --b: 0.3; } .b { opacity: var(--b); } @media (min-width: 1px) { :root { --b: 0.8; } }",
    )
    .expect("css");
    let mut merged = first;
    merged.merge(second);
    let values = |matches: &[bool]| {
        let sheet = merged.resolve_media(matches).unwrap();
        (opacity(&sheet, "a"), opacity(&sheet, "b"))
    };
    assert_eq!(values(&[true, false]), (Some(0.9), Some(0.3)));
    assert_eq!(values(&[false, true]), (Some(0.2), Some(0.8)));
    assert_eq!(values(&[true, true]), (Some(0.9), Some(0.8)));
}

#[test]
fn a_component_sheet_keeps_its_rank_when_a_variable_changes() {
    let component = Stylesheet::parse(
        ":root { --o: 0.2; } .p .q { opacity: var(--o); } @media (min-width: 700px) { :root { --o: 0.9; } }",
    )
    .expect("css")
    .into_component();
    let mut merged = component;
    merged.merge(Stylesheet::parse(".p .q { opacity: 0.1; }").expect("css"));
    let resolved = merged.resolve_media(&[true]).unwrap();
    let rank: Vec<(Option<f32>, bool)> = resolved
        .complex_rules()
        .iter()
        .map(|(_, style)| (style.opacity, style.component))
        .collect();
    assert_eq!(
        rank,
        [(Some(0.9), true), (Some(0.1), false)],
        "the component's rule has the block's variable and stays a component rule"
    );
}

#[test]
fn rules_after_a_block_still_parse() {
    let sheet = Stylesheet::parse(
        "@media (min-width: 1px) { .a { opacity: 0.5; } }\n#x { opacity: 0.4; }\n.c { opacity: 0.3; }",
    )
    .expect("css");
    assert_eq!(opacity(&sheet, "c"), Some(0.3));
    assert_eq!(sheet.get("x").and_then(|s| s.opacity), Some(0.4));
}

#[test]
fn the_blocks_that_match_follow_the_environment() {
    let sheet = Stylesheet::parse(
        ".a { opacity: 0.1; } \
         @media (hover: none) { .a { opacity: 0.2; } } \
         @media (prefers-color-scheme: dark) { .a { opacity: 0.3; } } \
         @media (min-resolution: 2dppx) { .b { opacity: 0.4; } }",
    )
    .expect("css");
    let size = Viewport::new(500.0, 400.0);
    assert_eq!(sheet.media_matches(size), [false, false, false]);
    assert_eq!(
        sheet.media_matches(size.with_environment(desktop())),
        [false, true, true]
    );
    assert_eq!(
        sheet.media_matches(size.with_environment(phone())),
        [true, false, true]
    );
}
