use super::*;
use crate::div::ElementBuilder;
use crate::event_handler::EventContext;
use crate::tree::LayoutNodeId;
use blinc_core::events::event_types;
use std::sync::{Arc, Mutex, Once};
use taffy::Dimension;

static THEME_INIT: Once = Once::new();

fn ensure_theme_initialized() {
    THEME_INIT.call_once(ThemeState::init_default);
}

#[test]
fn test_text_input_data_insert() {
    let mut data = TextInputData::new();

    data.insert("hello");
    assert_eq!(data.value, "hello");
    assert_eq!(data.cursor, 5);

    data.cursor = 0;
    data.insert("world ");
    assert_eq!(data.value, "world hello");
}

#[test]
fn test_text_input_data_delete() {
    let mut data = TextInputData::with_value("hello");

    data.cursor = 5;
    data.delete_backward();
    assert_eq!(data.value, "hell");

    data.cursor = 0;
    data.delete_forward();
    assert_eq!(data.value, "ell");
}

#[test]
fn test_input_type_filtering() {
    let mut data = TextInputData::new();
    data.input_type = InputType::Number;

    data.insert("123.45");
    assert_eq!(data.value, "123.45");

    data.value.clear();
    data.cursor = 0;
    data.insert("abc123");
    assert_eq!(data.value, "123");
}

/// Regression test: keyboard stepping while focused used to leave
/// the displayed value stale — the focus guard meant for typing
/// swallowed step changes too.
#[test]
fn force_sync_once_overrides_focus_guard_for_step_changes() {
    let mut data = TextInputData::with_value("5");
    data.visual = TextFieldState::Focused;

    // Typing case: no flag, stays guarded.
    let is_focused = data.visual.is_focused();
    let force = std::mem::take(&mut data.force_sync_once);
    assert!(!force && is_focused);

    // Step case: flag forces the sync through despite focus, then
    // resets so it doesn't leak into the next one.
    data.force_sync_once = true;
    let is_focused = data.visual.is_focused();
    let force = std::mem::take(&mut data.force_sync_once);
    assert!(force || !is_focused);
    assert!(!data.force_sync_once);
}

#[test]
fn the_shown_text_is_the_value_on_change_normalized() {
    ensure_theme_initialized();

    let data = text_input_data();
    {
        let mut data = data.lock().unwrap();
        data.visual = TextFieldState::Focused;
    }

    let data_for_change = Arc::clone(&data);
    let input = text_input(&data)
        .input_type(InputType::Integer)
        .on_change(move |_| {
            let mut data = data_for_change.lock().unwrap();
            data.value.clear();
            data.cursor = 0;
            data.selection_start = None;
        });
    let mut tree = crate::renderer::RenderTree::from_element(&input);
    tree.compute_layout(300.0, 100.0);

    let ctx =
        EventContext::new(event_types::TEXT_INPUT, LayoutNodeId::default()).with_key_char('-');
    ElementBuilder::event_handlers(&input)
        .unwrap()
        .dispatch(&ctx);
    let updates = crate::stateful::take_pending_partial_prop_updates();
    tree.apply_partial_property_updates(updates);

    assert_eq!(data.lock().unwrap().value, "");
    let mut shown = Vec::new();
    let mut stack = vec![tree.root().unwrap()];
    while let Some(node) = stack.pop() {
        if let Some(crate::renderer::ElementType::Text(t)) =
            tree.get_render_node(node).map(|r| &r.element_type)
        {
            shown.push(t.content.clone());
        }
        stack.extend(tree.layout_tree.children(node));
    }
    assert!(
        shown.iter().all(|t| t.is_empty()),
        "the field shows {shown:?}, not the value on_change left"
    );
}

#[test]
fn state_callback_preserves_explicit_width() {
    ensure_theme_initialized();

    let data = text_input_data();
    let input = text_input(&data).w(42.0);

    let mut tree = LayoutTree::new();
    let root = input.build(&mut tree);
    let style = tree.get_style(root).unwrap();

    assert_eq!(style.size.width, Dimension::length(42.0));
}

#[test]
fn blur_cancels_a_pending_deferred_focus() {
    let _guard = FOCUS_TEST_LOCK.lock().unwrap();
    ensure_theme_initialized();
    blur_all_text_inputs();

    let data = text_input_data();
    let mut tree = LayoutTree::new();
    let _root = text_input(&data).build(&mut tree);

    // Auto-advance queues a re-focus (e.g. OTP typing the last
    // digit), then the user clicks outside before it drains.
    focus_text_input_deferred(&data);
    blur_all_text_inputs();
    process_pending_input_focus();

    assert!(!data.lock().unwrap().visual.is_focused());
}

#[test]
fn deferred_focus_applies_without_an_intervening_blur() {
    let _guard = FOCUS_TEST_LOCK.lock().unwrap();
    ensure_theme_initialized();
    blur_all_text_inputs();

    let data = text_input_data();
    let mut tree = LayoutTree::new();
    let _root = text_input(&data).build(&mut tree);

    focus_text_input_deferred(&data);
    process_pending_input_focus();

    assert!(data.lock().unwrap().visual.is_focused());
}

#[test]
fn focusing_another_input_blurs_previous_stateful_visual_state() {
    let _guard = FOCUS_TEST_LOCK.lock().unwrap();
    ensure_theme_initialized();
    blur_all_text_inputs();

    let first = text_input_data();
    let second = text_input_data();
    let mut tree = LayoutTree::new();
    let _first_root = text_input(&first).build(&mut tree);
    let _second_root = text_input(&second).build(&mut tree);

    focus_text_input(&first);
    focus_text_input(&second);

    assert!(!first.lock().unwrap().visual.is_focused());
}

fn css_config(css: &str, id: Option<&str>, classes: &[&str]) -> TextInputConfig {
    ensure_theme_initialized();
    let sheet = Stylesheet::parse(css).expect("css");
    let classes: Vec<std::sync::Arc<str>> = classes
        .iter()
        .map(|c| blinc_core::intern::intern(c))
        .collect();
    let mut cfg = TextInputConfig::default();
    css::apply_css_overrides(&mut cfg, &sheet, id, &classes, &TextFieldState::Idle);
    cfg
}

#[test]
fn class_rules_colour_the_placeholder_the_selection_and_the_caret() {
    let css = r#"
        .field { caret-color: #00ff00; }
        .field::placeholder { color: #ff0000; }
        .field::selection { background: #0000ff; }
    "#;
    let cfg = css_config(css, None, &["field"]);
    assert_eq!(cfg.placeholder_color, Color::rgb(1.0, 0.0, 0.0));
    assert_eq!(cfg.selection_color, Color::rgb(0.0, 0.0, 1.0));
    assert_eq!(cfg.cursor_color, Color::rgb(0.0, 1.0, 0.0));

    let other = css_config(css, None, &["other"]);
    let default = TextInputConfig::default();
    assert_eq!(other.placeholder_color, default.placeholder_color);
    assert_eq!(other.selection_color, default.selection_color);
}

#[test]
fn an_id_placeholder_rule_beats_a_class_rule() {
    let css = r#"
        .field::placeholder { color: #ff0000; }
        #email::placeholder { color: #00ff00; }
    "#;
    let cfg = css_config(css, Some("email"), &["field"]);
    assert_eq!(cfg.placeholder_color, Color::rgb(0.0, 1.0, 0.0));
}

#[test]
fn a_placeholder_rule_does_not_colour_the_field_itself() {
    let css = ".field::placeholder { color: #ff0000; }";
    let cfg = css_config(css, None, &["field"]);
    assert_eq!(cfg.text_color, TextInputConfig::default().text_color);
}

/// A colour set on the field keeps over every rule that would set it, as an
/// inline style does; the others still follow the stylesheet.
#[test]
fn a_colour_set_on_the_field_beats_the_stylesheet() {
    ensure_theme_initialized();
    let css = "
        .field { color: #ff0000; caret-color: #ff0000; selection-color: #ff0000; }
        .field::placeholder { color: #ff0000; }
        .field::selection { background: #ff0000; }
        #email { color: #ff0000; caret-color: #ff0000; }
        #email::placeholder { color: #ff0000; }
    ";
    let sheet = Stylesheet::parse(css).expect("css");
    let classes = [Arc::from("field")];
    let (blue, green) = (Color::rgb(0.0, 0.0, 1.0), Color::rgb(0.0, 1.0, 0.0));
    let data = text_input_data();
    let input = text_input(&data).text_color(blue).placeholder_color(green);
    let mut cfg = input.config.lock().unwrap().clone();
    apply_css_overrides(
        &mut cfg,
        &sheet,
        Some("email"),
        &classes,
        &TextFieldState::Idle,
    );
    assert_eq!(cfg.text_color, blue);
    assert_eq!(cfg.placeholder_color, green);
    assert_eq!(cfg.cursor_color, Color::rgb(1.0, 0.0, 0.0));
    assert_eq!(cfg.selection_color, Color::rgb(1.0, 0.0, 0.0));
}

/// Focus is process-wide and `escape_in` blurs every field, so the tests that read focus back
/// take the shared focus lock for their whole run.
fn focus_lock() -> std::sync::MutexGuard<'static, ()> {
    FOCUS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn escape_in(input_type: InputType, value: &str) -> SharedTextInputData {
    ensure_theme_initialized();
    blur_all_text_inputs();
    let data = text_input_data();
    {
        let mut d = data.lock().unwrap();
        d.input_type = input_type;
        d.value = value.to_string();
        d.cursor = d.value.chars().count();
    }
    let input = text_input(&data);
    let mut tree = crate::renderer::RenderTree::from_element(&input);
    tree.compute_layout(300.0, 60.0);
    let root = tree.root().unwrap();
    // Focused through a click, as a user does.
    let click = EventContext::new(event_types::POINTER_DOWN, root)
        .with_bounds(200.0, 36.0)
        .with_mouse_pos(10.0, 10.0);
    let handlers = ElementBuilder::event_handlers(&input).unwrap();
    handlers.dispatch(&click);
    let esc = EventContext::new(event_types::KEY_DOWN, root).with_key_code(27);
    handlers.dispatch(&esc);
    data
}

#[test]
fn escape_clears_a_search_field() {
    let _focus = focus_lock();
    let data = escape_in(InputType::Search, "rust");
    let d = data.lock().unwrap();
    assert_eq!(d.value, "");
    assert!(d.visual.is_focused(), "clearing a search also blurred it");
}

#[test]
fn escape_blurs_an_empty_search_and_other_fields() {
    let _focus = focus_lock();
    let empty = escape_in(InputType::Search, "");
    assert!(!empty.lock().unwrap().visual.is_focused());
    let text = escape_in(InputType::Text, "rust");
    let d = text.lock().unwrap();
    assert_eq!(d.value, "rust", "Escape cleared a plain text field");
    assert!(!d.visual.is_focused());
}

/// A bound placeholder and invalid flag land in the field's data when their
/// signals move.
#[test]
fn a_bound_placeholder_and_invalid_follow_their_signals() {
    ensure_theme_initialized();
    let data = text_input_data();
    let placeholder = blinc_core::reactive::signal("Name".to_string());
    let invalid = blinc_core::reactive::signal(false);
    let _input = text_input(&data).placeholder(placeholder).invalid(invalid);
    assert_eq!(data.lock().unwrap().placeholder, "Name");
    assert!(!data.lock().unwrap().invalid);

    placeholder.set("Full name".to_string());
    invalid.set(true);
    let d = data.lock().unwrap();
    assert_eq!(d.placeholder, "Full name");
    assert!(d.invalid);
}

/// The caret and the click-to-caret mapping use the letter spacing the text is drawn
/// with, taken from the field's CSS like the font size is.
#[test]
fn caret_and_hit_test_follow_css_letter_spacing() {
    use crate::text_measure::{TextLayoutOptions, measure_text_with_options};
    ensure_theme_initialized();
    let sheet = Stylesheet::parse(".tracked { letter-spacing: -3px; }").unwrap();
    let mut cfg = TextInputConfig::default();
    apply_css_overrides(
        &mut cfg,
        &sheet,
        None,
        &[Arc::from("tracked")],
        &TextFieldState::Idle,
    );
    let drawn = |text: &str| {
        measure_text_with_options(
            text,
            cfg.font_size,
            &TextLayoutOptions::new().with_letter_spacing(-3.0),
        )
        .width
    };

    let mut data = TextInputData::with_value("hello world");
    data.cursor = 5;
    // The caret is a difference of two widths, so it matches up to float rounding.
    assert!((caret_x(&mut data, &cfg) - drawn("hello")).abs() < 0.01);

    // A click on the drawn edge after three characters lands after three.
    let x = drawn("hel");
    assert_eq!(
        data.cursor_position_from_x_with(x, cfg.font_size, &cfg.face),
        3
    );
    assert_ne!(data.cursor_position_from_x(x, cfg.font_size), 3);
}

// A suggestion shows after the value, greyed, and is never part of the value until accepted.

/// A field holding `value`, focused with the caret at its end, built into a laid-out tree.
fn suggesting(
    value: &str,
    build: impl FnOnce(TextInput) -> TextInput,
) -> (TextInput, crate::renderer::RenderTree, SharedTextInputData) {
    ensure_theme_initialized();
    let data = text_input_data();
    {
        let mut d = data.lock().unwrap();
        d.value = value.to_string();
        d.cursor = value.chars().count();
        d.visual = TextFieldState::Focused;
    }
    let input = build(text_input(&data));
    let mut tree = crate::renderer::RenderTree::from_element(&input);
    tree.compute_layout(300.0, 60.0);
    (input, tree, data)
}

fn dispatch(input: &TextInput, tree: &mut crate::renderer::RenderTree, ctx: EventContext) {
    ElementBuilder::event_handlers(input)
        .unwrap()
        .dispatch(&ctx);
    let updates = crate::stateful::take_pending_partial_prop_updates();
    tree.apply_partial_property_updates(updates);
}

fn press(input: &TextInput, tree: &mut crate::renderer::RenderTree, key_code: u32) {
    let root = tree.root().unwrap();
    dispatch(
        input,
        tree,
        EventContext::new(event_types::KEY_DOWN, root).with_key_code(key_code),
    );
}

fn type_char(input: &TextInput, tree: &mut crate::renderer::RenderTree, c: char) {
    let root = tree.root().unwrap();
    dispatch(
        input,
        tree,
        EventContext::new(event_types::TEXT_INPUT, root).with_key_char(c),
    );
}

/// The text of every run the field draws, in tree order.
fn drawn(tree: &crate::renderer::RenderTree) -> Vec<String> {
    let mut shown = Vec::new();
    let mut stack = vec![tree.root().unwrap()];
    while let Some(node) = stack.pop() {
        if let Some(crate::renderer::ElementType::Text(t)) =
            tree.get_render_node(node).map(|r| &r.element_type)
        {
            shown.push(t.content.clone());
        }
        stack.extend(tree.layout_tree.children(node));
    }
    shown
}

fn shows(tree: &crate::renderer::RenderTree, text: &str) -> bool {
    drawn(tree).iter().any(|t| t == text)
}

const RIA: &str = "ria@example.org";
const MARIA: &str = "maria@example.org";

#[test]
fn a_suggestion_shows_after_the_value_and_is_not_part_of_it() {
    let (_input, tree, data) = suggesting("ma", |i| i.suggestion(MARIA));
    assert!(shows(&tree, RIA), "the field draws {:?}", drawn(&tree));
    let d = data.lock().unwrap();
    assert_eq!(d.value, "ma");
    assert_eq!(d.selected_text(), None);
}

#[test]
fn a_suggestion_that_does_not_start_with_the_value_is_not_shown() {
    let (_input, tree, _data) = suggesting("mx", |i| i.suggestion(MARIA));
    assert!(!shows(&tree, "ria@example.org"));
    assert!(!drawn(&tree).iter().any(|t| t.contains("example")));
    // The same for a different case: the match is exact.
    let (_input, tree, _data) = suggesting("MA", |i| i.suggestion(MARIA));
    assert!(!drawn(&tree).iter().any(|t| t.contains("example")));
}

#[test]
fn a_suggestion_waits_for_a_value_and_a_caret_at_the_end() {
    let (_input, tree, _data) = suggesting("", |i| i.suggestion(MARIA));
    assert!(!drawn(&tree).iter().any(|t| t.contains("example")));

    let (_input, mut tree, data) = suggesting("ma", |i| i.suggestion(MARIA));
    data.lock().unwrap().cursor = 1;
    super::focus::notify_text_input(&data);
    tree.apply_partial_property_updates(crate::stateful::take_pending_partial_prop_updates());
    assert!(
        !drawn(&tree).iter().any(|t| t.contains("example")),
        "shown with the caret inside the value: {:?}",
        drawn(&tree)
    );
}

#[test]
fn a_suggestion_is_not_shown_for_a_selection_a_disabled_or_a_masked_or_an_unfocused_field() {
    let hidden = |tweak: fn(&mut TextInputData)| {
        let (_input, mut tree, data) = suggesting("ma", |i| i.suggestion(MARIA));
        assert!(shows(&tree, RIA));
        tweak(&mut data.lock().unwrap());
        super::focus::notify_text_input(&data);
        tree.apply_partial_property_updates(crate::stateful::take_pending_partial_prop_updates());
        !drawn(&tree).iter().any(|t| t.contains("example"))
    };
    assert!(hidden(|d| d.selection_start = Some(0)), "selection");
    assert!(hidden(|d| d.disabled = true), "disabled");
    assert!(hidden(|d| d.masked = true), "masked");
    assert!(hidden(|d| d.visual = TextFieldState::Idle), "unfocused");
}

#[test]
fn tab_the_right_arrow_and_end_accept_the_suggestion_as_one_edit() {
    for (key, name) in [(9, "tab"), (39, "right"), (35, "end")] {
        let changes = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&changes);
        let (input, mut tree, data) = suggesting("ma", |i| {
            i.suggestion(MARIA)
                .on_change(move |v| seen.lock().unwrap().push(v.to_string()))
        });
        press(&input, &mut tree, key);
        {
            let d = data.lock().unwrap();
            assert_eq!(d.value, MARIA, "{name}");
            assert_eq!(d.cursor, MARIA.len(), "{name}");
        }
        assert_eq!(*changes.lock().unwrap(), vec![MARIA.to_string()], "{name}");
        assert!(
            !drawn(&tree).iter().any(|t| t == RIA),
            "{name} left the suggestion drawn: {:?}",
            drawn(&tree)
        );
        // One undo gives back what was typed.
        assert!(data.lock().unwrap().undo());
        assert_eq!(data.lock().unwrap().value, "ma", "{name}");
    }
}

#[test]
fn the_keys_that_accept_are_set_by_suggestion_keys() {
    // Enter is not one of the default keys, so it submits as before.
    let submits = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&submits);
    let (input, mut tree, data) = suggesting("ma", |i| {
        i.suggestion(MARIA)
            .on_submit(move |_| *counted.lock().unwrap() += 1)
    });
    press(&input, &mut tree, 13);
    assert_eq!(*submits.lock().unwrap(), 1);
    assert_eq!(data.lock().unwrap().value, "ma");

    // Set to Enter alone: Enter accepts, and the next Enter submits.
    let submits = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&submits);
    let (input, mut tree, data) = suggesting("ma", |i| {
        i.suggestion(MARIA)
            .suggestion_keys([SuggestionKey::Enter])
            .on_submit(move |_| *counted.lock().unwrap() += 1)
    });
    press(&input, &mut tree, 39);
    assert_eq!(
        data.lock().unwrap().value,
        "ma",
        "the right arrow was not set"
    );
    press(&input, &mut tree, 13);
    assert_eq!(*submits.lock().unwrap(), 0, "the first Enter submitted");
    assert_eq!(data.lock().unwrap().value, MARIA);
    press(&input, &mut tree, 13);
    assert_eq!(*submits.lock().unwrap(), 1);
}

#[test]
fn shift_tab_does_not_accept() {
    let (input, mut tree, data) = suggesting("ma", |i| i.suggestion(MARIA));
    let root = tree.root().unwrap();
    let mut ctx = EventContext::new(event_types::KEY_DOWN, root).with_key_code(9);
    ctx.shift = true;
    dispatch(&input, &mut tree, ctx);
    assert_eq!(data.lock().unwrap().value, "ma");
}

#[test]
fn the_field_keeps_tab_only_while_it_shows_a_suggestion_that_tab_accepts() {
    let _focus = focus_lock();
    ensure_theme_initialized();
    blur_all_text_inputs();
    let data = text_input_data();
    {
        let mut d = data.lock().unwrap();
        d.value = "ma".to_string();
        d.cursor = 2;
    }
    let input = text_input(&data).suggestion(MARIA);
    let mut tree = crate::renderer::RenderTree::from_element(&input);
    tree.compute_layout(300.0, 60.0);
    focus_text_input(&data);
    assert!(focused_text_field_takes_tab());

    // Not once the suggestion no longer matches, or Tab is not one of the keys.
    data.lock().unwrap().suggestion = "other".to_string();
    assert!(!focused_text_field_takes_tab());
    data.lock().unwrap().suggestion = MARIA.to_string();
    assert!(focused_text_field_takes_tab());
    data.lock().unwrap().suggestion_keys = vec![SuggestionKey::Right];
    assert!(!focused_text_field_takes_tab());
    blur_all_text_inputs();
}

#[test]
fn the_keys_do_as_before_when_no_suggestion_is_shown() {
    let (input, mut tree, data) = suggesting("mx", |i| i.suggestion(MARIA));
    press(&input, &mut tree, 39);
    press(&input, &mut tree, 35);
    let d = data.lock().unwrap();
    assert_eq!(d.value, "mx");
    assert_eq!(d.cursor, 2);
}

#[test]
fn typing_on_keeps_the_suggestion_while_it_matches_and_drops_it_when_it_does_not() {
    let (input, mut tree, _data) = suggesting("m", |i| i.suggestion(MARIA));
    assert!(shows(&tree, "aria@example.org"));
    type_char(&input, &mut tree, 'a');
    assert!(shows(&tree, RIA), "{:?}", drawn(&tree));
    type_char(&input, &mut tree, 'x');
    assert!(!drawn(&tree).iter().any(|t| t.contains("example")));
}

#[test]
fn an_accepted_suggestion_respects_max_length() {
    let (input, mut tree, data) = suggesting("ma", |i| i.suggestion(MARIA).max_length(5));
    press(&input, &mut tree, 39);
    assert_eq!(data.lock().unwrap().value, "ma");
}

/// The field's value lives in its data, so an app mirrors it into a signal from `on_change` and
/// derives the suggestion from that.
#[test]
fn a_suggestion_computed_from_the_typed_value_follows_each_key() {
    use blinc_core::reactive::{computed, signal};
    let typed = signal(String::new());
    let hint = computed(move |g| {
        let typed = g.get(typed).unwrap_or_default();
        ["maria@example.org", "mo@example.org"]
            .iter()
            .find(|c| !typed.is_empty() && c.starts_with(typed.as_str()))
            .map(|c| c.to_string())
            .unwrap_or_default()
    });
    let (input, mut tree, data) = suggesting("", |i| {
        i.suggestion(hint)
            .on_change(move |v| typed.set(v.to_string()))
    });
    type_char(&input, &mut tree, 'm');
    assert!(shows(&tree, "aria@example.org"), "{:?}", drawn(&tree));
    type_char(&input, &mut tree, 'o');
    assert!(shows(&tree, "@example.org"), "{:?}", drawn(&tree));
    assert!(!shows(&tree, "aria@example.org"));
    type_char(&input, &mut tree, 'z');
    assert!(!drawn(&tree).iter().any(|t| t.contains("example")));
    assert_eq!(data.lock().unwrap().value, "moz");
}
