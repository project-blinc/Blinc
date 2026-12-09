//! `top`, `right`, `bottom`, `left` and `inset`.

use crate::element_style::{ElementStyle, SideLength};
use crate::parser::*;

fn parsed(css: &str) -> ElementStyle {
    let result = Stylesheet::parse_with_errors(css);
    assert!(
        result.errors.is_empty(),
        "diagnostics for `{css}`: {:?}",
        result.errors
    );
    result.stylesheet.get("a").expect("rule").clone()
}

#[test]
fn an_inset_takes_auto() {
    let style = parsed("#a { right: auto; bottom: 4px; }");
    assert_eq!(style.right, Some(SideLength::Auto));
    assert_eq!(style.bottom, Some(SideLength::Px(4.0)));
    assert_eq!(style.top, None);
    assert_eq!(style.left, None);
}

#[test]
fn auto_is_a_keyword_in_any_case() {
    let style = parsed("#a { top: AUTO; left: Auto; }");
    assert_eq!(style.top, Some(SideLength::Auto));
    assert_eq!(style.left, Some(SideLength::Auto));
}

#[test]
fn inset_takes_one_to_four_values_as_margin_does() {
    let px = |v| Some(SideLength::Px(v));
    let one = parsed("#a { inset: 3px; }");
    assert_eq!(
        (one.top, one.right, one.bottom, one.left),
        (px(3.0), px(3.0), px(3.0), px(3.0))
    );

    let two = parsed("#a { inset: 0 auto; }");
    assert_eq!(
        (two.top, two.right, two.bottom, two.left),
        (
            px(0.0),
            Some(SideLength::Auto),
            px(0.0),
            Some(SideLength::Auto)
        )
    );

    let three = parsed("#a { inset: 1px 2px 3px; }");
    assert_eq!(
        (three.top, three.right, three.bottom, three.left),
        (px(1.0), px(2.0), px(3.0), px(2.0))
    );

    let four = parsed("#a { inset: 1px 2px 3px 4px; }");
    assert_eq!(
        (four.top, four.right, four.bottom, four.left),
        (px(1.0), px(2.0), px(3.0), px(4.0))
    );

    let all = parsed("#a { inset: auto; }");
    for side in [all.top, all.right, all.bottom, all.left] {
        assert_eq!(side, Some(SideLength::Auto));
    }
}

#[test]
fn inset_with_five_values_is_rejected() {
    let result = Stylesheet::parse_with_errors("#a { inset: 1px 2px 3px 4px 5px; }");
    assert!(result.has_warnings());
}

#[test]
fn padding_and_gap_still_reject_auto() {
    for css in ["#a { padding-top: auto; }", "#a { gap: auto; }"] {
        assert!(Stylesheet::parse_with_errors(css).has_warnings(), "{css}");
    }
}
