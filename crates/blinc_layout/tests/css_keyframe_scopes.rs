//! An animation reads the `var()`, `currentColor` and `em` of its `@keyframes` for the element
//! that plays it, when it starts.

use blinc_layout::LayoutNodeId;
use blinc_layout::css_parser::Stylesheet;
use blinc_layout::div::div;
use blinc_layout::event_router::EventRouter;
use blinc_layout::renderer::RenderTree;

/// A `.host` that holds a `.menu` and an `#m`, a `.far` beside it, under `css`.
fn tree(css: &str) -> RenderTree {
    let ui = div()
        .w(400.0)
        .h(300.0)
        .child(
            div()
                .class("host")
                .w(200.0)
                .h(100.0)
                .child(div().class("menu").w(50.0).h(20.0))
                .child(div().id("m").w(50.0).h(20.0)),
        )
        .child(
            div()
                .class("far")
                .child(div().class("menu").w(50.0).h(20.0)),
        );
    let mut tree = RenderTree::from_element(&ui);
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.compute_layout(400.0, 300.0);
    tree
}

/// The first and second children of `.host`, and the `.menu` under `.far`.
fn nodes(tree: &RenderTree) -> (LayoutNodeId, LayoutNodeId, LayoutNodeId) {
    let root = tree.root().unwrap();
    let host = tree.layout_tree.children(root)[0];
    let far = tree.layout_tree.children(root)[1];
    let inside = tree.layout_tree.children(host);
    (inside[0], inside[1], tree.layout_tree.children(far)[0])
}

/// The properties of the animation of `node` after `ms`.
fn after(tree: &RenderTree, node: LayoutNodeId, ms: f32) -> blinc_animation::KeyframeProperties {
    // The store caps one tick, so time goes in small steps.
    for _ in 0..(ms / 10.0) as u32 {
        tree.css_anim_store().lock().unwrap().tick(10.0);
    }
    tree.get_css_animation_properties(node)
        .expect("the node has an animation")
}

fn near(value: Option<f32>, want: f32) {
    let value = value.expect("the property is animated");
    assert!((value - want).abs() < 0.03, "{value}, wanted {want}");
}

const GROW: &str = "@keyframes grow { from { opacity: 0.1; } to { opacity: var(--peak, 0.9); } }";

#[test]
fn a_class_animation_reads_a_custom_property_of_the_element() {
    let mut tree = tree(&format!(
        "{GROW} .host {{ --peak: 0.4; }} .menu {{ animation: grow 100ms linear forwards; }}"
    ));
    tree.start_all_css_animations();
    let (menu, _, far_menu) = nodes(&tree);
    // 0.1 to 0.4 where the host sets --peak, 0.1 to the fallback 0.9 where nothing does.
    near(after(&tree, menu, 90.0).opacity, 0.37);
    near(after(&tree, far_menu, 0.0).opacity, 0.82);
}

#[test]
fn an_id_animation_reads_a_custom_property_of_the_element() {
    let mut tree = tree(&format!(
        "{GROW} .host {{ --peak: 0.4; }} #m {{ animation: grow 100ms linear forwards; }}"
    ));
    tree.start_all_css_animations();
    let (_, m, _) = nodes(&tree);
    near(after(&tree, m, 90.0).opacity, 0.37);
}

#[test]
fn a_hover_animation_reads_a_custom_property_of_the_element() {
    let mut tree = tree(&format!(
        "{GROW} .host {{ --peak: 0.4; }} #m:hover {{ animation: grow 100ms linear forwards; }}"
    ));
    let (_, m, _) = nodes(&tree);
    let b = tree.get_absolute_bounds(m).unwrap();
    let mut router = EventRouter::new();
    let _ = router.on_mouse_move(&tree, b.x + 2.0, b.y + 2.0);
    tree.apply_stylesheet_state_styles(&router);
    near(after(&tree, m, 90.0).opacity, 0.37);
}

#[test]
fn an_animation_reads_the_custom_property_the_node_sets_for_itself() {
    let mut tree = tree(&format!(
        "{GROW} .host {{ --peak: 0.4; }} .menu {{ --peak: 0.7; animation: grow 100ms linear forwards; }}"
    ));
    tree.start_all_css_animations();
    let (menu, _, _) = nodes(&tree);
    near(after(&tree, menu, 90.0).opacity, 0.64);
}

#[test]
fn an_animation_reads_current_color_as_the_color_of_the_element() {
    let mut tree = tree(
        "@keyframes tint { from { background-color: #000000; } to { background-color: currentColor; } } \
         .host { color: #ff0000; } .menu { animation: tint 100ms linear forwards; }",
    );
    tree.start_all_css_animations();
    let (menu, _, far_menu) = nodes(&tree);
    let [r, g, b, _] = after(&tree, menu, 90.0).background_color.expect("colour");
    assert!(r > 0.8 && g < 0.05 && b < 0.05, "{r} {g} {b}");
    // Beside it, the colour is the default of the node: not red.
    let [r, ..] = after(&tree, far_menu, 0.0)
        .background_color
        .expect("colour");
    assert!(r < 0.05, "{r}");
}

#[test]
fn an_animation_reads_em_as_the_font_size_of_the_element() {
    let mut tree = tree(
        "@keyframes widen { from { border-width: 0px; } to { border-width: 0.5em; } } \
         .host { font-size: 20px; } .menu { animation: widen 100ms linear forwards; }",
    );
    tree.start_all_css_animations();
    let (menu, _, _) = nodes(&tree);
    let width = after(&tree, menu, 100.0).border_width;
    assert!(
        width.is_some_and(|w| (w - 10.0).abs() < 0.5),
        "border width {width:?}, wanted 10 for a font size of 20px"
    );
}

#[test]
fn a_sheet_whose_keyframes_read_nothing_of_the_element_plays_as_before() {
    let mut tree = tree(
        ":root { --peak: 0.4; } @keyframes grow { from { opacity: 0.1; } to { opacity: var(--peak); } } \
         .menu { animation: grow 100ms linear forwards; }",
    );
    tree.start_all_css_animations();
    let (menu, _, _) = nodes(&tree);
    near(after(&tree, menu, 90.0).opacity, 0.37);
}
