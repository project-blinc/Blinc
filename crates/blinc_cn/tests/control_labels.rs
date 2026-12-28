//! A control with a visible label is announced once, named by that label.
//! The label text is not a second stop beside the control.

use crate::common;

use blinc_core::reactive::signal;
use blinc_layout::{
    accessibility::{
        AccessibilityAction, AccessibilityNode, AccessibilityRange, AccessibilityRole,
    },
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

const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6"/></svg>"#;

#[test]
fn a_toggle_is_named_by_its_label_or_its_aria_label() {
    common::guarded(|| {
        let on = signal(false);
        let tree = exposed(div().child(blinc_cn::toggle(on).label("Bold")));
        assert_eq!(named(&tree.accessibility_nodes())[0].1, "Bold");

        // An icon has no text, so the aria label is the whole name.
        let tree = exposed(div().child(blinc_cn::toggle(on).icon(ICON).aria_label("Bold")));
        let nodes = tree.accessibility_nodes();
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].label, "Bold");

        // The aria label wins over the visible text, as it does on the web.
        let tree = exposed(div().child(blinc_cn::toggle(on).label("B").aria_label("Bold")));
        assert_eq!(tree.accessibility_nodes()[0].label, "Bold");
    });
}

#[test]
fn a_toggle_reports_whether_it_is_on() {
    common::guarded(|| {
        let on = signal(false);
        let mut tree = exposed(div().child(blinc_cn::toggle(on).label("Bold")));
        let nodes = tree.accessibility_nodes();
        assert_eq!(
            named(&nodes),
            [(AccessibilityRole::Button, "Bold".to_string())]
        );
        assert_eq!(nodes[0].checked, Some(false));
        assert!(tree.perform_accessibility_action(nodes[0].id, AccessibilityAction::Activate));
        assert!(on.get());
        tree.apply_partial_property_updates(blinc_layout::take_pending_partial_prop_updates());
        assert_eq!(tree.accessibility_nodes()[0].checked, Some(true));
        on.set(false);
        tree.apply_partial_property_updates(blinc_layout::take_pending_partial_prop_updates());
        assert_eq!(tree.accessibility_nodes()[0].checked, Some(false));
    });
}

#[test]
fn a_toggle_group_is_a_group_of_named_radios() {
    common::guarded(|| {
        let choice = signal("left".to_string());
        let mut tree = exposed(
            div().child(
                blinc_cn::toggle_group(choice)
                    .item(blinc_cn::toggle_item("left").label("Left"))
                    .item(
                        blinc_cn::toggle_item("right")
                            .icon(ICON)
                            .aria_label("Right"),
                    ),
            ),
        );
        let nodes = tree.accessibility_nodes();
        assert_eq!(
            named(&nodes),
            [
                (AccessibilityRole::Custom("group"), String::new()),
                (AccessibilityRole::Radio, "Left".to_string()),
                (AccessibilityRole::Radio, "Right".to_string()),
            ]
        );
        assert_eq!(nodes[1].checked, Some(true));
        assert_eq!(nodes[2].checked, Some(false));
        assert!(tree.perform_accessibility_action(nodes[2].id, AccessibilityAction::Activate));
        assert_eq!(choice.get(), "right");
        tree.apply_partial_property_updates(blinc_layout::take_pending_partial_prop_updates());
        let after = tree.accessibility_nodes();
        assert_eq!(after[1].checked, Some(false));
        assert_eq!(after[2].checked, Some(true));
    });
}

#[test]
fn a_number_gauge_is_a_slider_named_by_its_aria_label() {
    common::guarded(|| {
        let level = signal(30.0f64);
        let mut tree = exposed(
            div().child(
                blinc_cn::number_gauge(level)
                    .range(0.0..=100.0)
                    .step(10.0)
                    .format(|n| format!("{n} %"))
                    .aria_label("Volume"),
            ),
        );
        let nodes = tree.accessibility_nodes();
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].role, AccessibilityRole::Slider);
        assert_eq!(nodes[0].label, "Volume");
        assert_eq!(nodes[0].value, "30 %");
        assert_eq!(
            nodes[0].range,
            Some(AccessibilityRange {
                min: 0.0,
                max: 100.0,
                value: 30.0
            })
        );
        let id = nodes[0].id;
        assert!(tree.perform_accessibility_action(id, AccessibilityAction::Increment));
        assert_eq!(level.get(), 40.0);
        assert!(tree.perform_accessibility_action(id, AccessibilityAction::Decrement));
        assert!(tree.perform_accessibility_action(id, AccessibilityAction::Decrement));
        assert_eq!(level.get(), 20.0);
        assert_eq!(tree.accessibility_nodes()[0].value, "20 %");
    });
}

#[test]
fn a_number_gauge_without_an_aria_label_does_not_repeat_its_value_as_a_name() {
    common::guarded(|| {
        let tree = exposed(div().child(blinc_cn::number_gauge(signal(3.0f64)).range(0.0..=10.0)));
        let nodes = tree.accessibility_nodes();
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].label, "");
        assert_eq!(nodes[0].value, "3");
    });
}

#[test]
fn a_disabled_number_gauge_ignores_assistive_adjustments() {
    common::guarded(|| {
        let level = signal(3.0f64);
        let mut tree = exposed(
            div().child(
                blinc_cn::number_gauge(level)
                    .range(0.0..=10.0)
                    .disabled(true),
            ),
        );
        let nodes = tree.accessibility_nodes();
        assert!(nodes[0].disabled);
        assert!(!tree.perform_accessibility_action(nodes[0].id, AccessibilityAction::Increment));
        assert_eq!(level.get(), 3.0);
    });
}

#[test]
fn a_number_range_gauge_is_a_group_of_two_named_sliders() {
    common::guarded(|| {
        let span = signal(2.0f64..=6.0);
        let mut tree = exposed(
            div().child(
                blinc_cn::number_range_gauge(span)
                    .range(0.0..=10.0)
                    .aria_label("Price"),
            ),
        );
        let nodes = tree.accessibility_nodes();
        assert_eq!(
            named(&nodes),
            [
                (AccessibilityRole::Custom("group"), "Price".to_string()),
                (AccessibilityRole::Slider, "Price minimum".to_string()),
                (AccessibilityRole::Slider, "Price maximum".to_string()),
            ]
        );
        assert_eq!(nodes[0].value, "2 – 6");
        assert_eq!(
            (nodes[1].value.as_str(), nodes[2].value.as_str()),
            ("2", "6")
        );
        assert_eq!(nodes[1].parent, Some(nodes[0].id));
        assert_eq!(nodes[2].parent, Some(nodes[0].id));
        let range = |value| {
            Some(AccessibilityRange {
                min: 0.0,
                max: 10.0,
                value,
            })
        };
        assert_eq!((nodes[1].range, nodes[2].range), (range(2.0), range(6.0)));

        // Each grip moves only itself, and they never cross.
        let (lower, upper) = (nodes[1].id, nodes[2].id);
        assert!(tree.perform_accessibility_action(lower, AccessibilityAction::Increment));
        assert_eq!(span.try_get().unwrap(), 3.0..=6.0);
        assert!(tree.perform_accessibility_action(upper, AccessibilityAction::Increment));
        assert_eq!(span.try_get().unwrap(), 3.0..=7.0);
        for _ in 0..5 {
            assert!(tree.perform_accessibility_action(upper, AccessibilityAction::Decrement));
        }
        assert_eq!(span.try_get().unwrap(), 3.0..=3.0);
        let after = tree.accessibility_nodes();
        assert_eq!(after[0].value, "3 – 3");
        assert_eq!(
            (after[1].value.as_str(), after[2].value.as_str()),
            ("3", "3")
        );
    });
}

#[test]
fn a_number_range_gauge_without_a_name_calls_its_grips_minimum_and_maximum() {
    common::guarded(|| {
        let tree = exposed(
            div().child(blinc_cn::number_range_gauge(signal(2.0f64..=6.0)).range(0.0..=10.0)),
        );
        let nodes = tree.accessibility_nodes();
        assert_eq!(
            named(&nodes),
            [
                (AccessibilityRole::Custom("group"), String::new()),
                (AccessibilityRole::Slider, "Minimum".to_string()),
                (AccessibilityRole::Slider, "Maximum".to_string()),
            ]
        );
    });
}

#[test]
fn a_disabled_number_range_gauge_ignores_assistive_adjustments() {
    common::guarded(|| {
        let span = signal(2.0f64..=6.0);
        let mut tree = exposed(
            div().child(
                blinc_cn::number_range_gauge(span)
                    .range(0.0..=10.0)
                    .disabled(true),
            ),
        );
        let nodes = tree.accessibility_nodes();
        assert!(!tree.perform_accessibility_action(nodes[2].id, AccessibilityAction::Increment));
        assert_eq!(span.try_get().unwrap(), 2.0..=6.0);
    });
}

#[test]
fn each_grip_of_a_range_gauge_is_a_tab_stop_and_a_single_gauge_is_one() {
    common::guarded(|| {
        let tree = exposed(
            div().child(blinc_cn::number_range_gauge(signal(2.0f64..=6.0)).range(0.0..=10.0)),
        );
        assert_eq!(tree.tab_stops().len(), 2);
        let tree = exposed(div().child(blinc_cn::number_gauge(signal(2.0f64))));
        assert_eq!(tree.tab_stops().len(), 1);
    });
}
