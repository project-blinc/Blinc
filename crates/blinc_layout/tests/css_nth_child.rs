//! `:nth-child()`, `:nth-last-child()` and the `*-of-type` forms take `An+B`, `even` and `odd`.

use blinc_core::{Brush, Color};
use blinc_layout::css_parser::Stylesheet;
use blinc_layout::div::div;
use blinc_layout::renderer::RenderTree;

const RED: Color = Color::rgb(1.0, 0.0, 0.0);

/// Which of `count` siblings, in order, `css` paints red.
fn painted(css: &str, count: usize) -> Vec<bool> {
    let mut list = div().w(100.0).h(100.0).class("t");
    for _ in 0..count {
        list = list.child(div().w(10.0).h(10.0).class("x"));
    }
    let mut tree = RenderTree::from_element(&list);
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.layout_tree
        .children(tree.root().expect("root"))
        .into_iter()
        .map(|node| {
            matches!(
                tree.get_render_node(node).and_then(|n| n.props.background.as_ref()),
                Some(Brush::Solid(color)) if *color == RED
            )
        })
        .collect()
}

fn rule(selector: &str) -> String {
    format!("{selector} {{ background: #ff0000; }}")
}

#[test]
fn even_and_odd_pick_alternate_siblings() {
    assert_eq!(
        painted(&rule(".x:nth-child(even)"), 5),
        [false, true, false, true, false]
    );
    assert_eq!(
        painted(&rule(".x:nth-child(odd)"), 5),
        [true, false, true, false, true]
    );
}

#[test]
fn a_descendant_rule_stripes_rows_as_a_table_does() {
    assert_eq!(
        painted(&rule(".t > .x:nth-child(even)"), 4),
        [false, true, false, true]
    );
}

#[test]
fn an_plus_b_counts_from_the_first_sibling() {
    assert_eq!(
        painted(&rule(".x:nth-child(3n+2)"), 8),
        [false, true, false, false, true, false, false, true]
    );
    assert_eq!(
        painted(&rule(".x:nth-child(-n+2)"), 5),
        [true, true, false, false, false]
    );
    assert_eq!(
        painted(&rule(".x:nth-child(n+4)"), 5),
        [false, false, false, true, true]
    );
}

#[test]
fn nth_last_child_counts_from_the_last_sibling() {
    assert_eq!(
        painted(&rule(".x:nth-last-child(2)"), 5),
        [false, false, false, true, false]
    );
    assert_eq!(
        painted(&rule(".x:nth-last-child(-n+2)"), 5),
        [false, false, false, true, true]
    );
    assert_eq!(
        painted(&rule(".x:nth-last-child(even)"), 5),
        [false, true, false, true, false]
    );
}

#[test]
fn a_position_past_the_last_sibling_matches_nothing() {
    assert_eq!(painted(&rule(".x:nth-last-child(9)"), 3), [false; 3]);
    assert_eq!(painted(&rule(".x:nth-child(9)"), 3), [false; 3]);
}

#[test]
fn position_zero_matches_nothing() {
    assert_eq!(painted(&rule(".x:nth-child(0)"), 3), [false; 3]);
    assert_eq!(painted(&rule(".x:nth-last-child(0)"), 3), [false; 3]);
}

#[test]
fn the_of_type_forms_take_an_plus_b_too() {
    assert_eq!(
        painted(&rule(".x:nth-of-type(odd)"), 4),
        [true, false, true, false]
    );
    assert_eq!(
        painted(&rule(".x:nth-last-of-type(2n)"), 4),
        [true, false, true, false]
    );
}
