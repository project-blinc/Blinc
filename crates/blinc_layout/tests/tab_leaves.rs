//! Tab past the first or last stop, where a host page can take focus.

use blinc_core::context_state::{BlincContextState, HookState};
use blinc_layout::div::{Div, div};
use blinc_layout::event_router::EventRouter;
use blinc_layout::renderer::RenderTree;
use blinc_layout::widgets::overlay::OVERLAY_LAYER_ID;
use std::sync::{Arc, Mutex, Once, atomic::AtomicBool};

static INIT: Once = Once::new();
static LOCK: Mutex<()> = Mutex::new(());

fn init() -> std::sync::MutexGuard<'static, ()> {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    INIT.call_once(|| {
        if !BlincContextState::is_initialized() {
            BlincContextState::init(
                blinc_core::reactive::global_graph(),
                Arc::new(Mutex::new(HookState::new())),
                Arc::new(AtomicBool::new(false)),
            );
        }
        blinc_theme::ThemeState::init_default();
    });
    blinc_layout::widgets::text_input::blur_all_text_inputs();
    guard
}

fn control(id: &str) -> Div {
    div().id(id).size(80.0, 30.0).attr("tabindex", "0")
}

fn scene(content: Div) -> (RenderTree, EventRouter) {
    let mut tree = RenderTree::from_element(&div().size(400.0, 300.0).flex_col().child(content));
    tree.compute_layout(400.0, 300.0);
    (tree, EventRouter::new())
}

fn focus(tree: &RenderTree, router: &mut EventRouter, id: &str) {
    router.focus_via_keyboard(tree.query_by_id(id).unwrap());
}

#[test]
fn only_the_outer_stops_hand_focus_to_the_page() {
    let _guard = init();
    let (tree, mut router) = scene(
        div()
            .flex_col()
            .child(control("first"))
            .child(control("middle"))
            .child(control("last")),
    );
    assert!(!tree.tab_leaves(&router, false));
    focus(&tree, &mut router, "first");
    assert!(tree.tab_leaves(&router, true));
    assert!(!tree.tab_leaves(&router, false));
    focus(&tree, &mut router, "middle");
    assert!(!tree.tab_leaves(&router, true));
    assert!(!tree.tab_leaves(&router, false));
    focus(&tree, &mut router, "last");
    assert!(tree.tab_leaves(&router, false));
    assert!(!tree.tab_leaves(&router, true));
}

#[test]
fn focus_scopes_keep_tab_inside() {
    let _guard = init();
    let (mut tree, mut router) = scene(
        div().flex_col().child(control("outside")).child(
            div().id(OVERLAY_LAYER_ID).size(400.0, 200.0).child(
                div()
                    .id("modal")
                    .size(300.0, 180.0)
                    .attr("data-focus-scope", "dialog")
                    .attr("data-focus-modal", "true")
                    .attr("tabindex", "-1")
                    .child(control("only")),
            ),
        ),
    );
    tree.sync_keyboard_focus(&mut router);
    focus(&tree, &mut router, "only");
    assert!(!tree.tab_leaves(&router, false));
    assert!(!tree.tab_leaves(&router, true));
}

#[test]
fn tab_from_outside_enters_at_the_first_or_last_stop() {
    let _guard = init();
    let (mut tree, mut router) = scene(
        div()
            .flex_col()
            .child(control("first"))
            .child(control("middle"))
            .child(control("last")),
    );
    assert!(tree.handle_navigation_key(&mut router, 9, true));
    assert_eq!(router.focused(), tree.query_by_id("last"));
    router.set_focus(None);
    assert!(tree.handle_navigation_key(&mut router, 9, false));
    assert_eq!(router.focused(), tree.query_by_id("first"));
}
