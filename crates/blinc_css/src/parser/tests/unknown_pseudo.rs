//! A pseudo-class that the parser does not know makes the selector invalid, so the rule is
//! skipped, as CSS drops it.

use crate::parser::*;

fn rule_count(sheet: &Stylesheet) -> usize {
    sheet.len() + sheet.complex_rules().len()
}

#[test]
fn a_rule_with_an_unknown_pseudo_class_is_skipped_with_a_warning() {
    for selector in [
        ".x:focus-within",
        "input.x:user-invalid",
        ".x:hover:bogus",
        ".x:lang(en)",
        ".x:bogus > .y",
        ".y .x:bogus",
        ".x:not(:bogus)",
        "#x:bogus",
    ] {
        let result = Stylesheet::parse_with_errors(&format!("{selector} {{ opacity: 0.5; }}"));
        assert_eq!(rule_count(&result.stylesheet), 0, "`{selector}` was kept");
        assert!(result.has_warnings(), "`{selector}` gave no warning");
    }
}

#[test]
fn one_unknown_pseudo_class_skips_the_whole_selector_list() {
    for css in [
        ".a, .b:bogus { opacity: 0.5; }",
        ".a:bogus, .b { opacity: 0.5; }",
    ] {
        let result = Stylesheet::parse_with_errors(css);
        assert_eq!(rule_count(&result.stylesheet), 0, "`{css}` was kept");
    }
}

#[test]
fn the_rules_around_a_skipped_rule_still_parse() {
    let result = Stylesheet::parse_with_errors(
        ".a { opacity: 0.1; } .b:bogus(.x) { opacity: 0.2; } .c:hover { opacity: 0.3; } \
         .d:focus-within { opacity: 0.4; } .e:checked { opacity: 0.5; }",
    );
    assert_eq!(rule_count(&result.stylesheet), 3);
}

#[test]
fn the_pseudo_classes_that_are_known_still_parse() {
    for selector in [
        ".x:hover",
        ".x:active",
        ".x:focus",
        ".x:focus-visible",
        ".x:disabled",
        ".x:checked",
        ".x:indeterminate",
        ".x:first-child",
        ".x:last-child",
        ".x:only-child",
        ".x:empty",
        ".x:nth-child(2)",
        ".x:first-of-type",
        ".x:not(.y)",
        ".x:is(.y, .z)",
        ".x:where(.y)",
        ".x:has(.y)",
    ] {
        let result = Stylesheet::parse_with_errors(&format!("{selector} {{ opacity: 0.5; }}"));
        assert!(
            result.errors.is_empty(),
            "`{selector}`: {:?}",
            result.errors
        );
        assert_eq!(rule_count(&result.stylesheet), 1, "`{selector}`");
    }
}
