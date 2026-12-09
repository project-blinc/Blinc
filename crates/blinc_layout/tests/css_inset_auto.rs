//! `auto` in an inset takes back an offset that an earlier rule set.

use blinc_layout::css_parser::Stylesheet;
use blinc_layout::div::div;
use blinc_layout::renderer::RenderTree;

/// Where a 20 by 20 absolute box lands in a 400 by 200 host under `css`.
fn placed(css: &str) -> (f32, f32) {
    let host = div()
        .w(400.0)
        .h(200.0)
        .child(div().w(20.0).h(20.0).class("x"));
    let mut tree = RenderTree::from_element(&host);
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.compute_layout(400.0, 200.0);
    let node = tree.layout_tree.children(tree.root().expect("root"))[0];
    let b = tree.get_absolute_bounds(node).expect("bounds");
    (b.x, b.y)
}

#[test]
fn an_offset_from_the_right_holds_without_auto() {
    let (x, _) = placed(".x { position: absolute; right: 16px; }");
    assert!((x - 364.0).abs() < 0.5, "x = {x}");
}

#[test]
fn right_auto_gives_the_box_back_its_place() {
    let (x, _) = placed(".x { position: absolute; right: 16px; } .x { right: auto; }");
    assert!(x.abs() < 0.5, "x = {x}");
}

#[test]
fn bottom_auto_gives_the_box_back_its_place() {
    let (_, y) = placed(".x { position: absolute; bottom: 16px; } .x { bottom: auto; }");
    assert!(y.abs() < 0.5, "y = {y}");
}

#[test]
fn inset_auto_clears_every_side() {
    let (x, y) =
        placed(".x { position: absolute; right: 16px; bottom: 16px; } .x { inset: auto; }");
    assert!(x.abs() < 0.5 && y.abs() < 0.5, "({x}, {y})");
}

#[test]
fn inset_takes_four_values() {
    let (x, y) = placed(".x { position: absolute; inset: 5px auto auto 7px; }");
    assert!((x - 7.0).abs() < 0.5 && (y - 5.0).abs() < 0.5, "({x}, {y})");
}
