mod common;

use blinc_core::reactive::signal;
use blinc_layout::{
    accessibility::{AccessibilityAction, AccessibilityRole},
    div::div,
    event_router::{EventRouter, MouseButton},
    renderer::RenderTree,
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn assistive_activation_submits_once_with_the_same_result_as_a_tap() {
    common::guarded(|| {
        common::init();
        let name = signal("Ada".to_string());
        let checked = signal(true);
        let volume = signal(55.0f32);
        let calls = Arc::new(AtomicUsize::new(0));
        let result = Arc::new(Mutex::new(String::new()));
        let (counter, record) = (calls.clone(), result.clone());
        let mut tree = RenderTree::from_element(&div().w(300.0).h(100.0).child(
            blinc_cn::button("Submit").on_click(move |_| {
                counter.fetch_add(1, Ordering::SeqCst);
                *record.lock().unwrap() =
                    format!("{}, {}, {:.0}", name.get(), checked.get(), volume.get());
            }),
        ));
        tree.compute_layout(300.0, 100.0);
        let submit = tree
            .accessibility_nodes()
            .into_iter()
            .find(|n| n.role == AccessibilityRole::Button && n.label == "Submit")
            .expect("Submit is exposed as a button");
        let mut router = EventRouter::new();

        let b = submit.bounds;
        let (x, y) = (b.x + b.width / 2.0, b.y + b.height / 2.0);
        let mut events = router.on_mouse_move(&tree, x, y);
        events.extend(router.on_mouse_down(&tree, x, y, MouseButton::Left));
        events.extend(router.on_mouse_up(&tree, x, y, MouseButton::Left));
        for (node, event) in events {
            tree.dispatch_event(node, event, x, y);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let tapped = std::mem::take(&mut *result.lock().unwrap());
        assert_eq!(tapped, "Ada, true, 55");

        assert!(tree.perform_accessibility_action_with_router(
            &mut router,
            submit.id,
            AccessibilityAction::Activate,
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(*result.lock().unwrap(), tapped);
    });
}

#[test]
fn a_disabled_button_refuses_assistive_activation() {
    common::guarded(|| {
        common::init();
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let mut tree = RenderTree::from_element(
            &div().w(300.0).h(100.0).child(
                blinc_cn::button("Unavailable")
                    .disabled(true)
                    .on_click(move |_| {
                        counter.fetch_add(1, Ordering::SeqCst);
                    }),
            ),
        );
        tree.compute_layout(300.0, 100.0);
        let id = tree.accessibility_nodes()[0].id;
        let mut router = EventRouter::new();
        assert!(!tree.perform_accessibility_action_with_router(
            &mut router,
            id,
            AccessibilityAction::Activate,
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    });
}

#[test]
fn the_submitted_result_is_polite_live_text_that_follows_its_signal() {
    use blinc_layout::{accessibility::AccessibilityLive, binding::IntoReactive, text::Text};
    common::guarded(|| {
        common::init();
        let result = signal("Not submitted".to_string());
        let mut tree = RenderTree::from_element(
            &div().w(300.0).h(100.0).child(
                div()
                    .attr("aria-live", "polite")
                    .child(Text::bound(result.into_reactive())),
            ),
        );
        tree.compute_layout(300.0, 100.0);
        let text = |tree: &RenderTree| {
            tree.accessibility_nodes()
                .into_iter()
                .find(|n| n.role == AccessibilityRole::Text)
                .expect("the result is exposed as text")
        };
        let before = text(&tree);
        assert_eq!(before.label, "Not submitted");
        assert_eq!(before.live.priority, AccessibilityLive::Polite);

        result.set("Submitted: Ada, checked, 55".to_string());
        tree.apply_partial_property_updates(blinc_layout::take_pending_partial_prop_updates());
        let after = text(&tree);
        assert_eq!(after.id, before.id);
        assert_eq!(after.label, "Submitted: Ada, checked, 55");
    });
}
