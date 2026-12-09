//! A class that a signal turns on or off can change a custom property, the `color` or the
//! `font-size` of a node. The rules that read it, on the node and below it, take the new value
//! and give the old one back when the class goes.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use blinc_core::reactive::{ReactiveGraph, State};
use blinc_core::{Brush, Color};
use blinc_layout::LayoutNodeId;
use blinc_layout::binding::with_registry;
use blinc_layout::css_parser::Stylesheet;
use blinc_layout::div::{Div, div};
use blinc_layout::renderer::RenderTree;

static LOCK: Mutex<()> = Mutex::new(());

fn flag(initial: bool) -> State<bool> {
    let graph = Arc::new(Mutex::new(ReactiveGraph::new()));
    let signal = graph.lock().unwrap().create_signal(initial);
    State::new(signal, graph, Arc::new(AtomicBool::new(false)))
}

struct Scene {
    tree: RenderTree,
    sw: LayoutNodeId,
    inner: LayoutNodeId,
    _guard: std::sync::MutexGuard<'static, ()>,
}

/// A `.sw` that `build` gives its signal classes, holding an `.inner`, which holds a `.leaf`.
fn scene(css: &str, build: impl FnOnce(Div) -> Div) -> Scene {
    let guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let _ = blinc_layout::stateful::take_pending_partial_prop_updates();
    let _ = blinc_layout::stateful::take_pending_subtree_rebuilds();
    with_registry(|_| {});
    let ui = div().w(300.0).h(200.0).child(
        build(div().class("sw").w(100.0).h(50.0)).child(
            div()
                .class("inner")
                .w(60.0)
                .h(30.0)
                .child(div().class("leaf").h(10.0)),
        ),
    );
    let mut tree = RenderTree::from_element(&ui);
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.compute_layout(300.0, 200.0);
    let sw = tree.layout_tree.children(tree.root().unwrap())[0];
    let inner = tree.layout_tree.children(sw)[0];
    Scene {
        tree,
        sw,
        inner,
        _guard: guard,
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        let leaf = self.tree.layout_tree.children(self.inner)[0];
        for node in [self.tree.root().unwrap(), self.sw, self.inner, leaf] {
            blinc_layout::binding::unregister_node(node);
        }
    }
}

impl Scene {
    fn frame(&mut self) {
        let updates = blinc_layout::stateful::take_pending_partial_prop_updates();
        self.tree.apply_partial_property_updates(updates);
        self.tree.apply_all_css_transition_props();
        self.tree.compute_layout(300.0, 200.0);
    }

    fn leaf(&self) -> LayoutNodeId {
        self.tree.layout_tree.children(self.inner)[0]
    }

    fn width(&self, node: LayoutNodeId) -> f32 {
        self.tree.get_absolute_bounds(node).unwrap().width
    }

    fn fill(&self, node: LayoutNodeId) -> Option<(f32, f32, f32)> {
        match &self.tree.get_render_node(node).unwrap().props.background {
            Some(Brush::Solid(c)) => Some((c.r, c.g, c.b)),
            _ => None,
        }
    }
}

const RED: (f32, f32, f32) = (1.0, 0.0, 0.0);
const GREEN: (f32, f32, f32) = (0.0, 1.0, 0.0);

const WIDTH: &str = ".sw { --w: 10px; } .sw.on { --w: 40px; } \
                    .leaf { width: var(--w, 1px); }";

#[test]
fn a_descendant_reads_the_value_a_class_gives_a_custom_property_and_gives_it_back() {
    let on = flag(false);
    let mut s = scene(WIDTH, |d| d.class_when("on", &on));
    assert_eq!(s.width(s.leaf()), 10.0);

    on.set(true);
    s.frame();
    assert_eq!(s.width(s.leaf()), 40.0, "the class gave the value");

    on.set(false);
    s.frame();
    assert_eq!(s.width(s.leaf()), 10.0, "the class went");
}

#[test]
fn a_class_that_holds_from_the_start_can_be_taken_away() {
    let on = flag(true);
    let mut s = scene(WIDTH, |d| d.class_when("on", &on));
    assert_eq!(s.width(s.leaf()), 40.0);

    on.set(false);
    s.frame();
    assert_eq!(s.width(s.leaf()), 10.0);

    on.set(true);
    s.frame();
    assert_eq!(s.width(s.leaf()), 40.0);
}

#[test]
fn the_node_that_gets_the_class_reads_the_value_too() {
    let css = ".sw { --w: 10px; width: var(--w, 1px); } .sw.on { --w: 70px; }";
    let on = flag(false);
    let mut s = scene(css, |d| d.class_when("on", &on));
    assert_eq!(s.width(s.sw), 10.0);

    on.set(true);
    s.frame();
    assert_eq!(s.width(s.sw), 70.0);

    on.set(false);
    s.frame();
    assert_eq!(s.width(s.sw), 10.0);
}

#[test]
fn a_rule_that_reads_a_value_the_class_does_not_change_is_left_alone() {
    let css = ".sw { --w: 10px; --h: 6px; } .sw.on { --w: 40px; } \
               .leaf { width: var(--w, 1px); } .inner { height: var(--h, 1px); }";
    let on = flag(false);
    let mut s = scene(css, |d| d.class_when("on", &on));
    on.set(true);
    s.frame();
    assert_eq!(s.width(s.leaf()), 40.0);
    let inner = s.tree.get_absolute_bounds(s.inner).unwrap();
    assert_eq!(inner.height, 6.0);
}

#[test]
fn the_color_a_class_gives_is_the_one_current_color_reads() {
    let css = ".sw { color: #ff0000; } .sw.on { color: #00ff00; } \
               .leaf { width: 10px; background: currentColor; }";
    let on = flag(false);
    let mut s = scene(css, |d| d.class_when("on", &on));
    assert_eq!(s.fill(s.leaf()), Some(RED));

    on.set(true);
    s.frame();
    assert_eq!(s.fill(s.leaf()), Some(GREEN));

    on.set(false);
    s.frame();
    assert_eq!(s.fill(s.leaf()), Some(RED));
}

#[test]
fn the_font_size_a_class_gives_is_the_one_em_reads() {
    let css = ".sw { font-size: 10px; } .sw.on { font-size: 20px; } .leaf { width: 2em; }";
    let on = flag(false);
    let mut s = scene(css, |d| d.class_when("on", &on));
    assert_eq!(s.width(s.leaf()), 20.0);

    on.set(true);
    s.frame();
    assert_eq!(s.width(s.leaf()), 40.0);

    on.set(false);
    s.frame();
    assert_eq!(s.width(s.leaf()), 20.0);
}

#[test]
fn two_classes_that_set_one_property_leave_the_later_rule_when_one_goes() {
    let css = ".sw { --w: 10px; } .sw.a { --w: 20px; } .sw.b { --w: 30px; } \
               .leaf { width: var(--w, 1px); }";
    let (a, b) = (flag(false), flag(false));
    let mut s = scene(css, |d| d.class_when("a", &a).class_when("b", &b));
    assert_eq!(s.width(s.leaf()), 10.0);

    a.set(true);
    s.frame();
    assert_eq!(s.width(s.leaf()), 20.0);

    b.set(true);
    s.frame();
    assert_eq!(s.width(s.leaf()), 30.0);

    a.set(false);
    s.frame();
    assert_eq!(s.width(s.leaf()), 30.0, "`b` still holds");

    b.set(false);
    s.frame();
    assert_eq!(s.width(s.leaf()), 10.0);
}

#[test]
fn an_attribute_that_follows_a_signal_gives_a_custom_property_too() {
    let css = ".sw { --w: 10px; } .sw:checked { --w: 50px; } .leaf { width: var(--w, 1px); }";
    let on = flag(false);
    let mut s = scene(css, |d| d.attr_when("checked", "", &on));
    assert_eq!(s.width(s.leaf()), 10.0);

    on.set(true);
    s.frame();
    assert_eq!(s.width(s.leaf()), 50.0);

    on.set(false);
    s.frame();
    assert_eq!(s.width(s.leaf()), 10.0);
}

#[test]
fn a_sheet_with_no_custom_property_is_read_as_before() {
    let css = ".sw.on .leaf { width: 33px; }";
    let on = flag(false);
    let mut s = scene(css, |d| d.class_when("on", &on));
    on.set(true);
    s.frame();
    assert_eq!(s.width(s.leaf()), 33.0);
    on.set(false);
    s.frame();
    assert_ne!(s.width(s.leaf()), 33.0);
    let _ = Color::BLACK;
}
