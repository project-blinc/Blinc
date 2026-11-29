//! A corner, padding or margin longhand changes what it names and nothing
//! else, in a rule and in a keyframe.

use blinc_core::CornerRadius;
use blinc_layout::css_parser::Stylesheet;
use blinc_layout::div::div;
use blinc_layout::renderer::RenderTree;
use taffy::{LengthPercentage, LengthPercentageAuto};

/// A box of classes `x y` under `css`, half way through any animation it has.
fn boxed(css: &str) -> (RenderTree, blinc_layout::LayoutNodeId) {
    let ui = div()
        .w(100.0)
        .h(100.0)
        .child(div().class("x").class("y").w(40.0).h(40.0));
    let mut tree = RenderTree::from_element(&ui);
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.start_all_css_animations();
    tree.compute_layout(100.0, 100.0);
    tree.css_anim_store().lock().unwrap().tick(50.0);
    tree.apply_all_css_animation_props();
    tree.apply_animated_layout_props();
    let node = tree.layout_tree.children(tree.root().unwrap())[0];
    (tree, node)
}

fn radius(css: &str) -> CornerRadius {
    let (tree, node) = boxed(css);
    tree.get_render_node(node).unwrap().props.border_radius
}

#[test]
fn a_corner_rule_keeps_the_other_corners_of_the_rule_below() {
    assert_eq!(
        radius(".x { border-radius: 4px } .x.y { border-top-right-radius: 12px }"),
        CornerRadius::new(4.0, 12.0, 4.0, 4.0)
    );
}

#[test]
fn a_corner_keyframe_animates_that_corner() {
    assert_eq!(
        radius(
            "@keyframes grow { from { border-bottom-left-radius: 8px }
                               to { border-bottom-left-radius: 8px } }
             .x { border-radius: 4px; animation: grow 200ms linear infinite }"
        ),
        CornerRadius::new(4.0, 4.0, 4.0, 8.0)
    );
}

#[test]
fn a_padding_or_margin_keyframe_leaves_the_other_sides() {
    let (tree, node) = boxed(
        "@keyframes grow { from { padding-left: 20px; margin-top: 6px }
                           to { padding-left: 20px; margin-top: 6px } }
         .x { padding: 3px; margin: 2px; animation: grow 200ms linear infinite }",
    );
    let style = tree.layout_tree.get_style(node).unwrap();
    let px = LengthPercentage::length;
    assert_eq!(
        (
            style.padding.top,
            style.padding.right,
            style.padding.bottom,
            style.padding.left
        ),
        (px(3.0), px(3.0), px(3.0), px(20.0))
    );
    let px = LengthPercentageAuto::length;
    assert_eq!(
        (
            style.margin.top,
            style.margin.right,
            style.margin.bottom,
            style.margin.left
        ),
        (px(6.0), px(2.0), px(2.0), px(2.0))
    );
}
