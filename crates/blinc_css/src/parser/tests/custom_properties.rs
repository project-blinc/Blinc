//! Custom properties that a rule sets on the elements it matches, and the rules that read them.

use std::collections::HashMap;

use crate::element_style::{ElementStyle, StyleDimension};
use crate::parser::*;

fn rule(css: &str) -> (Stylesheet, ElementStyle) {
    let result = Stylesheet::parse_with_errors(css);
    assert!(result.errors.is_empty(), "{css}: {:?}", result.errors);
    let style = result.stylesheet.complex_rules()[0].1.clone();
    (result.stylesheet, style)
}

fn width(style: &ElementStyle) -> Option<f32> {
    match style.width? {
        StyleDimension::Length(px) => Some(px),
        other => panic!("not a length: {other:?}"),
    }
}

/// The scope of an element that the rules in `css` that set custom properties match, under
/// `parent`, in the order written.
fn scope_of(css: &str, parent: &CustomScope, globals: &HashMap<String, String>) -> CustomScope {
    let sheet = Stylesheet::parse_with_errors(css).stylesheet;
    let styles: Vec<&ElementStyle> = sheet.complex_rules().iter().map(|(_, s)| s).collect();
    CustomScope::inside(parent, styles, globals)
}

#[test]
fn a_rule_sets_a_custom_property_without_a_warning() {
    let (_, style) = rule(".sw { --thumb: 14px; --travel: 20px; width: 10px; }");
    assert_eq!(
        style.custom_properties(),
        [
            ("thumb".to_string(), "14px".to_string()),
            ("travel".to_string(), "20px".to_string())
        ]
    );
    assert_eq!(width(&style), Some(10.0));
}

#[test]
fn a_rule_that_sets_none_holds_none() {
    let (_, style) = rule(".sw { width: 10px; }");
    assert!(style.custom_properties().is_empty());
    assert!(!style.reads_custom_properties());
}

#[test]
fn a_rule_that_reads_var_keeps_its_declarations_as_written() {
    let (_, style) = rule(".t { width: var(--thumb, 18px); height: 5px; }");
    // The fallback applies where no rule sets the custom property.
    assert_eq!(width(&style), Some(18.0));
    assert!(style.reads_custom_properties());
}

#[test]
fn a_rule_that_reads_a_root_variable_is_deferred_too() {
    let (sheet, style) = rule(":root { --gap: 4px; } .t { width: var(--gap); }");
    assert_eq!(width(&style), Some(4.0));
    assert!(style.reads_custom_properties());
    // An element can set the variable again, so the rule is read again for it.
    let scope = scope_of(".a { --gap: 9px; }", &CustomScope::new(), sheet.variables());
    let read = sheet.style_in_scope(&style, &scope).expect("read again");
    assert_eq!(width(&read), Some(9.0));
}

#[test]
fn a_scope_holds_what_an_element_and_its_ancestors_set() {
    let globals = HashMap::new();
    let outer = scope_of(".a { --x: 1px; --y: 2px; }", &CustomScope::new(), &globals);
    assert_eq!(outer.get("x"), Some("1px"));
    let inner = scope_of(".b { --y: 5px; --z: 6px; }", &outer, &globals);
    assert_eq!(inner.get("x"), Some("1px"), "inherited");
    assert_eq!(inner.get("y"), Some("5px"), "the nearer value wins");
    assert_eq!(inner.get("z"), Some("6px"));
    assert_eq!(outer.get("z"), None);
}

#[test]
fn of_two_rules_on_one_element_the_later_wins() {
    let scope = scope_of(
        ".a { --x: 1px; } .a.b { --x: 2px; }",
        &CustomScope::new(),
        &HashMap::new(),
    );
    assert_eq!(scope.get("x"), Some("2px"));
}

#[test]
fn a_custom_property_reads_other_custom_properties_and_variables() {
    let globals: HashMap<String, String> = [("base".to_string(), "10px".to_string())]
        .into_iter()
        .collect();
    let parent = scope_of(".p { --step: 3px; }", &CustomScope::new(), &globals);
    let scope = scope_of(
        ".a { --a: var(--b); --b: var(--step); --c: var(--base); --d: var(--nope, 7px); }",
        &parent,
        &globals,
    );
    assert_eq!(scope.get("b"), Some("3px"), "from the parent");
    assert_eq!(scope.get("a"), Some("3px"), "through the element's own");
    assert_eq!(
        scope.get("c"),
        Some("10px"),
        "from the variables of the sheet"
    );
    assert_eq!(scope.get("d"), Some("7px"), "the fallback");
}

#[test]
fn a_custom_property_that_reads_itself_is_not_set() {
    let parent = scope_of(".p { --a: 1px; }", &CustomScope::new(), &HashMap::new());
    let scope = scope_of(
        ".a { --a: var(--b); --b: var(--a); --c: var(--a, 4px); }",
        &parent,
        &HashMap::new(),
    );
    assert_eq!(scope.get("a"), None, "the value of the parent is not kept");
    assert_eq!(scope.get("b"), None);
    assert_eq!(
        scope.get("c"),
        Some("4px"),
        "a read of a cycle takes the fallback"
    );
}

#[test]
fn a_rule_is_read_again_with_the_scope_of_the_element() {
    let (sheet, style) = rule(".t { width: var(--thumb, 18px); height: 5px; }");
    let scope = scope_of(
        ".a { --thumb: 30px; }",
        &CustomScope::new(),
        sheet.variables(),
    );
    let read = sheet.style_in_scope(&style, &scope).expect("read again");
    assert_eq!(width(&read), Some(30.0));
    assert!(read.height.is_some(), "what the rule sets otherwise stays");
    assert!(!read.reads_custom_properties());
}

#[test]
fn a_rule_that_reads_nothing_the_scope_sets_stays_as_it_is() {
    let (sheet, style) = rule(".t { width: var(--thumb, 18px); }");
    let scope = scope_of(
        ".a { --other: 30px; }",
        &CustomScope::new(),
        sheet.variables(),
    );
    assert!(sheet.style_in_scope(&style, &scope).is_none());
    assert!(sheet.style_in_scope(&style, &CustomScope::new()).is_none());
}

#[test]
fn declarations_are_read_again_in_the_order_they_were_written() {
    let (sheet, style) = rule(".t { margin: var(--m, 1px); margin-left: 4px; }");
    let scope = scope_of(".a { --m: 9px; }", &CustomScope::new(), sheet.variables());
    let read = sheet.style_in_scope(&style, &scope).expect("read again");
    let margin = read.margin.expect("margin");
    assert_eq!(margin.top.and_then(|s| s.px()), Some(9.0));
    assert_eq!(
        margin.left.and_then(|s| s.px()),
        Some(4.0),
        "the later declaration wins"
    );
}

#[test]
fn custom_properties_of_a_root_rule_are_variables_and_not_rules_of_elements() {
    let (sheet, _) = rule(":root { --x: 1px; color: #ff0000; } .t { opacity: 0.5; }");
    assert_eq!(sheet.get_variable("x"), Some("1px"));
    assert!(!sheet.sets_custom_properties());
}

#[test]
fn the_stylesheet_knows_which_rules_set_custom_properties() {
    let sheet =
        Stylesheet::parse_with_errors(".a { width: 1px; } .b { --x: 2px; } #c { --y: 1px; }")
            .stylesheet;
    assert!(sheet.sets_custom_properties());
    assert_eq!(sheet.custom_property_rules(), [1]);
    assert!(sheet.id_rule_custom_properties("c").is_some());
    let none = Stylesheet::parse_with_errors(".a { width: 1px; }").stylesheet;
    assert!(!none.sets_custom_properties());
}

#[test]
fn a_layout_declaration_that_reads_var_marks_the_rule_as_a_layout_rule() {
    // With no fallback and no variable, the rule sets no width as parsed.
    let sheet = Stylesheet::parse_with_errors(".t { width: var(--w); } .u { opacity: var(--o); }")
        .stylesheet;
    assert_eq!(sheet.stateless_layout_rules(), [true, false]);
}

#[test]
fn a_value_that_reads_a_custom_property_nothing_sets_here_is_not_reported() {
    let result = Stylesheet::parse_with_errors(".a { --base: #ff0000; background: var(--base); }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

// --- currentColor ---------------------------------------------------------------------

#[test]
fn current_color_is_read_for_each_element() {
    let (sheet, style) = rule(".bar { background: currentColor; border: 2px solid currentColor; }");
    assert!(style.reads_custom_properties());
    assert!(sheet.reads_current_color());
    assert!(sheet.needs_custom_scopes());

    let scope = CustomScope::new().with_current_color("rgba(255, 0, 0, 1)");
    let read = sheet.style_in_scope(&style, &scope).expect("read again");
    match read.background {
        Some(blinc_core::Brush::Solid(c)) => assert_eq!((c.r, c.g, c.b), (1.0, 0.0, 0.0)),
        other => panic!("{other:?}"),
    }
    let border = read.border_color.expect("border color");
    assert_eq!((border.r, border.g, border.b), (1.0, 0.0, 0.0));
}

#[test]
fn current_color_is_read_in_a_gradient_and_in_any_case() {
    let (sheet, style) =
        rule(".bar { background: linear-gradient(90deg, CURRENTCOLOR, transparent); }");
    let scope = CustomScope::new().with_current_color("rgba(0, 0, 255, 1)");
    let read = sheet.style_in_scope(&style, &scope).expect("read again");
    assert!(matches!(
        read.background,
        Some(blinc_core::Brush::Gradient(_))
    ));
}

#[test]
fn current_color_is_not_reported_before_an_element_gives_it() {
    let result = Stylesheet::parse_with_errors(
        ".bar { background: currentColor; border-color: currentColor; fill: currentColor; }",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn a_property_that_takes_current_color_itself_is_left_alone() {
    for declaration in [
        "color: currentColor",
        "box-shadow: 0 0 4px currentColor",
        "text-shadow: 0 0 2px currentColor",
        "filter: drop-shadow(0 0 2px currentColor)",
        "outline: 2px solid currentColor",
    ] {
        let css = format!(".bar {{ {declaration}; }}");
        let (sheet, style) = rule(&css);
        assert!(!style.reads_custom_properties(), "{declaration}");
        assert!(!sheet.reads_current_color(), "{declaration}");
    }
}

// --- em -------------------------------------------------------------------------------

#[test]
fn em_is_read_again_with_the_font_size_of_the_element() {
    let (sheet, style) = rule(".a { margin: 0.5em 0; width: 2em; font-size: 2em; }");
    assert!(style.reads_custom_properties());
    assert!(sheet.reads_em());
    assert!(sheet.needs_custom_scopes());

    let scope = CustomScope::new().with_font_sizes(10.0, 20.0);
    assert_eq!(scope.font_size(), Some(20.0));
    let read = sheet.style_in_scope(&style, &scope).expect("read again");
    assert_eq!(
        width(&read),
        Some(40.0),
        "`em` is the font size of the element"
    );
    assert_eq!(
        read.font_size,
        Some(20.0),
        "in `font-size` it is the parent's"
    );
    let margin = read.margin.expect("margin");
    assert_eq!(margin.top.and_then(|s| s.px()), Some(10.0));
}

#[test]
fn em_is_not_reported_and_keeps_a_value_where_no_element_gives_a_font_size() {
    let result =
        Stylesheet::parse_with_errors(".a { margin: 1em; width: 2em; padding: .5em 1em; }");
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let style = result.stylesheet.complex_rules()[0].1.clone();
    assert!(
        style.width.is_some(),
        "the sheet alone reads `em` as `calc()` does"
    );
}

#[test]
fn spacing_between_letters_keeps_its_own_em() {
    let (sheet, style) = rule(".a { font-size: 20px; letter-spacing: 0.1em; }");
    assert!(!sheet.reads_em());
    assert_eq!(style.letter_spacing, Some(2.0));
}
