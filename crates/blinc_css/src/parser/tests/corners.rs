//! The corner longhands of `border-radius`.

use crate::element_style::ElementStyle;
use crate::parser::*;
use blinc_core::CornerRadius;

fn style(css: &str) -> ElementStyle {
    let result = Stylesheet::parse_with_errors(css);
    assert!(result.errors.is_empty(), "{css}: {:?}", result.errors);
    result.stylesheet.get("a").unwrap().clone()
}

#[test]
fn each_longhand_sets_its_corner() {
    let s = style(
        "#a { border-top-left-radius: 1px; border-top-right-radius: 2px;
              border-bottom-right-radius: calc(1px + 2px); border-bottom-left-radius: 50%; }",
    );
    assert_eq!(
        s.corner_radius_longhands,
        [Some(1.0), Some(2.0), Some(3.0), Some(9999.0)]
    );
    assert_eq!(s.corner_radius, None);
    assert!(s.border_top.is_none(), "no side border: {:?}", s.border_top);
    assert!(s.border_bottom.is_none());
}

#[test]
fn a_longhand_goes_over_the_shorthand_before_it_and_under_one_after_it() {
    let base = CornerRadius::uniform(0.0);
    let after = style("#a { border-radius: 4px; border-top-left-radius: 12px; }");
    assert_eq!(
        after.corner_radius_over(base),
        Some(CornerRadius::new(12.0, 4.0, 4.0, 4.0))
    );
    let before = style("#a { border-top-left-radius: 12px; border-radius: 4px; }");
    assert_eq!(
        before.corner_radius_over(base),
        Some(CornerRadius::uniform(4.0))
    );
}

#[test]
fn a_merge_keeps_the_corners_a_later_style_does_not_declare() {
    let base = CornerRadius::uniform(2.0);
    let rule = style("#a { border-top-left-radius: 12px; }");
    // A longhand alone leaves the other corners as they were.
    assert_eq!(
        rule.corner_radius_over(base),
        Some(CornerRadius::new(12.0, 2.0, 2.0, 2.0))
    );
    let round = style("#a { border-radius: 4px; }");
    assert_eq!(
        round.merge(&rule).corner_radius_over(base),
        Some(CornerRadius::new(12.0, 4.0, 4.0, 4.0))
    );
    let corner = style("#a { border-bottom-left-radius: 7px; }");
    assert_eq!(
        rule.merge(&corner).corner_radius_over(base),
        Some(CornerRadius::new(12.0, 2.0, 2.0, 7.0))
    );
    assert_eq!(
        rule.merge(&round).corner_radius_over(base),
        Some(CornerRadius::uniform(4.0))
    );
    assert_eq!(ElementStyle::default().corner_radius_over(base), None);
    let square = style("#a { border-radius: 4px; border-bottom-left-radius: 0; }");
    assert_eq!(
        square.corner_radius_over(base),
        Some(CornerRadius::new(4.0, 4.0, 4.0, 0.0))
    );
}

#[test]
fn a_value_a_corner_cannot_take_is_reported() {
    for value in ["4px 8px", "-4px", "round"] {
        let css = format!("#a {{ border-top-left-radius: {value}; }}");
        let result = Stylesheet::parse_with_errors(&css);
        assert_eq!(result.errors.len(), 1, "{value}: {:?}", result.errors);
    }
}
