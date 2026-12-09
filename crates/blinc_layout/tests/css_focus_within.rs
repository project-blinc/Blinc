//! `:focus-within` matches an element that has the focus or has a descendant that has it.

use blinc_core::Brush;
use blinc_layout::LayoutNodeId;
use blinc_layout::css_parser::Stylesheet;
use blinc_layout::div::div;
use blinc_layout::event_router::EventRouter;
use blinc_layout::renderer::RenderTree;

struct Scene {
    tree: RenderTree,
    router: EventRouter,
    outer: LayoutNodeId,
    inner: LayoutNodeId,
    field: LayoutNodeId,
    other: LayoutNodeId,
}

/// An `.outer` that holds an `.inner` that holds a `.field`, and an unrelated `.other`.
fn scene(css: &str) -> Scene {
    let ui = div()
        .w(400.0)
        .h(300.0)
        .child(
            div().class("outer").w(200.0).h(100.0).child(
                div()
                    .class("inner")
                    .w(100.0)
                    .h(50.0)
                    .child(div().class("field").w(40.0).h(20.0)),
            ),
        )
        .child(div().class("other").w(50.0).h(50.0));
    let mut tree = RenderTree::from_element(&ui);
    tree.set_stylesheet(Stylesheet::parse(css).expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.compute_layout(400.0, 300.0);
    let root = tree.root().unwrap();
    let kids = tree.layout_tree.children(root);
    let (outer, other) = (kids[0], kids[1]);
    let inner = tree.layout_tree.children(outer)[0];
    let field = tree.layout_tree.children(inner)[0];
    Scene {
        tree,
        router: EventRouter::new(),
        outer,
        inner,
        field,
        other,
    }
}

impl Scene {
    fn focus(&mut self, node: Option<LayoutNodeId>) {
        self.router.set_focus(node);
        self.tree.apply_stylesheet_state_styles(&self.router);
    }

    fn painted(&self, node: LayoutNodeId) -> bool {
        matches!(
            self.tree
                .get_render_node(node)
                .and_then(|n| n.props.background.as_ref()),
            Some(Brush::Solid(_))
        )
    }
}

#[test]
fn an_element_matches_while_a_descendant_has_the_focus() {
    let mut s = scene(".outer:focus-within { background: #ff0000; }");
    assert!(!s.painted(s.outer), "nothing has the focus");

    let field = s.field;
    s.focus(Some(field));
    assert!(s.painted(s.outer), "the focus is two levels down");
    assert!(
        !s.painted(s.field),
        "the element that has the focus is no match for `.outer`"
    );
    assert!(!s.painted(s.other));

    s.focus(None);
    assert!(
        !s.painted(s.outer),
        "the rule stops matching when the focus leaves"
    );
}

#[test]
fn an_element_matches_while_it_has_the_focus_itself() {
    let mut s = scene(".inner:focus-within { background: #ff0000; }");
    let inner = s.inner;
    s.focus(Some(inner));
    assert!(s.painted(s.inner));
}

#[test]
fn every_ancestor_of_the_focus_matches_and_no_other_element_does() {
    let mut s = scene(
        ".outer:focus-within, .inner:focus-within, .other:focus-within { background: #ff0000; }",
    );
    let field = s.field;
    s.focus(Some(field));
    assert!(s.painted(s.outer) && s.painted(s.inner));
    assert!(!s.painted(s.other));

    let other = s.other;
    s.focus(Some(other));
    assert!(!s.painted(s.outer) && !s.painted(s.inner));
    assert!(s.painted(s.other));
}

#[test]
fn a_rule_about_a_descendant_of_the_focused_container_applies() {
    let mut s = scene(".outer:focus-within .field { background: #ff0000; }");
    assert!(!s.painted(s.field));
    let field = s.field;
    s.focus(Some(field));
    assert!(s.painted(s.field));
    s.focus(None);
    assert!(!s.painted(s.field));
}
