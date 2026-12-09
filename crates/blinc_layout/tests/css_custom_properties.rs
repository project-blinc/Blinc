//! A rule sets a custom property on the elements it matches, and the rules that read it with
//! `var()` take the value of each element: its own, else the nearest ancestor's.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use blinc_core::reactive::{ReactiveGraph, State};
use blinc_core::{Brush, Color};
use blinc_layout::LayoutNodeId;
use blinc_layout::binding::with_registry;
use blinc_layout::css_parser::Stylesheet;
use blinc_layout::div::{Div, div};
use blinc_layout::event_router::EventRouter;
use blinc_layout::renderer::RenderTree;

/// `host` laid out in 400 by 300 under `css`.
fn tree_of(css: &str, host: Div) -> RenderTree {
    let mut tree = RenderTree::from_element(&host);
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.compute_layout(400.0, 300.0);
    tree
}

fn first_child(tree: &RenderTree, node: LayoutNodeId) -> LayoutNodeId {
    tree.layout_tree.children(node)[0]
}

fn width(tree: &RenderTree, node: LayoutNodeId) -> f32 {
    tree.get_absolute_bounds(node).expect("bounds").width
}

fn fill(tree: &RenderTree, node: LayoutNodeId) -> (f32, f32, f32) {
    match &tree.get_render_node(node).expect("node").props.background {
        Some(Brush::Solid(c)) => (c.r, c.g, c.b),
        other => panic!("not a solid fill: {other:?}"),
    }
}

const RED: (f32, f32, f32) = (1.0, 0.0, 0.0);
const GREEN: (f32, f32, f32) = (0.0, 1.0, 0.0);

/// A `.sw` holding a `.thumb`, with the attributes `sw` is given.
fn switch(sw: impl FnOnce(Div) -> Div) -> Div {
    div()
        .w(400.0)
        .h(300.0)
        .child(sw(div().class("sw").w(100.0).h(40.0)).child(div().class("thumb").h(10.0)))
}

#[test]
fn a_child_reads_a_custom_property_that_its_parent_sets() {
    let css = ".sw[data-size=\"sm\"] { --thumb: 14px; } .thumb { width: var(--thumb, 18px); }";
    let small = tree_of(css, switch(|d| d.data("size", "sm")));
    let thumb = first_child(&small, first_child(&small, small.root().unwrap()));
    assert_eq!(width(&small, thumb), 14.0);

    let medium = tree_of(css, switch(|d| d));
    let thumb = first_child(&medium, first_child(&medium, medium.root().unwrap()));
    assert_eq!(
        width(&medium, thumb),
        18.0,
        "no rule sets it, so the fallback"
    );
}

#[test]
fn a_rule_reads_what_the_same_element_sets() {
    let css = ".sw { --w: 25px; width: var(--w, 5px); }";
    let tree = tree_of(css, switch(|d| d));
    let sw = first_child(&tree, tree.root().unwrap());
    assert_eq!(width(&tree, sw), 25.0);
}

#[test]
fn the_nearest_ancestor_that_sets_a_property_wins() {
    let css = ".far.big { --w: 99px; } .near { --w: 20px; } .thumb { width: var(--w, 1px); }";
    let host = div().w(400.0).h(300.0).child(
        div().class("far").class("big").child(
            div()
                .class("near")
                .child(div().class("mid").child(div().class("thumb").h(10.0))),
        ),
    );
    let tree = tree_of(css, host);
    let far = first_child(&tree, tree.root().unwrap());
    let near = first_child(&tree, far);
    let mid = first_child(&tree, near);
    let thumb = first_child(&tree, mid);
    assert_eq!(width(&tree, thumb), 20.0);
}

#[test]
fn on_one_element_the_rule_of_higher_rank_sets_the_property() {
    let css = ".a { --w: 10px; } .a.b { --w: 30px; } .thumb { width: var(--w, 1px); }";
    let a_and_b = tree_of(css, switch(|d| d.class("a").class("b")));
    let thumb = first_child(&a_and_b, first_child(&a_and_b, a_and_b.root().unwrap()));
    assert_eq!(width(&a_and_b, thumb), 30.0);

    let only_a = tree_of(css, switch(|d| d.class("a")));
    let thumb = first_child(&only_a, first_child(&only_a, only_a.root().unwrap()));
    assert_eq!(width(&only_a, thumb), 10.0);
}

#[test]
fn an_id_rule_sets_a_custom_property_too() {
    let css = "#box { --w: 40px; } .thumb { width: var(--w, 1px); }";
    let tree = tree_of(css, switch(|d| d.id("box")));
    let thumb = first_child(&tree, first_child(&tree, tree.root().unwrap()));
    assert_eq!(width(&tree, thumb), 40.0);
}

#[test]
fn an_element_can_set_again_a_variable_of_root() {
    let css = ":root { --w: 10px; } .sw.wide { --w: 33px; } .thumb { width: var(--w); }";
    let wide = tree_of(css, switch(|d| d.class("wide")));
    let thumb = first_child(&wide, first_child(&wide, wide.root().unwrap()));
    assert_eq!(width(&wide, thumb), 33.0);

    let plain = tree_of(css, switch(|d| d));
    let thumb = first_child(&plain, first_child(&plain, plain.root().unwrap()));
    assert_eq!(width(&plain, thumb), 10.0);
}

#[test]
fn a_custom_property_reads_another_custom_property() {
    let css = ".sw { --base: 12px; --w: var(--base); } .thumb { width: var(--w, 1px); }";
    let tree = tree_of(css, switch(|d| d));
    let thumb = first_child(&tree, first_child(&tree, tree.root().unwrap()));
    assert_eq!(width(&tree, thumb), 12.0);
}

#[test]
fn a_property_that_is_not_a_layout_property_reads_it_too() {
    let css = ".sw { --c: #ff0000; } .thumb { width: 10px; background: var(--c, #00ff00); }";
    let with = tree_of(css, switch(|d| d));
    let thumb = first_child(&with, first_child(&with, with.root().unwrap()));
    assert_eq!(fill(&with, thumb), RED);

    let without = tree_of(
        ".thumb { width: 10px; background: var(--c, #00ff00); }",
        switch(|d| d),
    );
    let thumb = first_child(&without, first_child(&without, without.root().unwrap()));
    assert_eq!(fill(&without, thumb), GREEN);
}

#[test]
fn the_combined_pass_reads_it_too() {
    let css = ".sw { --w: 21px; } .thumb { width: var(--w, 1px); background: var(--c, #00ff00); }";
    let mut tree = RenderTree::from_element(&switch(|d| d));
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_all_stylesheet_styles();
    tree.compute_layout(400.0, 300.0);
    let thumb = first_child(&tree, first_child(&tree, tree.root().unwrap()));
    assert_eq!(width(&tree, thumb), 21.0);
}

#[test]
fn a_state_rule_reads_it_too() {
    let css = ".sw { --hover: #ff0000; } \
               .thumb { width: 30px; background: #0000ff; } \
               .thumb:hover { background: var(--hover, #00ff00); }";
    let mut tree = RenderTree::from_element(&switch(|d| d.w(200.0)));
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.compute_layout(400.0, 300.0);
    let sw = first_child(&tree, tree.root().unwrap());
    let thumb = first_child(&tree, sw);
    let bounds = tree.get_absolute_bounds(thumb).expect("bounds");

    let mut router = EventRouter::new();
    let _ = router.on_mouse_move(&tree, bounds.x + 2.0, bounds.y + 2.0);
    tree.apply_stylesheet_state_styles(&router);
    assert_eq!(fill(&tree, thumb), RED);
}

#[test]
fn a_sheet_that_sets_no_custom_property_reads_var_as_before() {
    let css = ".thumb { width: var(--thumb, 18px); }";
    let tree = tree_of(css, switch(|d| d));
    let thumb = first_child(&tree, first_child(&tree, tree.root().unwrap()));
    assert_eq!(width(&tree, thumb), 18.0);
}

// --- currentColor ------------------------------------------------------------------------

fn bar_in(css: &str, host: impl FnOnce(Div) -> Div) -> (RenderTree, LayoutNodeId) {
    let ui = host(div().w(400.0).h(300.0));
    let tree = tree_of(css, ui);
    let mut node = tree.root().unwrap();
    while let Some(&child) = tree.layout_tree.children(node).first() {
        node = child;
    }
    (tree, node)
}

fn bar() -> Div {
    div().class("bar").w(10.0).h(10.0)
}

fn border_color(tree: &RenderTree, node: LayoutNodeId) -> Option<(f32, f32, f32)> {
    let c = tree.get_render_node(node)?.props.border_color?;
    Some((c.r, c.g, c.b))
}

#[test]
fn current_color_is_the_color_of_the_element_a_rule_gives_it() {
    let css = ".m { color: #ff0000; } .bar { background: currentColor; }";
    let (tree, bar) = bar_in(css, |d| d.child(div().class("m").child(bar())));
    assert_eq!(fill(&tree, bar), RED);
}

#[test]
fn current_color_is_the_color_of_the_nearest_ancestor_that_sets_one() {
    let css =
        ".far { color: #ff0000; } .near { color: #00ff00; } .bar { background: currentColor; }";
    let (tree, bar) = bar_in(css, |d| {
        d.child(
            div()
                .class("far")
                .child(div().class("near").child(div().child(bar()))),
        )
    });
    assert_eq!(fill(&tree, bar), GREEN);
}

#[test]
fn current_color_follows_the_color_of_the_same_rule_whatever_the_order() {
    let css = ".bar { background: currentColor; color: #00ff00; }";
    let (tree, bar) = bar_in(css, |d| d.child(bar()));
    assert_eq!(fill(&tree, bar), GREEN);
}

#[test]
fn a_later_rule_of_higher_rank_sets_the_color() {
    let css = ".bar { background: currentColor; color: #ff0000; } .bar.hot { color: #00ff00; }";
    let (tree, bar) = bar_in(css, |d| d.child(bar().class("hot")));
    assert_eq!(fill(&tree, bar), GREEN);
}

#[test]
fn an_important_color_wins() {
    let css = ".bar { background: currentColor; color: #ff0000 !important; } .bar.hot { color: #00ff00; }";
    let (tree, bar) = bar_in(css, |d| d.child(bar().class("hot")));
    assert_eq!(fill(&tree, bar), RED);
}

#[test]
fn the_color_of_an_id_rule_is_read_too() {
    let css = "#m { color: #ff0000; } .bar { background: currentColor; }";
    let (tree, bar) = bar_in(css, |d| d.child(div().id("m").child(bar())));
    assert_eq!(fill(&tree, bar), RED);
}

#[test]
fn a_border_reads_the_color_of_the_element() {
    let css = ".m { color: #ff0000; } .bar { border: 2px solid currentColor; }";
    let (tree, bar) = bar_in(css, |d| d.child(div().class("m").child(bar())));
    assert_eq!(border_color(&tree, bar), Some(RED));
}

#[test]
fn an_element_whose_color_nothing_sets_gets_no_fill() {
    let css = ".bar { background: currentColor; }";
    let (tree, bar) = bar_in(css, |d| d.child(bar()));
    assert!(
        tree.get_render_node(bar)
            .unwrap()
            .props
            .background
            .is_none()
    );
}

#[test]
fn a_color_that_reads_a_custom_property_is_the_color_current_color_reads() {
    let css =
        ".m { --ink: #ff0000; color: var(--ink, #00ff00); } .bar { background: currentColor; }";
    let (tree, bar) = bar_in(css, |d| d.child(div().class("m").child(bar())));
    assert_eq!(fill(&tree, bar), RED);
}

// --- em ---------------------------------------------------------------------------------

#[test]
fn em_is_the_font_size_that_the_rules_give_the_element() {
    let css = ".t { font-size: 20px; } .box { width: 2em; height: 1em; }";
    let (tree, node) = bar_in(css, |d| d.child(div().class("t").child(div().class("box"))));
    let b = tree.get_absolute_bounds(node).unwrap();
    assert_eq!((b.width, b.height), (40.0, 20.0));
}

#[test]
fn em_is_the_default_font_size_where_no_rule_gives_one() {
    let css = ".box { width: 2em; height: 1em; }";
    let (tree, node) = bar_in(css, |d| d.child(div().class("box")));
    let b = tree.get_absolute_bounds(node).unwrap();
    assert_eq!((b.width, b.height), (28.0, 14.0));
}

#[test]
fn em_in_font_size_is_the_font_size_of_the_parent_and_the_next_level_builds_on_it() {
    let css = ".t { font-size: 20px; } .u { font-size: 1.5em; } .v { font-size: 2em; } \
               .box { width: 1em; height: 10px; }";
    let (tree, node) = bar_in(css, |d| {
        d.child(
            div().class("t").child(
                div()
                    .class("u")
                    .child(div().class("v").child(div().class("box"))),
            ),
        )
    });
    // 20px, then 1.5em of it, then 2em of that.
    assert_eq!(tree.get_absolute_bounds(node).unwrap().width, 60.0);
}

#[test]
fn em_in_padding_and_in_a_calc_follow_the_element_too() {
    let css = ".t { font-size: 10px; } .box { padding: 1em; width: calc(3em + 2px); height: 5px; }";
    let (tree, node) = bar_in(css, |d| d.child(div().class("t").child(div().class("box"))));
    assert_eq!(tree.get_absolute_bounds(node).unwrap().width, 32.0);
}

#[test]
fn a_font_size_that_reads_a_custom_property_gives_em() {
    let css =
        ".t { --size: 30px; font-size: var(--size, 10px); } .box { width: 1em; height: 5px; }";
    let (tree, node) = bar_in(css, |d| d.child(div().class("t").child(div().class("box"))));
    assert_eq!(tree.get_absolute_bounds(node).unwrap().width, 30.0);
}

// --- a class that follows a signal -------------------------------------------------------

static LOCK: Mutex<()> = Mutex::new(());

fn flag(initial: bool) -> State<bool> {
    let graph = Arc::new(Mutex::new(ReactiveGraph::new()));
    let signal = graph.lock().unwrap().create_signal(initial);
    State::new(signal, graph, Arc::new(AtomicBool::new(false)))
}

#[test]
fn a_rule_a_toggle_brings_reads_the_custom_properties_of_the_node() {
    let _guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _ = blinc_layout::stateful::take_pending_partial_prop_updates();
    let _ = blinc_layout::stateful::take_pending_subtree_rebuilds();
    with_registry(|_| {});
    let on = flag(false);
    let ui = div().w(200.0).h(100.0).child(
        div()
            .class("sw")
            .w(80.0)
            .h(40.0)
            .attr_when("checked", "", &on)
            .child(
                div()
                    .class("thumb")
                    .w(20.0)
                    .h(20.0)
                    .bg(Color::rgb(0.0, 0.0, 1.0)),
            ),
    );
    let css = ".sw { --on: #ff0000; } .sw:checked > .thumb { background: var(--on, #00ff00); }";
    let mut tree = RenderTree::from_element(&ui);
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.compute_layout(200.0, 100.0);
    let sw = first_child(&tree, tree.root().unwrap());
    let thumb = first_child(&tree, sw);
    assert_eq!(fill(&tree, thumb), (0.0, 0.0, 1.0));

    on.set(true);
    let updates = blinc_layout::stateful::take_pending_partial_prop_updates();
    tree.apply_partial_property_updates(updates);
    tree.apply_all_css_transition_props();
    assert_eq!(fill(&tree, thumb), RED);

    let root = tree.root().unwrap();
    for node in [root, sw, thumb] {
        blinc_layout::binding::unregister_node(node);
    }
}
