use crate::common;

use blinc_layout::{
    accessibility::{AccessibilityAction, AccessibilityRole},
    div::div,
    event_router::EventRouter,
    ime::ImeEdit,
    renderer::RenderTree,
    widgets::text_input::{process_pending_input_focus, text_input_data},
};

#[test]
fn assistive_focus_opens_the_ime_session_and_edits_keep_the_field_identity() {
    common::guarded(|| {
        common::init();
        let data = text_input_data();
        let mut tree = RenderTree::from_element(
            &div().w(300.0).h(200.0).child(
                blinc_cn::input(&data)
                    .label("Name")
                    .placeholder("Your name"),
            ),
        );
        tree.compute_layout(300.0, 200.0);
        let field = |tree: &RenderTree| {
            tree.accessibility_nodes()
                .into_iter()
                .find(|n| n.role == AccessibilityRole::TextField)
                .expect("Name is exposed as a text field")
        };
        let name = field(&tree);
        assert_eq!(name.label, "Name");
        assert!(name.actions.supports(&AccessibilityAction::Focus));
        assert!(!name.focused);
        assert!(tree.ime_snapshot().is_none());

        let mut router = EventRouter::new();
        assert!(tree.perform_accessibility_action_with_router(
            &mut router,
            name.id,
            AccessibilityAction::Focus,
        ));
        process_pending_input_focus();
        let session = tree
            .ime_snapshot()
            .expect("focus starts a keyboard session");
        assert_eq!(session.id, name.id);
        assert!(field(&tree).focused);

        let mut edit = session.content.edit;
        for text in ["Ad", "Ada"] {
            edit = ImeEdit {
                sequence: edit.sequence + 1,
                text: text.into(),
                selection: [text.len(); 2],
                composing: None,
                ..edit
            };
            assert!(tree.apply_ime_edit(name.id, &edit));
            let after = field(&tree);
            assert_eq!(after.id, name.id);
            assert_eq!(after.value, text);
            assert_eq!(tree.ime_snapshot().unwrap().id, name.id);
        }
        assert!(tree.perform_accessibility_action_with_router(
            &mut router,
            name.id,
            AccessibilityAction::SetSelection { start: 3, end: 1 },
        ));
        assert_eq!(field(&tree).selection, Some([3, 1]));
        {
            let data = data.lock().unwrap();
            assert_eq!(data.selection_start, Some(3));
            assert_eq!(data.cursor, 1);
        }
        assert!(!tree.perform_accessibility_action_with_router(
            &mut router,
            name.id,
            AccessibilityAction::ReplaceText {
                start: 3,
                end: 1,
                text: "x".into(),
            },
        ));
        assert_eq!(data.lock().unwrap().value, "Ada");
    });
}

/// The labels of every exposed node, in reading order.
fn exposed_labels(tree: &RenderTree) -> Vec<(AccessibilityRole, String)> {
    tree.accessibility_nodes()
        .into_iter()
        .map(|n| (n.role, n.label))
        .collect()
}

/// The field carries the label as its name, so the visible label is not a
/// second stop for a screen reader.
#[test]
fn the_label_is_announced_once_as_the_name_of_the_field() {
    common::guarded(|| {
        common::init();
        let data = text_input_data();
        let mut tree = RenderTree::from_element(
            &div()
                .w(300.0)
                .h(200.0)
                .child(blinc_cn::input(&data).label("Message")),
        );
        tree.compute_layout(300.0, 200.0);
        let exposed = exposed_labels(&tree);
        let named: Vec<_> = exposed.iter().filter(|(_, l)| l == "Message").collect();
        assert_eq!(named.len(), 1, "exposed: {exposed:?}");
        assert_eq!(named[0].0, AccessibilityRole::TextField);
    });
}

/// A required field keeps its asterisk for assistive technology; only the
/// duplicate of the field's name is hidden.
#[test]
fn a_required_label_still_exposes_its_asterisk() {
    common::guarded(|| {
        common::init();
        let data = text_input_data();
        let mut tree = RenderTree::from_element(
            &div()
                .w(300.0)
                .h(200.0)
                .child(blinc_cn::input(&data).label("Message").required()),
        );
        tree.compute_layout(300.0, 200.0);
        let exposed = exposed_labels(&tree);
        let named: Vec<_> = exposed.iter().filter(|(_, l)| l == "Message").collect();
        assert_eq!(named.len(), 1, "exposed: {exposed:?}");
        assert!(
            exposed.iter().any(|(_, l)| l == "*"),
            "exposed: {exposed:?}"
        );
    });
}

/// A label with no input beside it is still plain text for a screen reader.
#[test]
fn a_standalone_label_is_still_exposed() {
    common::guarded(|| {
        common::init();
        let mut tree =
            RenderTree::from_element(&div().w(300.0).h(200.0).child(blinc_cn::label("Standalone")));
        tree.compute_layout(300.0, 200.0);
        let exposed = exposed_labels(&tree);
        assert!(
            exposed.iter().any(|(_, l)| l == "Standalone"),
            "exposed: {exposed:?}"
        );
    });
}
