//! A rule with a pointer or focus state can set a custom property, the `color` or the
//! `font-size`. The rules that read it, on the node and below it, take the new value while the
//! state holds, and give the old one back when it ends.

use blinc_core::Brush;
use blinc_layout::LayoutNodeId;
use blinc_layout::css_parser::Stylesheet;
use blinc_layout::div::div;
use blinc_layout::event_router::EventRouter;
use blinc_layout::renderer::RenderTree;

const RED: (f32, f32, f32) = (1.0, 0.0, 0.0);
const GREEN: (f32, f32, f32) = (0.0, 1.0, 0.0);
const BLUE: (f32, f32, f32) = (0.0, 0.0, 1.0);

struct Scene {
    tree: RenderTree,
    router: EventRouter,
    button: LayoutNodeId,
    dot: LayoutNodeId,
}

/// A 100 by 40 `.btn` holding a `.dot`, and a `.far` beside it, under `css`.
fn scene(css: &str) -> Scene {
    let ui = div()
        .w(400.0)
        .h(300.0)
        .child(
            div()
                .class("btn")
                .w(100.0)
                .h(40.0)
                .child(div().class("dot").w(10.0).h(10.0)),
        )
        .child(div().class("far").w(50.0).h(50.0));
    let mut tree = RenderTree::from_element(&ui);
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.compute_layout(400.0, 300.0);
    let button = tree.layout_tree.children(tree.root().unwrap())[0];
    let dot = tree.layout_tree.children(button)[0];
    Scene {
        tree,
        router: EventRouter::new(),
        button,
        dot,
    }
}

impl Scene {
    /// Move the pointer over the node, or to the empty corner.
    fn point_at(&mut self, node: Option<LayoutNodeId>) {
        let (x, y) = match node {
            Some(node) => {
                let b = self.tree.get_absolute_bounds(node).unwrap();
                (b.x + 2.0, b.y + 2.0)
            }
            None => (390.0, 290.0),
        };
        let _ = self.router.on_mouse_move(&self.tree, x, y);
        self.tree.apply_stylesheet_state_styles(&self.router);
        self.tree.compute_layout(400.0, 300.0);
    }

    fn fill(&self, node: LayoutNodeId) -> Option<(f32, f32, f32)> {
        match &self.tree.get_render_node(node).unwrap().props.background {
            Some(Brush::Solid(c)) => Some((c.r, c.g, c.b)),
            _ => None,
        }
    }

    fn width(&self, node: LayoutNodeId) -> f32 {
        self.tree.get_absolute_bounds(node).unwrap().width
    }
}

#[test]
fn a_rule_below_reads_a_custom_property_that_a_hover_rule_sets() {
    let mut s = scene(".btn:hover { --c: #ff0000; } .dot { background: var(--c, #0000ff); }");
    assert_eq!(s.fill(s.dot), Some(BLUE));

    s.point_at(Some(s.button));
    assert_eq!(
        s.fill(s.dot),
        Some(RED),
        "while the pointer is over the button"
    );

    s.point_at(None);
    assert_eq!(s.fill(s.dot), Some(BLUE), "when it leaves");

    s.point_at(Some(s.button));
    assert_eq!(s.fill(s.dot), Some(RED), "and again");
}

#[test]
fn the_node_with_the_state_reads_it_too() {
    let mut s = scene(".btn { background: var(--c, #0000ff); } .btn:hover { --c: #ff0000; }");
    assert_eq!(s.fill(s.button), Some(BLUE));
    s.point_at(Some(s.button));
    assert_eq!(s.fill(s.button), Some(RED));
    s.point_at(None);
    assert_eq!(s.fill(s.button), Some(BLUE));
}

#[test]
fn a_color_that_a_state_gives_is_the_one_current_color_reads() {
    let mut s = scene(
        ".btn { color: #ff0000; } .btn:hover { color: #00ff00; } \
         .dot { background: currentColor; }",
    );
    assert_eq!(s.fill(s.dot), Some(RED));
    s.point_at(Some(s.button));
    assert_eq!(s.fill(s.dot), Some(GREEN));
    s.point_at(None);
    assert_eq!(s.fill(s.dot), Some(RED));
}

#[test]
fn a_font_size_that_a_state_gives_is_the_one_em_reads() {
    let mut s =
        scene(".btn { font-size: 10px; } .btn:hover { font-size: 20px; } .dot { width: 1em; }");
    assert_eq!(s.width(s.dot), 10.0);
    s.point_at(Some(s.button));
    assert_eq!(s.width(s.dot), 20.0);
    s.point_at(None);
    assert_eq!(s.width(s.dot), 10.0);
}

#[test]
fn a_layout_property_follows_a_state_too() {
    let mut s = scene(".btn:hover { --w: 60px; } .dot { width: var(--w, 10px); }");
    assert_eq!(s.width(s.dot), 10.0);
    s.point_at(Some(s.button));
    assert_eq!(s.width(s.dot), 60.0);
    s.point_at(None);
    assert_eq!(s.width(s.dot), 10.0);
}

#[test]
fn a_rule_that_reads_what_the_state_does_not_change_is_left_alone() {
    let mut s = scene(
        ".btn { --h: 6px; } .btn:hover { --w: 60px; } \
         .dot { width: var(--w, 10px); height: var(--h, 1px); }",
    );
    s.point_at(Some(s.button));
    let b = s.tree.get_absolute_bounds(s.dot).unwrap();
    assert_eq!((b.width, b.height), (60.0, 6.0));
}

#[test]
fn a_state_that_sets_a_value_on_a_descendant_reaches_what_is_below_it() {
    let mut s = scene(".btn:hover .dot { --c: #ff0000; } .dot { background: var(--c, #0000ff); }");
    s.point_at(Some(s.button));
    assert_eq!(s.fill(s.dot), Some(RED));
    s.point_at(None);
    assert_eq!(s.fill(s.dot), Some(BLUE));
}

#[test]
fn a_node_outside_the_state_is_left_alone() {
    let mut s = scene(".btn:hover { --c: #ff0000; } .far { background: var(--c, #0000ff); }");
    let far = s.tree.layout_tree.children(s.tree.root().unwrap())[1];
    s.point_at(Some(s.button));
    assert_eq!(s.fill(far), Some(BLUE));
}

#[test]
fn focus_within_sets_a_value_for_the_rules_below() {
    let mut s =
        scene(".btn:focus-within { --c: #ff0000; } .dot { background: var(--c, #0000ff); }");
    assert_eq!(s.fill(s.dot), Some(BLUE));
    s.router.set_focus(Some(s.dot));
    s.tree.apply_stylesheet_state_styles(&s.router);
    assert_eq!(s.fill(s.dot), Some(RED));
    s.router.set_focus(None);
    s.tree.apply_stylesheet_state_styles(&s.router);
    assert_eq!(s.fill(s.dot), Some(BLUE));
}

#[test]
fn a_sheet_with_no_such_state_rule_is_read_as_before() {
    let mut s = scene(
        ".btn { --c: #ff0000; } .btn:hover { opacity: 0.5; } .dot { background: var(--c, #0000ff); }",
    );
    assert_eq!(s.fill(s.dot), Some(RED));
    s.point_at(Some(s.button));
    assert_eq!(s.fill(s.dot), Some(RED));
}

#[test]
fn a_node_that_the_state_reaches_eases_when_it_has_a_transition() {
    let mut s = scene(
        ".btn:hover { --c: #ff0000; } \
         .dot { background: var(--c, #0000ff); transition: background-color 200ms linear; }",
    );
    s.point_at(Some(s.button));
    s.tree.apply_all_css_transition_props();
    assert_eq!(s.fill(s.dot), Some(BLUE), "the fill jumped");
    for _ in 0..2 {
        s.tree.css_anim_store().lock().unwrap().tick(50.0);
        s.tree.apply_all_css_transition_props();
    }
    let (r, _, b) = s.fill(s.dot).unwrap();
    assert!(
        r > 0.2 && r < 0.8 && b > 0.2 && b < 0.8,
        "half way: {r} {b}"
    );
    for _ in 0..8 {
        s.tree.css_anim_store().lock().unwrap().tick(50.0);
        s.tree.apply_all_css_transition_props();
    }
    assert_eq!(s.fill(s.dot), Some(RED));
}

#[test]
fn a_node_replaced_while_the_state_holds_reads_it_too() {
    let ui = |dot: f32| {
        div().w(400.0).h(300.0).child(
            div()
                .id("btn")
                .class("btn")
                .w(100.0)
                .h(40.0)
                .child(div().id("dot").class("dot").w(dot).h(10.0)),
        )
    };
    let css = ".btn:hover { --c: #ff0000; } .dot { background: var(--c, #0000ff); }";
    let mut tree = RenderTree::from_element(&ui(10.0));
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.compute_layout(400.0, 300.0);
    let mut router = EventRouter::new();
    let btn = tree.query_by_id("btn").unwrap();
    let b = tree.get_absolute_bounds(btn).unwrap();
    let _ = router.on_mouse_move(&tree, b.x + 2.0, b.y + 2.0);
    tree.apply_stylesheet_state_styles(&router);
    let dot = tree.query_by_id("dot").unwrap();
    let fill = |tree: &RenderTree| match &tree.get_render_node(dot).unwrap().props.background {
        Some(Brush::Solid(c)) => Some((c.r, c.g, c.b)),
        _ => None,
    };
    assert_eq!(fill(&tree), Some(RED));

    tree.incremental_update(&ui(20.0));
    tree.restyle_replaced_nodes(Some(&router));
    tree.compute_layout(400.0, 300.0);
    assert_eq!(
        tree.get_bounds(dot).unwrap().width,
        20.0,
        "the dot was replaced"
    );
    assert_eq!(
        fill(&tree),
        Some(RED),
        "while the pointer is still over the button"
    );
}
