//! A code editor's inline suggestion: the keys that accept it, how it goes in, and when Tab
//! still indents.

use std::sync::{Arc, Mutex};

use blinc_layout::div::ElementBuilder;
use blinc_layout::event_handler::EventContext;
use blinc_layout::renderer::RenderTree;
use blinc_layout::widgets::code::{
    CodeEditor, SharedCodeEditorState, code_editor, code_editor_state,
};
use blinc_layout::widgets::suggestion::SuggestionKey;
use blinc_layout::widgets::text_area::TextPosition;

fn init() {
    static I: std::sync::Once = std::sync::Once::new();
    I.call_once(|| {
        blinc_theme::ThemeState::init(
            blinc_theme::HybridTheme::bundle(),
            blinc_theme::ColorScheme::Dark,
        );
        if !blinc_core::BlincContextState::is_initialized() {
            blinc_core::BlincContextState::init(
                blinc_core::reactive::global_graph(),
                Arc::new(Mutex::new(blinc_core::context_state::HookState::new())),
                Arc::new(std::sync::atomic::AtomicBool::new(false)),
            );
        }
    });
}

struct Editor {
    state: SharedCodeEditorState,
    element: CodeEditor,
    tree: RenderTree,
    heard: Arc<Mutex<Vec<String>>>,
}

impl Editor {
    /// A focused editor holding `text` with the cursor at `line` and `column`. The suggestion
    /// starts where the cursor is when `configure` sets it.
    fn at(
        text: &str,
        line: usize,
        column: usize,
        configure: impl FnOnce(CodeEditor) -> CodeEditor,
    ) -> Self {
        init();
        let state = code_editor_state(text);
        let heard = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&heard);
        {
            let mut d = state.lock().unwrap();
            d.cursor = TextPosition::new(line, column);
            d.focused = true;
        }
        let element = configure(
            code_editor(&state)
                .on_change(move |t| log.lock().unwrap().push(t.to_string()))
                .h(200.0),
        );
        let mut tree = RenderTree::from_element(&element);
        tree.compute_layout(400.0, 200.0);
        Self {
            state,
            element,
            tree,
            heard,
        }
    }

    fn key(&self, code: u32, shift: bool) -> EventContext {
        let mut event = EventContext::new(
            blinc_core::events::event_types::KEY_DOWN,
            self.tree.root().unwrap(),
        );
        event.key_code = code;
        event.shift = shift;
        self.element.event_handlers().unwrap().dispatch(&event);
        event
    }

    fn type_text(&self, text: &str) {
        for ch in text.chars() {
            let event = EventContext::new(
                blinc_core::events::event_types::TEXT_INPUT,
                self.tree.root().unwrap(),
            )
            .with_key_char(ch);
            self.element.event_handlers().unwrap().dispatch(&event);
        }
    }

    fn value(&self) -> String {
        self.state.lock().unwrap().value()
    }

    fn cursor(&self) -> TextPosition {
        self.state.lock().unwrap().cursor
    }
}

const CALL: &str = "compute(1)";

#[test]
fn tab_the_right_arrow_and_end_accept_the_suggestion_as_one_edit() {
    for (key, name) in [(9, "tab"), (39, "right"), (35, "end")] {
        let editor = Editor::at("let x = ", 0, 8, |e| e.suggestion(CALL));
        let event = editor.key(key, false);
        assert_eq!(editor.value(), "let x = compute(1)", "{name}");
        assert_eq!(editor.cursor(), TextPosition::new(0, 18), "{name}");
        assert_eq!(
            *editor.heard.lock().unwrap(),
            vec!["let x = compute(1)".to_string()],
            "{name}"
        );
        assert!(event.is_default_prevented(), "{name} also typed a tab");
        // One undo gives back what was there.
        assert!(editor.state.lock().unwrap().undo(), "{name}");
        assert_eq!(editor.value(), "let x = ", "{name}");
    }
}

#[test]
fn typing_along_shortens_it_and_tab_then_puts_in_the_rest() {
    let editor = Editor::at("let x = ", 0, 8, |e| e.suggestion(CALL));
    editor.type_text("com");
    assert_eq!(editor.state.lock().unwrap().suggestion_rest(), "pute(1)");
    editor.key(9, false);
    assert_eq!(editor.value(), "let x = compute(1)");
}

#[test]
fn lines_the_suggestion_adds_go_in_exactly_as_written() {
    // The line is indented, and the suggestion's own lines are not given more.
    let editor = Editor::at("    if ready {", 0, 14, |e| {
        e.suggestion("\n        run();\n    }")
    });
    editor.key(9, false);
    assert_eq!(editor.value(), "    if ready {\n        run();\n    }");
    assert_eq!(editor.cursor(), TextPosition::new(2, 5));
}

#[test]
fn tab_indents_as_before_when_no_suggestion_shows() {
    // Nothing is offered.
    let editor = Editor::at("let x = ", 0, 8, |e| e);
    editor.key(9, false);
    assert_eq!(editor.value(), "let x =     ");

    // What was typed no longer matches.
    let editor = Editor::at("let x = ", 0, 8, |e| e.suggestion(CALL));
    editor.type_text("z");
    editor.key(9, false);
    assert_eq!(editor.value(), "let x = z    ");

    // Shift+Tab dedents, whether or not a suggestion shows.
    let editor = Editor::at("    let x = ", 0, 12, |e| e.suggestion(CALL));
    editor.key(9, true);
    assert_eq!(editor.value(), "let x = ");
}

#[test]
fn suggestion_keys_say_which_keys_accept_and_enter_is_opt_in() {
    // By default Enter starts a new line.
    let editor = Editor::at("let x = ", 0, 8, |e| e.suggestion(CALL));
    editor.key(13, false);
    assert_eq!(editor.value(), "let x = \n");

    // Set, it accepts while the suggestion shows.
    let editor = Editor::at("let x = ", 0, 8, |e| {
        e.suggestion(CALL).suggestion_keys([SuggestionKey::Enter])
    });
    editor.key(39, false);
    assert_eq!(editor.value(), "let x = ", "the right arrow is not set");
    editor.key(13, false);
    assert_eq!(editor.value(), "let x = compute(1)");
    editor.key(13, false);
    assert_eq!(editor.value(), "let x = compute(1)\n");
}

#[test]
fn a_move_or_a_selection_or_a_search_or_read_only_stops_it() {
    let moved = Editor::at("let x = \nnext", 0, 8, |e| e.suggestion(CALL));
    moved.state.lock().unwrap().cursor = TextPosition::new(1, 4);
    moved.key(9, false);
    assert_eq!(moved.value(), "let x = \nnext    ");

    let selecting = Editor::at("let x = ", 0, 8, |e| e.suggestion(CALL));
    selecting.state.lock().unwrap().selection_start = Some(TextPosition::new(0, 4));
    selecting.key(39, false);
    assert_eq!(selecting.value(), "let x = ");

    let read_only = Editor::at("let x = ", 0, 8, |e| e.suggestion(CALL).read_only(true));
    read_only.key(9, false);
    assert_eq!(read_only.value(), "let x = ");

    let searching = Editor::at("let x = ", 0, 8, |e| e.suggestion(CALL));
    searching.state.lock().unwrap().search_active = true;
    assert_eq!(searching.state.lock().unwrap().suggestion_rest(), "");
}

#[test]
fn a_suggestion_set_later_starts_at_the_caret_of_that_moment() {
    use blinc_core::reactive::signal;
    init();
    let offered = signal(String::new());
    let editor = Editor::at("let x = ", 0, 8, |e| e.suggestion(offered));
    assert_eq!(editor.state.lock().unwrap().suggestion_rest(), "");
    editor.type_text("co");
    offered.set("mpute(2)".to_string());
    assert_eq!(editor.state.lock().unwrap().suggestion_rest(), "mpute(2)");
    editor.key(9, false);
    assert_eq!(editor.value(), "let x = compute(2)");
}
