mod common;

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
        assert_eq!(data.lock().unwrap().value, "Ada");
    });
}
