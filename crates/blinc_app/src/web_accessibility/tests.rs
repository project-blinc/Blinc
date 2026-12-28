use super::*;
use blinc_layout::{
    accessibility::AccessibilityLiveRegion, div::div, element::ElementBounds, renderer::RenderTree,
    text::text, tree::StableNodeId,
};

fn semantics(content: blinc_layout::Div) -> Vec<AccessibilityNode> {
    blinc_theme::ThemeState::init_default();
    let mut tree = RenderTree::from_element(&div().size(400.0, 300.0).child(content));
    tree.compute_layout(400.0, 300.0);
    tree.accessibility_nodes()
}

fn field(value: &str, secure: bool) -> AccessibilityNode {
    AccessibilityNode {
        id: StableNodeId::from_raw(7),
        parent: None,
        identifier: None,
        role: AccessibilityRole::TextField,
        label: "Name".into(),
        value: value.into(),
        hint: String::new(),
        placeholder: "Your name".into(),
        bounds: ElementBounds {
            x: 10.0,
            y: 20.0,
            width: 200.0,
            height: 32.0,
        },
        disabled: false,
        selected: false,
        checked: None,
        expanded: None,
        secure,
        focused: false,
        focusable: true,
        modal: false,
        selection: Some([1, 1]),
        range: None,
        live: AccessibilityLiveRegion::default(),
        actions: AccessibilityActions::SET_VALUE | AccessibilityActions::FOCUS,
    }
}

fn attribute<'a>(node: &'a DomNode, name: &str) -> Option<&'a str> {
    node.attributes
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v.as_str())
}

fn mapped(nodes: &[AccessibilityNode]) -> HashMap<u64, DomNode> {
    SemanticDom::default()
        .update(nodes)
        .unwrap()
        .nodes
        .into_iter()
        .collect()
}

#[test]
fn controls_use_native_elements_named_by_their_content() {
    let nodes = semantics(
        div()
            .flex_col()
            .child(
                div()
                    .attr("role", "button")
                    .attr("tabindex", "0")
                    .size(80.0, 32.0)
                    .child(text("Save")),
            )
            .child(
                div()
                    .attr("role", "checkbox")
                    .attr("aria-checked", "true")
                    .attr("aria-label", "Remember me")
                    .size(20.0, 20.0),
            )
            .child(
                div()
                    .attr("role", "switch")
                    .attr("aria-label", "Wi-Fi")
                    .size(40.0, 20.0),
            ),
    );
    let dom = mapped(&nodes);
    let save = &dom[&nodes[0].id.to_raw()];
    assert_eq!(save.tag, "button");
    assert_eq!(save.text, "Save");
    assert_eq!(attribute(save, "aria-label"), None);
    assert_eq!(attribute(save, "tabindex"), Some("0"));
    let remember = &dom[&nodes[1].id.to_raw()];
    assert_eq!((remember.tag, remember.kind), ("input", Some("checkbox")));
    assert_eq!(remember.checked, Some(true));
    assert_eq!(attribute(remember, "aria-label"), Some("Remember me"));
    assert_eq!(attribute(remember, "aria-checked"), None);
    let wifi = &dom[&nodes[2].id.to_raw()];
    assert_eq!(attribute(wifi, "role"), Some("switch"));
    assert_eq!(wifi.checked, Some(false));
}

#[test]
fn a_toggle_button_writes_aria_pressed_and_not_aria_checked() {
    let nodes = semantics(
        div()
            .flex_col()
            .child(
                div()
                    .attr("role", "button")
                    .attr("aria-pressed", "true")
                    .attr("tabindex", "0")
                    .size(80.0, 32.0)
                    .child(text("Bold")),
            )
            .child(
                div()
                    .attr("role", "button")
                    .attr("aria-pressed", "false")
                    .attr("tabindex", "0")
                    .size(80.0, 32.0)
                    .child(text("Italic")),
            ),
    );
    let dom = mapped(&nodes);
    for (node, pressed) in nodes.iter().zip(["true", "false"]) {
        let button = &dom[&node.id.to_raw()];
        assert_eq!(button.tag, "button");
        assert_eq!(attribute(button, "aria-pressed"), Some(pressed));
        assert_eq!(attribute(button, "aria-checked"), None);
    }
}

#[test]
fn bound_text_fields_become_editable_inputs_and_secure_values_stay_masked() {
    let dom = mapped(&[field("Ada", false)]);
    let input = &dom[&7];
    assert!(input.editable());
    assert_eq!(input.kind, Some("text"));
    assert_eq!(input.value.as_deref(), Some("Ada"));
    assert_eq!(input.selection, Some([1, 1]));
    assert_eq!(attribute(input, "placeholder"), Some("Your name"));
    assert!(input.text.is_empty());

    let dom = mapped(&[field("•••", true)]);
    assert_eq!(dom[&7].kind, Some("password"));
    assert_eq!(dom[&7].value.as_deref(), Some("•••"));

    let mut unbound = field("Ada", false);
    unbound.selection = None;
    let dom = mapped(&[unbound]);
    assert!(!dom[&7].editable());
    assert_eq!(attribute(&dom[&7], "role"), Some("textbox"));
    assert_eq!(dom[&7].text, "Ada");
}

#[test]
fn disabled_and_unfocusable_controls_leave_the_tab_order_but_stay_exposed() {
    let nodes = semantics(
        div()
            .flex_col()
            .child(
                div()
                    .attr("role", "button")
                    .attr("tabindex", "0")
                    .attr("aria-disabled", "true")
                    .size(80.0, 32.0)
                    .child(text("Delete")),
            )
            .child(
                div()
                    .attr("role", "tab")
                    .attr("aria-selected", "true")
                    .size(80.0, 32.0)
                    .child(text("General")),
            ),
    );
    let dom = mapped(&nodes);
    let delete = &dom[&nodes[0].id.to_raw()];
    assert_eq!(attribute(delete, "aria-disabled"), Some("true"));
    assert_eq!(attribute(delete, "tabindex"), Some("-1"));
    let tab = &dom[&nodes[1].id.to_raw()];
    assert_eq!(tab.tag, "button");
    assert_eq!(attribute(tab, "role"), Some("tab"));
    assert_eq!(attribute(tab, "aria-selected"), Some("true"));
    assert_eq!(attribute(tab, "tabindex"), Some("-1"));
}

#[test]
fn containers_nest_children_with_parent_relative_rects() {
    let nodes = semantics(
        div()
            .id("dialog")
            .attr("role", "dialog")
            .attr("aria-label", "Edit profile")
            .attr("aria-modal", "true")
            .size(200.0, 150.0)
            .p_px(20.0)
            .child(
                div()
                    .attr("role", "button")
                    .size(80.0, 32.0)
                    .child(text("Save")),
            ),
    );
    let update = SemanticDom::default().update(&nodes).unwrap();
    let dialog = nodes[0].id.to_raw();
    let save = nodes[1].id.to_raw();
    assert!(update.order.contains(&(None, vec![dialog])));
    assert!(update.order.contains(&(Some(dialog), vec![save])));
    let dom: HashMap<_, _> = update.nodes.into_iter().collect();
    assert_eq!(attribute(&dom[&dialog], "role"), Some("dialog"));
    assert_eq!(attribute(&dom[&dialog], "aria-modal"), Some("true"));
    assert_eq!(attribute(&dom[&dialog], "aria-label"), Some("Edit profile"));
    assert!(dom[&dialog].text.is_empty());
    assert_eq!(dom[&save].parent, Some(dialog));
    assert_eq!(dom[&save].rect, [20.0, 20.0, 80.0, 32.0]);
}

#[test]
fn status_messages_are_live_text_so_changes_are_announced() {
    let nodes = semantics(
        div()
            .attr("role", "status")
            .size(200.0, 40.0)
            .child(text("Saved")),
    );
    let dom = mapped(&nodes);
    let status = &dom[&nodes[0].id.to_raw()];
    assert_eq!(attribute(status, "role"), Some("status"));
    assert_eq!(attribute(status, "aria-live"), Some("polite"));
    assert_eq!(attribute(status, "aria-atomic"), Some("true"));
    assert!(status.text.is_empty());
    assert_eq!(dom[&nodes[1].id.to_raw()].text, "Saved");
}

#[test]
fn sliders_expose_numeric_and_text_values() {
    let nodes = semantics(
        div()
            .attr("role", "slider")
            .attr("aria-valuenow", "42")
            .attr("aria-label", "Volume")
            .size(200.0, 20.0),
    );
    let slider = &mapped(&nodes)[&nodes[0].id.to_raw()];
    assert_eq!(slider.tag, "div");
    assert_eq!(attribute(slider, "role"), Some("slider"));
    assert_eq!(attribute(slider, "aria-valuenow"), Some("42"));
    assert_eq!(attribute(slider, "aria-valuetext"), Some("42"));
    assert_eq!(attribute(slider, "aria-label"), Some("Volume"));
}

#[test]
fn unchanged_trees_emit_nothing_and_changes_touch_only_their_node() {
    let mut nodes = semantics(
        div()
            .attr("role", "button")
            .size(80.0, 32.0)
            .child(text("Save")),
    );
    let mut dom = SemanticDom::default();
    dom.update(&nodes).unwrap();
    assert!(dom.update(&nodes).is_none());
    nodes[0].label = "Save changes".into();
    let update = dom.update(&nodes).unwrap();
    assert_eq!(update.nodes.len(), 1);
    assert!(update.removed.is_empty());
    assert!(update.order.is_empty());
    assert_eq!(update.nodes[0].1.text, "Save changes");
}

#[test]
fn role_changes_recreate_the_element_and_removals_reorder_the_parent() {
    let mut nodes = semantics(
        div()
            .flex_col()
            .child(
                div()
                    .attr("role", "button")
                    .size(80.0, 32.0)
                    .child(text("A")),
            )
            .child(
                div()
                    .attr("role", "button")
                    .size(80.0, 32.0)
                    .child(text("B")),
            ),
    );
    let mut dom = SemanticDom::default();
    dom.update(&nodes).unwrap();
    let (a, b) = (nodes[0].id.to_raw(), nodes[1].id.to_raw());
    nodes[0].role = AccessibilityRole::Link;
    let update = dom.update(&nodes).unwrap();
    assert_eq!(update.removed, [a]);
    assert_eq!(update.nodes[0].1.tag, "a");
    assert_eq!(update.order, [(None, vec![a, b])]);
    nodes.remove(0);
    let update = dom.update(&nodes).unwrap();
    assert_eq!(update.removed, [a]);
    assert_eq!(update.order, [(None, vec![b])]);
}

#[test]
fn focus_changes_are_reported_once() {
    let mut nodes = semantics(
        div()
            .attr("role", "button")
            .attr("tabindex", "0")
            .size(80.0, 32.0)
            .child(text("Save")),
    );
    let mut dom = SemanticDom::default();
    dom.update(&nodes).unwrap();
    nodes[0].focused = true;
    let id = nodes[0].id.to_raw();
    let update = dom.update(&nodes).unwrap();
    assert_eq!(update.focus, Some(Some(id)));
    assert!(update.nodes.is_empty());
    assert_eq!(dom.focus(), Some(id));
    assert!(dom.update(&nodes).is_none());
    nodes[0].focused = false;
    assert_eq!(dom.update(&nodes).unwrap().focus, Some(None));
}

#[test]
fn noted_browser_edits_are_not_written_back() {
    let mut dom = SemanticDom::default();
    dom.update(&[field("Ada", false)]).unwrap();
    dom.note_value(7, "Adam".into());
    dom.note_selection(7, [4, 4]);
    let mut edited = field("Adam", false);
    edited.selection = Some([4, 4]);
    assert!(dom.update(&[edited]).is_none());
}

#[test]
fn text_edits_are_minimal_utf16_replacements() {
    let edit = |start, end, text: &str| {
        Some(AccessibilityAction::ReplaceText {
            start,
            end,
            text: text.into(),
        })
    };
    assert_eq!(text_edit("Ada", "Ada"), None);
    assert_eq!(text_edit("Ada", "Adam"), edit(3, 3, "m"));
    assert_eq!(text_edit("Adam", "Am"), edit(1, 3, ""));
    assert_eq!(text_edit("cat", "cut"), edit(1, 2, "u"));
    assert_eq!(text_edit("a🦊b", "ab"), edit(1, 3, ""));
    assert_eq!(text_edit("a🦊", "a🦁"), edit(1, 3, "🦁"));
    assert_eq!(text_edit("🦊🦊", "🦊🦁🦊"), edit(2, 2, "🦁"));
}

#[test]
fn browsers_keep_editing_and_native_activation_keys() {
    let input = &mapped(&[field("Ada", false)])[&7];
    for key in ["a", "Backspace", "ArrowLeft", "Home", " "] {
        assert!(input.owns_key(key), "{key}");
    }
    for key in ["Tab", "Escape", "Enter", "ArrowUp", "ArrowDown"] {
        assert!(!input.owns_key(key), "{key}");
    }
    let nodes = semantics(
        div()
            .flex_col()
            .child(
                div()
                    .attr("role", "button")
                    .size(80.0, 32.0)
                    .child(text("Go")),
            )
            .child(
                div()
                    .attr("role", "checkbox")
                    .attr("aria-label", "Agree")
                    .size(20.0, 20.0),
            ),
    );
    let dom = mapped(&nodes);
    let button = &dom[&nodes[0].id.to_raw()];
    assert!(button.owns_key("Enter") && button.owns_key(" "));
    assert!(!button.owns_key("Tab"));
    let checkbox = &dom[&nodes[1].id.to_raw()];
    assert!(checkbox.owns_key(" ") && !checkbox.owns_key("Enter"));
}

#[test]
fn only_the_focused_control_is_in_the_page_tab_order() {
    let button = |label: &'static str| {
        div()
            .attr("role", "button")
            .attr("tabindex", "0")
            .size(80.0, 32.0)
            .child(text(label))
    };
    let mut nodes = semantics(div().flex_col().child(button("One")).child(button("Two")));
    let (one, two) = (nodes[0].id.to_raw(), nodes[1].id.to_raw());
    let mut dom = SemanticDom::default();
    let first: HashMap<_, _> = dom.update(&nodes).unwrap().nodes.into_iter().collect();
    assert_eq!(attribute(&first[&one], "tabindex"), Some("0"));
    assert_eq!(attribute(&first[&two], "tabindex"), Some("-1"));
    nodes[1].focused = true;
    let update = dom.update(&nodes).unwrap();
    assert_eq!(update.focus, Some(Some(two)));
    let moved: HashMap<_, _> = update.nodes.into_iter().collect();
    assert_eq!(attribute(&moved[&one], "tabindex"), Some("-1"));
    assert_eq!(attribute(&moved[&two], "tabindex"), Some("0"));
}
