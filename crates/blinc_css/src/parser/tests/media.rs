//! `@media` queries and the sheets that hold them.

use super::super::*;

fn matches(query: &str, width: f32, height: f32) -> bool {
    MediaQueryList::parse(query)
        .unwrap_or_else(|e| panic!("`{query}` did not parse: {e}"))
        .matches(Viewport::new(width, height))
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
    assert!(!matches("(hover: hover)", 100.0, 100.0));
    assert!(!matches("not (hover: hover)", 100.0, 100.0));
    assert!(!matches("(prefers-reduced-motion: reduce)", 100.0, 100.0));
    assert!(!matches("screen and (hover: hover)", 100.0, 100.0));
    // An unknown part does not hide a known one that decides the answer.
    assert!(matches("(hover: hover) or (min-width: 50px)", 100.0, 100.0));
    assert!(!matches(
        "(hover: hover) and (min-width: 500px)",
        100.0,
        100.0
    ));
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

#[test]
fn a_block_inside_a_block_or_a_layer_is_skipped_with_a_warning() {
    let nested = Stylesheet::parse_with_errors(
        "@media (min-width: 1px) { .a { opacity: 0.5; } @media (min-width: 2px) { .b { opacity: 0.6; } } }",
    );
    assert!(
        nested
            .errors
            .iter()
            .any(|e| e.message.contains("inside `@media`"))
    );

    let layered = Stylesheet::parse_with_errors(
        "@layer base { @media (min-width: 1px) { .a { opacity: 0.5; } } }",
    );
    assert!(
        layered
            .errors
            .iter()
            .any(|e| e.message.contains("inside `@layer`"))
    );
    assert!(!layered.stylesheet.has_media_queries());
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
