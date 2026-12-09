//! Lengths, viewport units, and `calc()` values.

use crate::parser::*;
use crate::units::Length;

#[test]
fn test_parse_css_length_px() {
    let len = parse_css_length("16px").unwrap();
    assert!(matches!(len, Length::Px(v) if (v - 16.0).abs() < 0.01));
    assert_eq!(len.to_px(), 16.0);
}

#[test]
fn test_parse_css_length_sp() {
    // sp = spacing units (4px grid)
    let len = parse_css_length("4sp").unwrap();
    assert!(matches!(len, Length::Sp(v) if (v - 4.0).abs() < 0.01));
    assert_eq!(len.to_px(), 16.0); // 4 * 4 = 16px
}

#[test]
fn test_parse_css_length_pct() {
    let len = parse_css_length("50%").unwrap();
    assert!(matches!(len, Length::Pct(v) if (v - 50.0).abs() < 0.01));
    // Percentage doesn't convert to pixels without context
    assert_eq!(len.to_px(), 0.0);
}

#[test]
fn test_parse_css_length_unitless() {
    // Unitless treated as pixels for backwards compatibility
    let len = parse_css_length("24").unwrap();
    assert!(matches!(len, Length::Px(v) if (v - 24.0).abs() < 0.01));
    assert_eq!(len.to_px(), 24.0);
}

#[test]
fn test_border_radius_with_sp() {
    let css = "#card { border-radius: 2sp; }"; // 2 * 4 = 8px
    let result = Stylesheet::parse_with_errors(css);

    let style = result.stylesheet.get("card").unwrap();
    if let Some(radius) = &style.corner_radius {
        // 2sp = 8px
        assert_eq!(radius.top_left, 8.0);
    } else {
        panic!("Expected corner radius to be parsed");
    }
}

#[test]
fn test_shadow_with_sp() {
    let css = "#card { box-shadow: 1sp 2sp 4sp rgba(0,0,0,0.3); }";
    let result = Stylesheet::parse_with_errors(css);

    let style = result.stylesheet.get("card").unwrap();
    if let Some(shadow) = style.shadow.first() {
        // 1sp = 4px, 2sp = 8px, 4sp = 16px
        assert_eq!(shadow.offset_x, 4.0);
        assert_eq!(shadow.offset_y, 8.0);
        assert_eq!(shadow.blur, 16.0);
    } else {
        panic!("Expected shadow to be parsed");
    }
}

#[test]
fn test_transform_with_sp() {
    use blinc_core::Transform;

    let css = "#card { transform: translate(4sp, 2sp); }";
    let result = Stylesheet::parse_with_errors(css);

    let style = result.stylesheet.get("card").unwrap();
    if let Some(Transform::Affine2D(affine)) = &style.transform {
        // 4sp = 16px, 2sp = 8px
        // elements[4] = tx, elements[5] = ty
        assert!((affine.elements[4] - 16.0).abs() < 0.01);
        assert!((affine.elements[5] - 8.0).abs() < 0.01);
    } else {
        panic!("Expected Affine2D transform to be parsed");
    }
}

#[test]
fn test_translatex_with_sp() {
    use blinc_core::Transform;

    let css = "#card { transform: translateX(4sp); }";
    let result = Stylesheet::parse_with_errors(css);

    let style = result.stylesheet.get("card").unwrap();
    if let Some(Transform::Affine2D(affine)) = &style.transform {
        assert!((affine.elements[4] - 16.0).abs() < 0.01); // 4sp = 16px
        assert!((affine.elements[5] - 0.0).abs() < 0.01);
    } else {
        panic!("Expected Affine2D transform to be parsed");
    }
}

#[test]
fn test_translatey_with_sp() {
    use blinc_core::Transform;

    let css = "#card { transform: translateY(2sp); }";
    let result = Stylesheet::parse_with_errors(css);

    let style = result.stylesheet.get("card").unwrap();
    if let Some(Transform::Affine2D(affine)) = &style.transform {
        assert!((affine.elements[4] - 0.0).abs() < 0.01);
        assert!((affine.elements[5] - 8.0).abs() < 0.01); // 2sp = 8px
    } else {
        panic!("Expected Affine2D transform to be parsed");
    }
}

// =========================================================================
// Comma-Separated Selector Tests
// =========================================================================

#[test]
fn test_calc_in_width() {
    let css = "#a { width: calc(100 - 20); }";
    let result = Stylesheet::parse_with_errors(css);
    let style = result.stylesheet.get("a").unwrap();
    assert_eq!(
        style.width,
        Some(crate::element_style::StyleDimension::Length(80.0))
    );
}

#[test]
fn test_calc_in_padding() {
    let css = "#a { padding: calc(8 * 2); }";
    let result = Stylesheet::parse_with_errors(css);
    let style = result.stylesheet.get("a").unwrap();
    assert_eq!(
        style.padding,
        Some(crate::element_style::SpacingRect::uniform(16.0))
    );
}

#[test]
fn test_calc_in_border_width() {
    let css = "#a { border-width: calc(1 + 1); }";
    let result = Stylesheet::parse_with_errors(css);
    let style = result.stylesheet.get("a").unwrap();
    assert_eq!(style.border_width, Some(2.0));
}

#[test]
fn test_calc_in_gap() {
    let css = "#a { gap: calc(4 * 3); }";
    let result = Stylesheet::parse_with_errors(css);
    let style = result.stylesheet.get("a").unwrap();
    assert_eq!(style.gap, Some(crate::element_style::SideLength::Px(12.0)));
}

#[test]
fn word_spacing_takes_normal_a_length_or_an_em() {
    let css = "#a { word-spacing: 4px } #b { word-spacing: normal }
               #c { font-size: 20px; word-spacing: 0.5em } #d { word-spacing: wide }";
    let result = Stylesheet::parse_with_errors(css);
    let spacing = |id: &str| result.stylesheet.get(id).and_then(|s| s.word_spacing);
    assert_eq!(spacing("a"), Some(4.0));
    assert_eq!(spacing("b"), Some(0.0));
    assert_eq!(spacing("c"), Some(10.0));
    assert_eq!(spacing("d"), None);
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
}

#[test]
fn a_calc_with_spaces_is_one_value_in_a_padding_shorthand() {
    use crate::element_style::SpacingRect;

    let css = "#a { padding: 0 calc(4px * 4); }
               #b { padding: calc(2px * 4) 1px; }
               #c { padding: calc(1px + 1px) calc(2px * 2) calc(3px * 1) calc(1px + 3px); }
               #d { padding: 1px calc(2px * 3) 5px; }";
    let result = Stylesheet::parse_with_errors(css);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let padding = |id: &str| result.stylesheet.get(id).and_then(|s| s.padding);
    assert_eq!(padding("a"), Some(SpacingRect::new(0.0, 16.0, 0.0, 16.0)));
    assert_eq!(padding("b"), Some(SpacingRect::new(8.0, 1.0, 8.0, 1.0)));
    assert_eq!(padding("c"), Some(SpacingRect::new(2.0, 4.0, 3.0, 4.0)));
    assert_eq!(padding("d"), Some(SpacingRect::new(1.0, 6.0, 5.0, 6.0)));
}

#[test]
fn a_calc_with_spaces_is_one_value_in_a_margin_shorthand() {
    use crate::element_style::SpacingRect;

    let css = "#a { margin: 0 calc(4px * 4); }
               #b { margin: auto calc(2px * 2); }
               #c { margin: calc(1px + 1px) auto calc(3px * 1) 1px; }";
    let result = Stylesheet::parse_with_errors(css);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let style = |id: &str| result.stylesheet.get(id).unwrap();
    assert_eq!(
        style("a").margin,
        Some(SpacingRect::new(0.0, 16.0, 0.0, 16.0))
    );
    assert_eq!(
        style("b").margin,
        Some(SpacingRect::new(0.0, 4.0, 0.0, 4.0))
    );
    assert_eq!(style("b").margin_auto, [true, false, true, false]);
    assert_eq!(
        style("c").margin,
        Some(SpacingRect::new(2.0, 0.0, 3.0, 1.0))
    );
    assert_eq!(style("c").margin_auto, [false, true, false, false]);
}

#[test]
fn a_spacing_shorthand_with_a_bad_calc_or_too_many_values_is_dropped() {
    let css = "#a { padding: 0 calc(4px *); }
               #b { padding: 1px 2px 3px 4px 5px; }
               #c { margin: 0 calc(4px * 4) 1px 2px 3px; }";
    let result = Stylesheet::parse_with_errors(css);
    for id in ["a", "b", "c"] {
        let style = result.stylesheet.get(id);
        assert!(
            style.is_none_or(|s| s.padding.is_none() && s.margin.is_none()),
            "#{id} was applied"
        );
    }
    assert_eq!(result.errors.len(), 3, "{:?}", result.errors);
}

fn width_of(css: &str) -> Option<crate::element_style::StyleDimension> {
    Stylesheet::parse_with_errors(css)
        .stylesheet
        .get("a")
        .and_then(|s| s.width)
}

#[test]
fn a_calc_with_a_percentage_is_a_share_of_the_parent_plus_a_length() {
    use crate::element_style::{PercentCalc, StyleDimension::Calc};

    let calc = |percent, px| Some(Calc(PercentCalc::linear(percent, px)));
    assert_eq!(
        width_of("#a { width: calc(100% - 40px); }"),
        calc(1.0, -40.0)
    );
    assert_eq!(
        width_of("#a { width: calc(50% / 2 + 10px); }"),
        calc(0.25, 10.0)
    );
    assert_eq!(
        width_of("#a { width: calc(2 * (50% - 10px)); }"),
        calc(1.0, -20.0)
    );
    assert_eq!(
        width_of("#a { width: calc(-(25% + 4px)); }"),
        calc(-0.25, -4.0)
    );
    assert_eq!(
        width_of("#a { width: calc((100% + 20px) / 2); }"),
        calc(0.5, 10.0)
    );
    assert_eq!(
        width_of("#a { width: calc(100% / 3); }"),
        calc(1.0 / 3.0, 0.0)
    );
}

#[test]
fn a_calc_whose_percentage_cancels_is_a_length() {
    use crate::element_style::StyleDimension::Length;

    assert_eq!(
        width_of("#a { width: calc(50% - 50% + 8px); }"),
        Some(Length(8.0))
    );
}

#[test]
fn min_max_height_and_flex_basis_take_a_percentage_calc() {
    use crate::element_style::{PercentCalc, StyleDimension::Calc};

    let sheet = Stylesheet::parse(
        "#a { height: calc(100% - 8px); min-width: calc(50% - 4px);
             max-width: calc(100% - 16px); flex-basis: calc(25% + 2px); }",
    )
    .unwrap();
    let a = sheet.get("a").unwrap();
    let calc = |percent, px| Some(Calc(PercentCalc::linear(percent, px)));
    assert_eq!(a.height, calc(1.0, -8.0));
    assert_eq!(a.min_width, calc(0.5, -4.0));
    assert_eq!(a.max_width, calc(1.0, -16.0));
    assert_eq!(a.flex_basis, calc(0.25, 2.0));
}

#[test]
fn a_percentage_that_css_does_not_allow_is_an_error() {
    for value in [
        "calc(50% * 50%)",
        "calc(100px / 50%)",
        "calc(min(50% * 50%, 300px))",
        "calc(max(10px, 100px / 50%))",
        "calc(mix(0, 1, 50%) * 100px)",
        "calc(smoothstep(0%, 100%, 50%) * 100px)",
        "calc(1px + 50% * 50%)",
        "calc(1px - 50% * 50%)",
        "calc(-(50% * 50%))",
        "calc(2 * (50% * 50%))",
        "calc((50% * 50%) / 2)",
        "calc(clamp(1px, 50% * 50%, 9px))",
        "calc(max(1px, 50% * 50%))",
        "calc(min(1px, 2px / 50%))",
    ] {
        let result = Stylesheet::parse_with_errors(&format!("#a {{ width: {value}; }}"));
        assert_eq!(
            result.stylesheet.get("a").and_then(|s| s.width),
            None,
            "{value}"
        );
        assert_eq!(result.errors.len(), 1, "{value}: {:?}", result.errors);
    }
}

#[test]
fn padding_margin_gap_and_insets_take_a_percentage_or_a_calc_with_one() {
    use crate::element_style::{PercentCalc, SideLength, SideLength::Px, SpacingRect};

    let share = SideLength::percent;
    let calc = |percent, px| SideLength::Calc(PercentCalc::linear(percent, px));
    let css = "#a { padding: 10%; }
               #b { margin: 0 5%; }
               #c { gap: 2%; }
               #d { row-gap: calc(10% - 4px); column-gap: 3px; }
               #e { top: 50%; left: calc(100% - 8px); right: 4px; bottom: 25%; }
               #f { inset: 10%; }
               #g { padding-left: 5%; margin-top: calc(50% + 2px); }
               #h { padding: 0 calc(50% - 4px); }
               #i { margin: auto 10%; }";
    let result = Stylesheet::parse_with_errors(css);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let style = |id: &str| result.stylesheet.get(id).unwrap();

    assert_eq!(
        style("a").padding,
        Some(SpacingRect::of(
            share(0.1),
            share(0.1),
            share(0.1),
            share(0.1)
        ))
    );
    assert_eq!(
        style("b").margin,
        Some(SpacingRect::of(Px(0.0), share(0.05), Px(0.0), share(0.05)))
    );
    assert_eq!(style("c").gap, Some(share(0.02)));
    assert_eq!(style("d").row_gap, Some(calc(0.1, -4.0)));
    assert_eq!(style("d").column_gap, Some(Px(3.0)));
    let e = style("e");
    assert_eq!(
        (e.top, e.left, e.right, e.bottom),
        (
            Some(share(0.5)),
            Some(calc(1.0, -8.0)),
            Some(Px(4.0)),
            Some(share(0.25))
        )
    );
    let f = style("f");
    assert_eq!([f.top, f.right, f.bottom, f.left], [Some(share(0.1)); 4]);
    let g = style("g");
    assert_eq!(g.padding.unwrap().left, Some(share(0.05)));
    assert_eq!(g.margin.unwrap().top, Some(calc(0.5, 2.0)));
    assert_eq!(
        style("h").padding,
        Some(SpacingRect::of(
            Px(0.0),
            calc(0.5, -4.0),
            Px(0.0),
            calc(0.5, -4.0)
        ))
    );
    assert_eq!(style("i").margin.unwrap().right, Some(share(0.1)));
    assert_eq!(style("i").margin_auto, [true, false, true, false]);
}

#[test]
fn a_percentage_that_has_no_parent_size_or_has_no_valid_form_is_still_an_error() {
    let css = "#a { border-width: calc(10% + 1px); }
               #b { padding: calc(mix(0, 8, 10%) * 1px); }
               #c { top: calc(50% * 50%); }
               #d { gap: auto; }
               #e { padding: auto; }";
    let result = Stylesheet::parse_with_errors(css);
    for id in ["a", "b", "c", "d", "e"] {
        let style = result.stylesheet.get(id);
        assert!(
            style.is_none_or(|s| s.padding.is_none()
                && s.gap.is_none()
                && s.top.is_none()
                && s.border_width.is_none()),
            "#{id} was applied"
        );
    }
    assert_eq!(result.errors.len(), 5, "{:?}", result.errors);
}

/// The window that `width_at` and the other helpers lay out in.
const WINDOW: (f32, f32) = (1000.0, 800.0);

/// The length of a width at a parent size in a window, or `None` when it is not one.
fn width_in(css: &str, basis: f32, window: (f32, f32)) -> Option<f32> {
    use crate::element_style::StyleDimension;

    match width_of(css)? {
        StyleDimension::Calc(c) => Some(c.resolve(basis, window)),
        StyleDimension::Length(px) => Some(px),
        StyleDimension::Percent(share) => Some(share * basis),
        StyleDimension::Auto => None,
    }
}

/// The length of a width at a parent size, in the window `WINDOW`.
fn width_at(css: &str, basis: f32) -> Option<f32> {
    width_in(css, basis, WINDOW)
}

#[test]
fn min_max_and_clamp_with_a_percentage_wait_for_the_parent_size() {
    let min = "#a { width: min(50%, 300px); }";
    assert_eq!(width_at(min, 400.0), Some(200.0));
    assert_eq!(width_at(min, 1000.0), Some(300.0));

    let max = "#a { width: max(100px, 10%); }";
    assert_eq!(width_at(max, 500.0), Some(100.0));
    assert_eq!(width_at(max, 2000.0), Some(200.0));

    let clamp = "#a { width: clamp(200px, 50%, 600px); }";
    assert_eq!(width_at(clamp, 100.0), Some(200.0));
    assert_eq!(width_at(clamp, 800.0), Some(400.0));
    assert_eq!(width_at(clamp, 2000.0), Some(600.0));
}

#[test]
fn min_and_max_take_a_list_of_values_with_or_without_a_percentage() {
    assert_eq!(
        width_at("#a { width: min(10px, 20px, 30px); }", 0.0),
        Some(10.0)
    );
    assert_eq!(
        width_at("#a { width: max(10px, 20px, 30px); }", 0.0),
        Some(30.0)
    );
    assert_eq!(width_at("#a { width: max(5px); }", 0.0), Some(5.0));

    let min = "#a { width: min(50%, 300px, 80%); }";
    assert_eq!(width_at(min, 400.0), Some(200.0));
    assert_eq!(width_at(min, 1000.0), Some(300.0));

    let max = "#a { width: max(100px, 10%, 5%); }";
    assert_eq!(width_at(max, 500.0), Some(100.0));
    assert_eq!(width_at(max, 2000.0), Some(200.0));

    for css in [
        "#a { width: min(); }",
        "#a { width: max(10px,); }",
        "#a { width: min(10px, 50% * 50%, 5px); }",
    ] {
        assert_eq!(width_of(css), None, "{css}");
    }
}

#[test]
fn a_function_inside_a_calc_and_a_calc_inside_a_function_take_a_percentage() {
    assert_eq!(
        width_at("#a { width: calc(min(50%, 300px) - 8px); }", 1000.0),
        Some(292.0)
    );
    assert_eq!(
        width_at("#a { width: calc(min(50%, 300px)); }", 400.0),
        Some(200.0)
    );
    assert_eq!(
        width_at("#a { width: max(8px, calc(2% + 1px)); }", 1000.0),
        Some(21.0)
    );
    assert_eq!(
        width_at("#a { width: min(50% * 2, 10px + 4%); }", 100.0),
        Some(14.0)
    );
    assert_eq!(
        width_at("#a { width: clamp(1rem, 10%, 2rem); }", 1000.0),
        Some(32.0)
    );
}

#[test]
fn clamp_with_its_bounds_the_wrong_way_round_takes_the_lower_bound() {
    let clamp = "#a { width: clamp(300px, 50%, 200px); }";
    assert_eq!(width_at(clamp, 1000.0), Some(300.0));
    assert_eq!(
        width_at("#a { width: clamp(300px, 100px, 200px); }", 0.0),
        Some(300.0)
    );
}

#[test]
fn a_math_function_with_no_percentage_is_a_length() {
    use crate::element_style::StyleDimension::Length;

    assert_eq!(
        width_of("#a { width: min(100px, 50px); }"),
        Some(Length(50.0))
    );
    assert_eq!(
        width_of("#a { width: clamp(10px, 500px, 90px); }"),
        Some(Length(90.0))
    );
    assert_eq!(
        Stylesheet::parse("#a { font-size: min(2em, 24px); }")
            .unwrap()
            .get("a")
            .and_then(|s| s.font_size),
        Some(24.0)
    );
    let sheet =
        Stylesheet::parse("#a { font-size: calc(1rem + 2px); line-height: max(10px, 4px); }")
            .unwrap();
    let a = sheet.get("a").unwrap();
    assert_eq!(a.font_size, Some(18.0));
    assert_eq!(a.line_height, Some(10.0));
    let sheet =
        Stylesheet::parse("#a { font-size: max(14px, 1rem); stroke-width: min(3px, 2px); }")
            .unwrap();
    let a = sheet.get("a").unwrap();
    assert_eq!(a.font_size, Some(16.0));
    assert_eq!(a.stroke_width, Some(2.0));
}

#[test]
fn padding_margin_gap_and_insets_take_min_max_and_clamp_with_a_percentage() {
    use crate::element_style::SideLength;

    let sheet = Stylesheet::parse(
        "#a { padding: max(8px, 2%); margin: 0 min(10%, 40px);
             gap: clamp(4px, 1%, 12px); top: max(2px, 5%); }",
    )
    .unwrap();
    let a = sheet.get("a").unwrap();
    let at = |side: Option<SideLength>, basis| match side {
        Some(SideLength::Calc(c)) => Some(c.resolve(basis, WINDOW)),
        Some(SideLength::Px(px)) => Some(px),
        Some(SideLength::Auto) | None => None,
    };
    let padding = a.padding.unwrap();
    assert_eq!(at(padding.top, 100.0), Some(8.0));
    assert_eq!(at(padding.left, 1000.0), Some(20.0));
    let margin = a.margin.unwrap();
    assert_eq!(at(margin.top, 1000.0), Some(0.0));
    assert_eq!(at(margin.right, 1000.0), Some(40.0));
    assert_eq!(at(margin.right, 200.0), Some(20.0));
    assert_eq!(at(a.gap, 1000.0), Some(10.0));
    assert_eq!(at(a.top, 1000.0), Some(50.0));
}

#[test]
fn equal_expressions_are_one_value_and_different_ones_are_not() {
    let a = width_of("#a { width: min(50%, 300px); }");
    assert_eq!(
        a,
        width_of(
            "#b { width: min(50%, 300px); }"
                .replace("#b", "#a")
                .as_str()
        )
    );
    assert_eq!(a, width_of("#a { width: calc(min(50%, 300px)); }"));
    assert_ne!(a, width_of("#a { width: min(50%, 301px); }"));
    assert_ne!(a, width_of("#a { width: max(50%, 300px); }"));
}

#[test]
fn a_math_function_with_env_and_a_percentage_is_still_an_error() {
    let result = Stylesheet::parse_with_errors("#a { width: min(50%, env(pointer-x)); }");
    assert_eq!(result.stylesheet.get("a").and_then(|s| s.width), None);
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
}

#[test]
fn a_math_function_is_a_value_wherever_a_calc_is() {
    let sheet = Stylesheet::parse(
        "#a { border-radius: min(8px, 4px); border-width: max(2px, 1px);
             letter-spacing: clamp(1px, 3px, 2px); }",
    )
    .unwrap();
    let a = sheet.get("a").unwrap();
    assert_eq!(a.corner_radius.map(|r| r.top_left), Some(4.0));
    assert_eq!(a.border_width, Some(2.0));
    assert_eq!(a.letter_spacing, Some(2.0));
}

#[test]
fn a_percentage_in_a_math_function_is_an_error_where_a_length_has_no_parent_size() {
    let result = Stylesheet::parse_with_errors("#a { border-width: min(10%, 2px); }");
    assert_eq!(
        result.stylesheet.get("a").and_then(|s| s.border_width),
        None
    );
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
}

#[test]
fn a_viewport_length_in_a_size_waits_for_the_window_the_page_is_laid_out_in() {
    // No window exists when the sheet is parsed, and the sheet still parses.
    let window = super::with_viewport(0.0, 0.0);

    let css = |value: &str| format!("#a {{ width: {value}; }}");
    let at = |value: &str, basis, window| width_in(&css(value), basis, window);

    assert_eq!(at("calc(100vw - 300px)", 0.0, (1000.0, 800.0)), Some(700.0));
    assert_eq!(at("calc(100vw - 300px)", 0.0, (500.0, 800.0)), Some(200.0));
    assert_eq!(at("50vw", 0.0, (1000.0, 800.0)), Some(500.0));
    assert_eq!(at("25vh", 0.0, (1000.0, 800.0)), Some(200.0));
    assert_eq!(at("25vh", 0.0, (1000.0, 400.0)), Some(100.0));
    assert_eq!(at("min(10px, 5vw)", 0.0, (1000.0, 800.0)), Some(10.0));
    assert_eq!(at("min(10px, 5vw)", 0.0, (100.0, 800.0)), Some(5.0));
    assert_eq!(
        at("clamp(100px, 50vh, 600px)", 0.0, (1000.0, 1200.0)),
        Some(600.0)
    );
    assert_eq!(
        at("clamp(100px, 50vh, 600px)", 0.0, (1000.0, 100.0)),
        Some(100.0)
    );

    // With a percentage, the parent size and the window size both come from layout.
    assert_eq!(at("min(50%, 10vw)", 400.0, (1000.0, 800.0)), Some(100.0));
    assert_eq!(at("min(50%, 10vw)", 100.0, (1000.0, 800.0)), Some(50.0));
    assert_eq!(at("min(50%, 10vw)", 400.0, (500.0, 800.0)), Some(50.0));
    assert_eq!(at("calc(100% - 10vh)", 500.0, (1000.0, 800.0)), Some(420.0));

    // A window that exists at parse time changes nothing: the value follows the layout window.
    window.set(1000.0, 800.0);
    assert_eq!(at("50vw", 0.0, (500.0, 800.0)), Some(250.0));

    // `dvh` and `svw` are not units here, as before.
    assert_eq!(width_of(&css("10dvh")), None);
    assert_eq!(width_of(&css("10svw")), None);
}

#[test]
fn a_viewport_length_in_spacing_follows_the_window_too() {
    use crate::element_style::SideLength;

    let _window = super::with_viewport(0.0, 0.0);
    let sheet = Stylesheet::parse(
        "#a { padding: 5vw; margin: 0 calc(2vw + 4px); gap: max(8px, 1vh); top: 10vh; }",
    )
    .unwrap();
    let a = sheet.get("a").unwrap();
    let at = |side: Option<SideLength>, window| match side {
        Some(SideLength::Calc(c)) => Some(c.resolve(0.0, window)),
        Some(SideLength::Px(px)) => Some(px),
        Some(SideLength::Auto) | None => None,
    };
    let (wide, narrow) = ((1000.0, 800.0), (500.0, 400.0));
    let padding = a.padding.unwrap();
    assert_eq!(at(padding.left, wide), Some(50.0));
    assert_eq!(at(padding.left, narrow), Some(25.0));
    let margin = a.margin.unwrap();
    assert_eq!(at(margin.top, wide), Some(0.0));
    assert_eq!(at(margin.right, wide), Some(24.0));
    assert_eq!(at(margin.right, narrow), Some(14.0));
    assert_eq!(at(a.gap, wide), Some(8.0));
    assert_eq!(at(a.top, wide), Some(80.0));
    assert_eq!(at(a.top, narrow), Some(40.0));
}

#[test]
fn a_viewport_length_elsewhere_is_fixed_at_parse_time_and_needs_the_window() {
    let window = super::with_viewport(0.0, 0.0);

    assert_eq!(parse_css_px("calc(100vw - 300px)"), None);
    assert_eq!(parse_css_px("max(10px, 5vh)"), None);
    assert_eq!(parse_length_value("max(10px, 5vh)"), None);
    assert!(matches!(
        try_parse_calc("calc(2vw)"),
        CalcParseResult::NotCalc
    ));

    // A value with no viewport unit does not wait for a window.
    assert_eq!(parse_css_px("calc(100px - 40px)"), Some(60.0));

    // Other properties read the window when the sheet is parsed.
    let sheet = Stylesheet::parse_with_errors("#a { font-size: calc(2vw); border-width: 1vh; }");
    assert_eq!(sheet.errors.len(), 2, "{:?}", sheet.errors);
    assert_eq!(sheet.stylesheet.get("a").and_then(|s| s.font_size), None);

    window.set(1000.0, 800.0);
    let sheet = Stylesheet::parse_with_errors("#a { font-size: calc(2vw); border-width: 1vh; }");
    assert!(sheet.errors.is_empty(), "{:?}", sheet.errors);
    let a = sheet.stylesheet.get("a").unwrap();
    assert_eq!(a.font_size, Some(20.0));
    assert_eq!(a.border_width, Some(8.0));
    assert_eq!(parse_css_px("calc(50vh - 20px)"), Some(380.0));
    assert_eq!(parse_css_px("max(10px, 5vh)"), Some(40.0));
    assert_eq!(parse_length_value("max(10px, 5vh)"), Some(40.0));
    assert!(matches!(
        try_parse_calc("calc(2vw)"),
        CalcParseResult::Static(v) if v == 20.0
    ));
}

#[test]
fn a_bare_viewport_length_in_a_text_or_corner_property_is_fixed_when_the_sheet_is_read() {
    let css = "#a { font-size: 2vw; line-height: 1vh; letter-spacing: 1vw; word-spacing: 0.5vh; \
               border-radius: 2vw; stroke-width: 1vh; text-decoration-thickness: 0.5vh; }\
               #b { border-radius: 1vw 2vh; border-top-left-radius: 3vw; box-shadow: 1vw 2vh 4px black; }";

    let window = super::with_viewport(1000.0, 800.0);
    let sheet = Stylesheet::parse_with_errors(css);
    assert!(sheet.errors.is_empty(), "{:?}", sheet.errors);
    let a = sheet.stylesheet.get("a").unwrap();
    assert_eq!(a.font_size, Some(20.0));
    assert_eq!(a.line_height, Some(8.0));
    assert_eq!(a.letter_spacing, Some(10.0));
    assert_eq!(a.word_spacing, Some(4.0));
    assert_eq!(a.corner_radius.map(|r| r.top_left), Some(20.0));
    assert_eq!(a.stroke_width, Some(8.0));
    assert_eq!(a.text_decoration_thickness, Some(4.0));
    let b = sheet.stylesheet.get("b").unwrap();
    let radius = b.corner_radius.unwrap();
    assert_eq!((radius.top_left, radius.top_right), (10.0, 16.0));
    assert_eq!(b.corner_radius_longhands[0], Some(30.0));
    assert_eq!((b.shadow[0].offset_x, b.shadow[0].offset_y), (10.0, 16.0));

    // With no window, each declaration is an error and sets nothing.
    window.set(0.0, 0.0);
    let sheet = Stylesheet::parse_with_errors(css);
    assert_eq!(sheet.errors.len(), 10, "{:?}", sheet.errors);
    let a = sheet.stylesheet.get("a").and_then(|a| a.font_size);
    assert_eq!(a, None);

    // The units are `vw` and `vh`, and the number must parse.
    assert_eq!(parse_css_length("2vw"), None);
    assert_eq!(parse_css_length("2vmin"), None);
    assert_eq!(parse_css_length("vw"), None);
    window.set(1000.0, 800.0);
    assert!(matches!(parse_css_length(" 2vw "), Some(Length::Px(v)) if v == 20.0));
    assert_eq!(parse_css_length("2vmin"), None);
    assert_eq!(parse_css_length("vw"), None);
}
