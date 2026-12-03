use super::*;
use crate::event_handler::EventContext;
use crate::widgets::suggestion::SuggestionKey;
use blinc_core::events::event_types;

/// An area holding `text`, focused with the caret at `line` and `column`, built into a laid-out
/// tree. The suggestion starts where the caret is when `build` sets it.
fn suggesting_at(
    text: &str,
    line: usize,
    column: usize,
    build: impl FnOnce(TextArea) -> TextArea,
) -> (TextArea, crate::renderer::RenderTree, SharedTextAreaState) {
    blinc_theme::ThemeState::init_default();
    let state = text_area_state();
    {
        let mut d = state.lock().unwrap();
        d.set_value(text);
        d.cursor = TextPosition::new(line, column);
        d.selection_start = None;
        d.visual = TextFieldState::Focused;
    }
    let area = build(text_area(&state));
    let mut tree = crate::renderer::RenderTree::from_element(&area);
    tree.compute_layout(320.0, 240.0);
    (area, tree, state)
}

/// The caret at the end of the text.
fn suggesting(
    text: &str,
    build: impl FnOnce(TextArea) -> TextArea,
) -> (TextArea, crate::renderer::RenderTree, SharedTextAreaState) {
    let line = text.matches('\n').count();
    let column = text.rsplit('\n').next().unwrap_or("").chars().count();
    suggesting_at(text, line, column, build)
}

fn dispatch(area: &TextArea, tree: &mut crate::renderer::RenderTree, ctx: EventContext) {
    area.event_handlers().unwrap().dispatch(&ctx);
    tree.apply_partial_property_updates(crate::stateful::take_pending_partial_prop_updates());
}

fn press(area: &TextArea, tree: &mut crate::renderer::RenderTree, key_code: u32) {
    let root = tree.root().unwrap();
    dispatch(
        area,
        tree,
        EventContext::new(event_types::KEY_DOWN, root).with_key_code(key_code),
    );
}

fn type_char(area: &TextArea, tree: &mut crate::renderer::RenderTree, c: char) {
    let root = tree.root().unwrap();
    dispatch(
        area,
        tree,
        EventContext::new(event_types::TEXT_INPUT, root).with_key_char(c),
    );
}

/// Show or hide what the field draws after the state changed.
fn refresh(tree: &mut crate::renderer::RenderTree, state: &SharedTextAreaState) {
    notify_text_area(state);
    tree.apply_partial_property_updates(crate::stateful::take_pending_partial_prop_updates());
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
        // The children go on the stack last first, so they come off in order.
        stack.extend(tree.layout_tree.children(node).into_iter().rev());
    }
    shown
}

fn shows(tree: &crate::renderer::RenderTree, text: &str) -> bool {
    drawn(tree).iter().any(|t| t == text)
}

fn position(tree: &crate::renderer::RenderTree, text: &str) -> usize {
    drawn(tree)
        .iter()
        .position(|t| t == text)
        .unwrap_or_else(|| panic!("{text:?} is not drawn: {:?}", drawn(tree)))
}

const CALL: &str = "compute(1)";

#[test]
fn a_suggestion_shows_after_the_text_and_is_not_part_of_it() {
    let (_area, tree, state) = suggesting("let x = ", |a| a.suggestion(CALL));
    assert!(shows(&tree, CALL), "the field draws {:?}", drawn(&tree));
    let d = state.lock().unwrap();
    assert_eq!(d.value(), "let x = ");
    assert_eq!(d.selected_text(), None);
}

#[test]
fn the_later_lines_of_a_suggestion_take_rows_under_the_caret_and_push_the_text_down() {
    let (_area, tree, state) = suggesting_at("fn main() {\nlast", 0, 11, |a| {
        a.suggestion("\n    run();\n}")
    });
    let (head, run, close, last) = (
        position(&tree, "fn main() {"),
        position(&tree, "    run();"),
        position(&tree, "}"),
        position(&tree, "last"),
    );
    assert!(
        head < run && run < close && close < last,
        "order: {:?}",
        drawn(&tree)
    );
    assert_eq!(state.lock().unwrap().value(), "fn main() {\nlast");
}

#[test]
fn typing_the_start_of_a_suggestion_shortens_it() {
    let (area, mut tree, state) = suggesting("let x = ", |a| a.suggestion(CALL));
    type_char(&area, &mut tree, 'c');
    type_char(&area, &mut tree, 'o');
    assert!(shows(&tree, "mpute(1)"), "{:?}", drawn(&tree));
    assert!(!shows(&tree, CALL));
    assert_eq!(state.lock().unwrap().value(), "let x = co");
    // Typing all of it leaves nothing to show.
    for c in "mpute(1)".chars() {
        type_char(&area, &mut tree, c);
    }
    let runs: Vec<String> = drawn(&tree).into_iter().filter(|t| !t.is_empty()).collect();
    assert_eq!(runs, ["let x = compute(1)"]);
}

#[test]
fn typing_something_else_hides_it_and_deleting_it_brings_it_back() {
    let (area, mut tree, _state) = suggesting("let x = ", |a| a.suggestion(CALL));
    type_char(&area, &mut tree, 'z');
    assert!(!drawn(&tree).iter().any(|t| t.contains("compute")));
    press(&area, &mut tree, 8);
    assert!(shows(&tree, CALL), "{:?}", drawn(&tree));
}

#[test]
fn a_move_or_an_edit_in_front_hides_it() {
    let (_area, mut tree, state) = suggesting("let x = ", |a| a.suggestion(CALL));
    assert!(shows(&tree, CALL));
    state.lock().unwrap().cursor = TextPosition::new(0, 3);
    refresh(&mut tree, &state);
    assert!(!drawn(&tree).iter().any(|t| t.contains("compute")));

    let (_area, mut tree, state) = suggesting("let x = ", |a| a.suggestion(CALL));
    {
        let mut d = state.lock().unwrap();
        d.lines[0] = "let y = ".to_string();
    }
    refresh(&mut tree, &state);
    assert!(!drawn(&tree).iter().any(|t| t.contains("compute")));
}

#[test]
fn a_suggestion_is_not_shown_for_a_selection_a_disabled_or_an_unfocused_or_an_empty_field() {
    let hidden = |tweak: fn(&mut TextAreaState)| {
        let (_area, mut tree, state) = suggesting("let x = ", |a| a.suggestion(CALL));
        assert!(shows(&tree, CALL));
        tweak(&mut state.lock().unwrap());
        refresh(&mut tree, &state);
        !drawn(&tree).iter().any(|t| t.contains("compute"))
    };
    assert!(
        hidden(|d| d.selection_start = Some(TextPosition::new(0, 2))),
        "selection"
    );
    assert!(hidden(|d| d.disabled = true), "disabled");
    assert!(hidden(|d| d.visual = TextFieldState::Idle), "unfocused");

    let (_area, tree, _state) = suggesting("", |a| a.suggestion(CALL));
    assert!(
        !drawn(&tree).iter().any(|t| t.contains("compute")),
        "an empty field shows its placeholder"
    );
}

#[test]
fn tab_the_right_arrow_and_end_accept_the_suggestion_as_one_edit() {
    for (key, name) in [(9, "tab"), (39, "right"), (35, "end")] {
        let changes = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = Arc::clone(&changes);
        let (area, mut tree, state) = suggesting("let x = ", |a| {
            a.suggestion(CALL)
                .on_change(move |v| seen.lock().unwrap().push(v.to_string()))
        });
        press(&area, &mut tree, key);
        {
            let d = state.lock().unwrap();
            assert_eq!(d.value(), "let x = compute(1)", "{name}");
            assert_eq!(d.cursor, TextPosition::new(0, 18), "{name}");
        }
        assert_eq!(
            *changes.lock().unwrap(),
            vec!["let x = compute(1)".to_string()],
            "{name}"
        );
        assert!(!shows(&tree, CALL), "{name}: {:?}", drawn(&tree));
    }
}

#[test]
fn accepting_a_suggestion_of_several_lines_puts_in_every_line() {
    let (area, mut tree, state) = suggesting("fn main() {", |a| a.suggestion("\n    run();\n}"));
    press(&area, &mut tree, 9);
    let d = state.lock().unwrap();
    assert_eq!(d.value(), "fn main() {\n    run();\n}");
    assert_eq!(d.cursor, TextPosition::new(2, 1));
}

#[test]
fn suggestion_keys_say_which_keys_accept_and_enter_is_opt_in() {
    // By default Enter starts a new line.
    let (area, mut tree, state) = suggesting("let x = ", |a| a.suggestion(CALL));
    press(&area, &mut tree, 13);
    assert_eq!(state.lock().unwrap().value(), "let x = \n");

    // Set, it accepts while the suggestion shows, and does not add a line.
    let (area, mut tree, state) = suggesting("let x = ", |a| {
        a.suggestion(CALL).suggestion_keys([SuggestionKey::Enter])
    });
    press(&area, &mut tree, 9);
    assert_eq!(state.lock().unwrap().value(), "let x = ", "tab is not set");
    press(&area, &mut tree, 13);
    assert_eq!(state.lock().unwrap().value(), "let x = compute(1)");
    // With nothing to accept, Enter starts a new line again.
    press(&area, &mut tree, 13);
    assert_eq!(state.lock().unwrap().value(), "let x = compute(1)\n");
}

#[test]
fn shift_tab_does_not_accept() {
    let (area, mut tree, state) = suggesting("let x = ", |a| a.suggestion(CALL));
    let root = tree.root().unwrap();
    let mut shift = EventContext::new(event_types::KEY_DOWN, root).with_key_code(9);
    shift.shift = true;
    dispatch(&area, &mut tree, shift);
    assert_eq!(state.lock().unwrap().value(), "let x = ");
}

#[test]
fn accepting_stops_the_key_from_also_typing_a_tab() {
    let (area, tree, _state) = suggesting("let x = ", |a| a.suggestion(CALL));
    let ctx = EventContext::new(event_types::KEY_DOWN, tree.root().unwrap()).with_key_code(9);
    area.event_handlers().unwrap().dispatch(&ctx);
    assert!(ctx.is_default_prevented());
}

#[test]
fn tab_is_kept_only_while_it_accepts() {
    let _guard = crate::widgets::text_input::FOCUS_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    blinc_theme::ThemeState::init_default();
    crate::widgets::text_input::blur_all_text_inputs();
    let state = text_area_state();
    {
        let mut d = state.lock().unwrap();
        d.set_value("let x = ");
        d.cursor = TextPosition::new(0, 8);
    }
    let area = text_area(&state).suggestion(CALL);
    let mut tree = crate::renderer::RenderTree::from_element(&area);
    tree.compute_layout(320.0, 240.0);
    focus_text_area(&state);
    assert!(crate::widgets::text_input::focused_text_field_takes_tab());

    // Not once the text no longer matches, or Tab is not one of the keys.
    state.lock().unwrap().lines[0] = "let x = z".to_string();
    state.lock().unwrap().cursor = TextPosition::new(0, 9);
    assert!(!crate::widgets::text_input::focused_text_field_takes_tab());
    state.lock().unwrap().lines[0] = "let x = ".to_string();
    state.lock().unwrap().cursor = TextPosition::new(0, 8);
    assert!(crate::widgets::text_input::focused_text_field_takes_tab());
    state.lock().unwrap().suggestion_keys = vec![SuggestionKey::Right];
    assert!(!crate::widgets::text_input::focused_text_field_takes_tab());
    crate::widgets::text_input::blur_all_text_inputs();
}

#[test]
fn the_keys_do_as_before_when_no_suggestion_is_shown() {
    let (area, mut tree, state) = suggesting_at("one\ntwo", 0, 3, |a| a.suggestion(CALL));
    // The suggestion started on a line the caret has left, so the arrow moves as it always does.
    state.lock().unwrap().cursor = TextPosition::new(1, 3);
    press(&area, &mut tree, 39);
    assert_eq!(state.lock().unwrap().cursor, TextPosition::new(1, 3));
    press(&area, &mut tree, 37);
    assert_eq!(state.lock().unwrap().cursor, TextPosition::new(1, 2));
    assert_eq!(state.lock().unwrap().value(), "one\ntwo");
}

#[test]
fn the_right_arrow_at_the_end_of_a_line_moves_on_when_there_is_nothing_to_accept() {
    let (area, mut tree, state) = suggesting_at("one\ntwo", 0, 3, |a| a);
    press(&area, &mut tree, 39);
    assert_eq!(state.lock().unwrap().cursor, TextPosition::new(1, 0));
}

#[test]
fn a_computed_suggestion_set_after_each_edit_starts_at_the_new_caret() {
    use blinc_core::reactive::{computed, signal};
    let typed = signal(String::new());
    let hint = computed(move |g| {
        let typed = g.get(typed).unwrap_or_default();
        if typed.ends_with("fo") {
            "o()".to_string()
        } else {
            String::new()
        }
    });
    let (area, mut tree, state) = suggesting("", |a| {
        a.suggestion(hint)
            .on_change(move |v| typed.set(v.to_string()))
    });
    type_char(&area, &mut tree, 'f');
    type_char(&area, &mut tree, 'o');
    assert!(shows(&tree, "o()"), "{:?}", drawn(&tree));
    press(&area, &mut tree, 9);
    assert_eq!(state.lock().unwrap().value(), "foo()");
}
