//! A control with a visible label is announced once, named by that label.
//! The label text is not a second stop beside the control.

use crate::common;

use blinc_core::reactive::signal;
use blinc_layout::{
    accessibility::{AccessibilityAction, AccessibilityNode, AccessibilityRole},
    css_parser::Stylesheet,
    div::{Div, div},
    renderer::RenderTree,
    widgets::text_area::text_area_state,
};

fn exposed(content: Div) -> RenderTree {
    common::init();
    let mut tree = RenderTree::from_element(&div().w(400.0).h(300.0).child(content));
    // The pass a page makes over its stylesheet also sets the initial state
    // of `checked` on the nodes.
    tree.set_stylesheet(Stylesheet::parse("a {}").expect("css"));
    tree.apply_stylesheet_layout_overrides();
    tree.apply_stylesheet_base_styles();
    tree.compute_layout(400.0, 300.0);
    tree
}

fn named(nodes: &[AccessibilityNode]) -> Vec<(AccessibilityRole, String)> {
    nodes.iter().map(|n| (n.role, n.label.clone())).collect()
}

#[test]
fn a_textarea_is_named_by_its_label_once() {
    common::guarded(|| {
        let state = text_area_state();
        let tree = exposed(div().child(blinc_cn::textarea(&state).label("Notes")));
        let nodes = tree.accessibility_nodes();
        assert_eq!(
            named(&nodes),
            [(AccessibilityRole::TextField, "Notes".to_string())]
        );
    });
}

#[test]
fn a_required_textarea_keeps_the_asterisk_in_its_name() {
    common::guarded(|| {
        let state = text_area_state();
        let tree = exposed(div().child(blinc_cn::textarea(&state).label("Notes").required()));
        let nodes = tree.accessibility_nodes();
        assert_eq!(
            named(&nodes),
            [(AccessibilityRole::TextField, "Notes *".to_string())]
        );
    });
}

#[test]
fn a_switch_is_one_named_control_that_toggles() {
    common::guarded(|| {
        let on = signal(false);
        let mut tree = exposed(div().child(blinc_cn::switch(on).label("Wifi")));
        let nodes = tree.accessibility_nodes();
        assert_eq!(
            named(&nodes),
            [(AccessibilityRole::Switch, "Wifi".to_string())]
        );
        assert_eq!(nodes[0].checked, Some(false));
        assert!(tree.perform_accessibility_action(nodes[0].id, AccessibilityAction::Activate));
        assert!(on.get());
        tree.apply_partial_property_updates(blinc_layout::take_pending_partial_prop_updates());
        assert_eq!(tree.accessibility_nodes()[0].checked, Some(true));
    });
}

#[test]
fn a_radio_group_names_its_options_and_itself() {
    common::guarded(|| {
        let choice = signal("small".to_string());
        let mut tree = exposed(
            div().child(
                blinc_cn::radio_group(choice)
                    .label("Size")
                    .option("small", "Small")
                    .option("large", "Large"),
            ),
        );
        let nodes = tree.accessibility_nodes();
        assert_eq!(
            named(&nodes),
            [
                (AccessibilityRole::Custom("group"), "Size".to_string()),
                (AccessibilityRole::Radio, "Small".to_string()),
                (AccessibilityRole::Radio, "Large".to_string()),
            ]
        );
        assert_eq!(nodes[1].checked, Some(true));
        assert_eq!(nodes[2].checked, Some(false));
        assert!(tree.perform_accessibility_action(nodes[2].id, AccessibilityAction::Activate));
        assert_eq!(choice.get(), "large");
        tree.apply_partial_property_updates(blinc_layout::take_pending_partial_prop_updates());
        let after = tree.accessibility_nodes();
        assert_eq!(after[1].checked, Some(false));
        assert_eq!(after[2].checked, Some(true));
    });
}

#[test]
fn a_radio_group_without_a_label_has_no_group() {
    common::guarded(|| {
        let tree = exposed(
            div().child(
                blinc_cn::radio_group(signal(String::new()))
                    .option("small", "Small")
                    .option("large", "Large"),
            ),
        );
        let nodes = tree.accessibility_nodes();
        assert_eq!(
            named(&nodes),
            [
                (AccessibilityRole::Radio, "Small".to_string()),
                (AccessibilityRole::Radio, "Large".to_string()),
            ]
        );
    });
}

#[test]
fn a_select_is_named_by_its_label_and_its_value() {
    common::guarded(|| {
        let value = signal(String::new());
        let mut tree =
            exposed(div().child(blinc_cn::select(value).label("Fruit").option("a", "Apple")));
        let nodes = tree.accessibility_nodes();
        assert_eq!(
            named(&nodes),
            [(AccessibilityRole::Button, "Fruit Select...".to_string())]
        );
        value.set("a".to_string());
        tree.apply_partial_property_updates(blinc_layout::take_pending_partial_prop_updates());
        tree.process_pending_subtree_rebuilds();
        tree.compute_layout(400.0, 300.0);
        let nodes = tree.accessibility_nodes();
        assert_eq!(
            named(&nodes),
            [(AccessibilityRole::Button, "Fruit Apple".to_string())]
        );
    });
}

#[test]
fn a_combobox_is_named_by_its_label_and_its_value() {
    common::guarded(|| {
        let value = signal(String::new());
        let tree =
            exposed(div().child(blinc_cn::combobox(value).label("City").option("a", "Oslo")));
        let nodes = tree.accessibility_nodes();
        assert_eq!(
            named(&nodes),
            [(AccessibilityRole::Button, "City Search...".to_string())]
        );
    });
}
