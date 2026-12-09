//! A rule whose selector has a pseudo-class that is not known applies to nothing.

use blinc_core::Brush;
use blinc_layout::css_parser::Stylesheet;
use blinc_layout::div::div;
use blinc_layout::renderer::RenderTree;

/// Whether the one child of the host gets a background from `css`.
fn painted(css: &str) -> bool {
    let host = div()
        .w(100.0)
        .h(100.0)
        .child(div().w(10.0).h(10.0).class("x"));
    let mut tree = RenderTree::from_element(&host);
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    let node = tree.layout_tree.children(tree.root().expect("root"))[0];
    matches!(
        tree.get_render_node(node)
            .and_then(|n| n.props.background.as_ref()),
        Some(Brush::Solid(_))
    )
}

#[test]
fn a_rule_that_reads_a_known_selector_paints() {
    assert!(painted(".x { background: #ff0000; }"));
}

#[test]
fn focus_within_does_not_paint_an_element_nothing_focuses() {
    assert!(!painted(".x:focus-within { background: #ff0000; }"));
}

#[test]
fn user_invalid_does_not_paint_every_element() {
    assert!(!painted("div.x:user-invalid { background: #ff0000; }"));
}

/// Whether a child that `build` gives attributes gets a background from `css`.
fn painted_with(
    css: &str,
    build: impl FnOnce(blinc_layout::div::Div) -> blinc_layout::div::Div,
) -> bool {
    let host = div()
        .w(100.0)
        .h(100.0)
        .child(build(div().w(10.0).h(10.0).class("x")));
    let mut tree = RenderTree::from_element(&host);
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    let node = tree.layout_tree.children(tree.root().expect("root"))[0];
    matches!(
        tree.get_render_node(node)
            .and_then(|n| n.props.background.as_ref()),
        Some(Brush::Solid(_))
    )
}

#[test]
fn indeterminate_matches_an_element_that_sets_the_attribute() {
    let css = ".x:indeterminate { background: #ff0000; }";
    assert!(painted_with(css, |d| d.attr("indeterminate", "")));
    assert!(!painted_with(css, |d| d));
}

#[test]
fn a_selector_list_with_checked_and_indeterminate_keeps_both() {
    let css = ".x:checked, .x:indeterminate { background: #ff0000; }";
    assert!(painted_with(css, |d| d.attr("checked", "")));
    assert!(painted_with(css, |d| d.attr("indeterminate", "")));
    assert!(!painted_with(css, |d| d));
}

#[test]
fn a_later_rule_still_applies_after_a_skipped_one() {
    assert!(painted(
        ".x:focus-within { background: #00ff00; } .x { background: #ff0000; }"
    ));
}
