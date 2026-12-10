//! A length in `vw` or `vh` reaches a text node's baseline, which is measured apart from the
//! other nodes.

#![cfg(feature = "text_measurer")]

use blinc_layout::div::div;
use blinc_layout::renderer::RenderTree;
use blinc_layout::text::text;

fn tree(css: &str) -> RenderTree {
    blinc_layout::text_measurer::init_text_measurer();
    let page = div().w(600.0).flex_row().items_baseline().children(vec![
        Box::new(text("a").no_wrap().id("first").class("padded"))
            as Box<dyn blinc_layout::ElementBuilder>,
        Box::new(text("b").no_wrap().id("second")),
    ]);
    let mut tree = RenderTree::from_element(&page);
    tree.set_stylesheet(blinc_layout::css_parser::Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.compute_layout(600.0, 300.0);
    tree
}

/// How far the second text sits below the first: the padding that the baselines make up for.
fn offset(tree: &RenderTree) -> f32 {
    let y = |id: &str| {
        tree.get_absolute_bounds(tree.query_by_id(id).expect(id))
            .expect("laid out")
            .y
    };
    y("second") - y("first")
}

#[test]
fn a_text_baseline_below_a_padding_in_vw_follows_the_window() {
    let mut tree = tree(".padded { padding-top: 10vw; }");
    assert!((offset(&tree) - 60.0).abs() < 1.0, "{}", offset(&tree));
    assert!(tree.resize_in_place(300.0, 300.0));
    assert!((offset(&tree) - 30.0).abs() < 1.0, "{}", offset(&tree));
}
