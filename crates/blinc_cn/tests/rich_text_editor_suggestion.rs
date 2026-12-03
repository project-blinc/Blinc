//! The rich text editor's inline suggestion: it shows after the cursor without being part of the
//! document, typing shortens it, and the keys that accept it put it in as one edit.

use std::sync::{Arc, Mutex};

use blinc_cn::components::rich_text_editor::editor::rich_text_editor;
use blinc_cn::components::rich_text_editor::{
    DocPosition, RichDocument, RichTextState, RichTextStateExt, RichTextTheme, Selection,
    rich_text_state,
};
use blinc_core::Color;
use blinc_core::events::event_types;
use blinc_layout::LayoutNodeId;
use blinc_layout::div::{Div, ElementBuilder};
use blinc_layout::event_handler::EventContext;
use blinc_layout::renderer::{ElementType, RenderTree};
use blinc_layout::widgets::suggestion::SuggestionKey;

/// Focus statics, the pending-update queue and the reactive graph are process-wide.
static LOCK: Mutex<()> = Mutex::new(());

fn init() {
    static I: std::sync::Once = std::sync::Once::new();
    I.call_once(|| {
        blinc_theme::ThemeState::init_default();
        if !blinc_core::BlincContextState::is_initialized() {
            blinc_core::BlincContextState::init(
                blinc_core::reactive::global_graph(),
                Arc::new(Mutex::new(blinc_core::context_state::HookState::new())),
                Arc::new(std::sync::atomic::AtomicBool::new(false)),
            );
        }
    });
}

struct Scene {
    tree: RenderTree,
    editor: Div,
    state: RichTextState,
}

/// An editor holding `markdown`, focused, with the cursor at `col` of its first line.
fn editor_at(markdown: &str, col: usize) -> Scene {
    init();
    blinc_layout::widgets::text_input::blur_all_text_inputs();
    let _ = blinc_layout::stateful::take_pending_partial_prop_updates();
    let _ = blinc_layout::stateful::take_pending_subtree_rebuilds();
    let state = rich_text_state(RichDocument::from_markdown(markdown, Color::WHITE));
    {
        let mut d = state.lock().unwrap();
        d.focused = true;
        d.cursor = DocPosition::new(0, 0, col);
    }
    let editor = rich_text_editor(&state, RichTextTheme::dark(), 400.0);
    let mut tree = RenderTree::from_element(&editor);
    tree.compute_layout(500.0, 400.0);
    let mut scene = Scene {
        tree,
        editor,
        state,
    };
    scene.frame();
    scene
}

impl Scene {
    fn root(&self) -> LayoutNodeId {
        self.tree.root().unwrap()
    }

    fn frame(&mut self) {
        assert!(
            !blinc_layout::stateful::has_pending_subtree_rebuilds(),
            "the editor queued a subtree rebuild"
        );
        let updates = blinc_layout::stateful::take_pending_partial_prop_updates();
        self.tree.apply_partial_property_updates(updates);
        self.tree.compute_layout(500.0, 400.0);
    }

    fn dispatch(&mut self, ctx: EventContext) -> EventContext {
        ElementBuilder::event_handlers(&self.editor)
            .unwrap()
            .dispatch(&ctx);
        self.frame();
        ctx
    }

    fn key(&mut self, key_code: u32, shift: bool) -> EventContext {
        let mut ctx = EventContext::new(event_types::KEY_DOWN, self.root()).with_key_code(key_code);
        ctx.shift = shift;
        self.dispatch(ctx)
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            let ctx = EventContext::new(event_types::TEXT_INPUT, self.root()).with_key_char(c);
            self.dispatch(ctx);
        }
    }

    /// The text of every run on the page, in tree order.
    fn runs(&self) -> Vec<String> {
        let mut found = Vec::new();
        let mut stack = vec![self.root()];
        while let Some(node) = stack.pop() {
            match self.tree.get_render_node(node).map(|r| &r.element_type) {
                Some(ElementType::Text(t)) => found.push(t.content.clone()),
                Some(ElementType::StyledText(t)) => found.push(t.content.clone()),
                _ => {}
            }
            let mut children = self.tree.layout_tree.children(node);
            children.reverse();
            stack.extend(children);
        }
        found
    }

    fn nodes(&self) -> Vec<LayoutNodeId> {
        let mut found = Vec::new();
        let mut stack = vec![self.root()];
        while let Some(node) = stack.pop() {
            found.push(node);
            let mut children = self.tree.layout_tree.children(node);
            children.reverse();
            stack.extend(children);
        }
        found
    }

    fn shows(&self, text: &str) -> bool {
        self.runs().iter().any(|t| t == text)
    }

    fn document(&self) -> String {
        self.state.lock().unwrap().document.plain_text()
    }

    fn cursor(&self) -> DocPosition {
        self.state.lock().unwrap().cursor
    }

    /// Offer `text`, and draw what that changed.
    fn offer(&mut self, text: &str) {
        self.state.suggestion(text.to_string());
        self.frame();
    }
}

#[test]
fn a_suggestion_shows_after_the_cursor_and_is_not_part_of_the_document() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut scene = editor_at("hello", 5);
    scene.offer(" world");
    assert!(scene.shows("world"), "the page shows {:?}", scene.runs());
    assert_eq!(scene.document(), "hello");
    assert_eq!(scene.state.lock().unwrap().selection, None);
}

#[test]
fn typing_the_start_of_it_shortens_it() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut scene = editor_at("hello", 5);
    scene.offer(" world");
    scene.type_text(" w");
    assert!(scene.shows("orld"), "{:?}", scene.runs());
    assert!(!scene.shows("world"));
    assert_eq!(scene.document(), "hello w");
    // Something else hides it.
    scene.type_text("x");
    assert!(
        !scene
            .runs()
            .iter()
            .any(|t| t.contains("orld") && t != "hello wx")
    );
}

#[test]
fn tab_the_right_arrow_and_end_accept_it_as_one_undo_step() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (key, name) in [(9, "tab"), (39, "right"), (35, "end")] {
        let mut scene = editor_at("hello", 5);
        scene.offer(" world");
        let ctx = scene.key(key, false);
        assert_eq!(scene.document(), "hello world", "{name}");
        assert_eq!(scene.cursor(), DocPosition::new(0, 0, 11), "{name}");
        assert!(ctx.is_default_prevented(), "{name}");
        assert!(!scene.shows("world"), "{name}: {:?}", scene.runs());
        assert!(scene.state.lock().unwrap().undo(), "{name}");
        assert_eq!(scene.document(), "hello", "{name}");
    }
}

#[test]
fn the_lines_after_the_first_show_as_an_ellipsis_and_go_in_as_soft_breaks() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut scene = editor_at("hello", 5);
    scene.offer(" world\nand more");
    assert!(scene.shows("world\u{2026}"), "{:?}", scene.runs());
    scene.key(9, false);
    let d = scene.state.lock().unwrap();
    assert_eq!(d.document.blocks[0].lines.len(), 2);
    assert_eq!(d.document.blocks[0].lines[0].text, "hello world");
    assert_eq!(d.document.blocks[0].lines[1].text, "and more");
}

#[test]
fn tab_indents_as_before_when_no_suggestion_shows() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut scene = editor_at("- item", 4);
    scene.key(9, false);
    let indent = scene.state.lock().unwrap().document.blocks[0].indent;
    assert_eq!(indent, 1, "no suggestion: Tab indents");

    let mut scene = scene_with_suggestion();
    scene.key(9, false);
    assert_eq!(scene.state.lock().unwrap().document.blocks[0].indent, 0);
    assert_eq!(scene.document(), "item more");
}

fn scene_with_suggestion() -> Scene {
    let mut scene = editor_at("- item", 4);
    scene.offer(" more");
    scene
}

#[test]
fn suggestion_keys_say_which_keys_accept_and_enter_is_opt_in() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // By default Enter splits the block.
    let mut scene = editor_at("hello", 5);
    scene.offer(" world");
    scene.key(13, false);
    assert_eq!(scene.state.lock().unwrap().document.blocks.len(), 2);

    // Set, it accepts while the suggestion shows.
    let mut scene = editor_at("hello", 5);
    scene.state.suggestion_keys([SuggestionKey::Enter]);
    scene.offer(" world");
    scene.key(39, false);
    assert_eq!(scene.document(), "hello", "the right arrow is not set");
    scene.key(13, false);
    assert_eq!(scene.document(), "hello world");
    assert_eq!(scene.state.lock().unwrap().document.blocks.len(), 1);
}

#[test]
fn a_selection_a_move_or_losing_the_focus_hides_it() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let hidden = |tweak: fn(&mut blinc_cn::components::rich_text_editor::RichTextData)| {
        let mut scene = editor_at("hello", 5);
        scene.offer(" world");
        assert!(scene.shows("world"));
        tweak(&mut scene.state.lock().unwrap());
        scene.state.suggestion(" world".to_string());
        // A change in the document is what redraws: the editor's version moves.
        let key = format!("rich_text_editor:{:p}", Arc::as_ptr(&scene.state));
        let version = blinc_core::BlincContextState::get().use_signal_keyed(&key, || 0u32);
        version.set(version.get().wrapping_add(1));
        scene.frame();
        !scene.shows("world")
    };
    assert!(
        hidden(|d| {
            d.selection = Some(Selection {
                anchor: DocPosition::new(0, 0, 0),
                head: DocPosition::new(0, 0, 5),
            })
        }),
        "selection"
    );
    assert!(hidden(|d| d.cursor = DocPosition::new(0, 0, 2)), "moved");
    assert!(hidden(|d| d.focused = false), "unfocused");
}

#[test]
fn a_computed_suggestion_follows_each_edit_the_app_hears_of() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    use blinc_core::reactive::{computed, signal};
    let typed = signal(String::new());
    let hint = computed(move |g| {
        let typed = g.get(typed).unwrap_or_default();
        if typed.ends_with("he") {
            "llo there".to_string()
        } else {
            String::new()
        }
    });
    let mut scene = editor_at("h", 1);
    scene
        .state
        .on_change(move |doc| typed.set(doc.plain_text()));
    scene.state.suggestion(hint);
    scene.type_text("e");
    scene.frame();
    assert!(scene.shows("llo there"), "{:?}", scene.runs());
    scene.key(9, false);
    assert_eq!(scene.document(), "hello there");
}

#[test]
fn spaces_at_the_start_of_a_suggestion_move_it_right_of_the_cursor() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let left = |text: &str| {
        let mut scene = editor_at("hello", 5);
        scene.offer(text);
        let registry = scene.tree.element_registry();
        let ghost = scene
            .nodes()
            .into_iter()
            .find(|&n| registry.has_class(n, "blinc-input-suggestion"))
            .expect("the suggestion is drawn");
        scene.tree.get_absolute_bounds(ghost).unwrap().x
    };
    let tight = left("world");
    let spaced = left("   world");
    assert!(
        spaced > tight + 6.0,
        "three spaces moved it from {tight} to {spaced}"
    );
}
