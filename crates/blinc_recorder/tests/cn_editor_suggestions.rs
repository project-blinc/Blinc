#![cfg(feature = "headless")]
//! The suggestion of the text area, the code editor and the rich text editor: it is drawn in the
//! tertiary text colour, a rule for its class changes that, and Tab takes it in and then moves on.

use blinc_cn::components::rich_text_editor::editor::rich_text_editor;
use blinc_cn::components::rich_text_editor::{RichDocument, RichTextTheme, rich_text_state};
use blinc_core::Color;
use blinc_layout::LayoutNodeId;
use blinc_layout::div::div;
use blinc_layout::renderer::ElementType;
use blinc_layout::widgets::code::code_editor_state;
use blinc_layout::widgets::text_area::text_area_state;
use blinc_layout::widgets::text_input::text_input_data;
use blinc_recorder::Headless;
use blinc_theme::{ColorScheme, ColorToken, HybridTheme, ThemeState};

const W: u32 = 420;
const H: u32 = 240;

fn session(css: &str) -> Option<Headless> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let mut ui = Headless::new(W, H).ok()?;
    ui.theme(
        HybridTheme::bundle().with_css(format!("{}\n{css}", blinc_cn::cn_styles::CN_STYLES)),
        ColorScheme::Dark,
    );
    Some(ui)
}

/// The first text under `node`, which is `node` itself when it is a text.
fn first_text(ui: &Headless, node: LayoutNodeId) -> Option<LayoutNodeId> {
    let tree = ui.tree();
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if matches!(
            tree.get_render_node(n).map(|r| &r.element_type),
            Some(ElementType::Text(_) | ElementType::StyledText(_))
        ) {
            return Some(n);
        }
        let mut children = tree.layout_tree.children(n);
        children.reverse();
        stack.extend(children);
    }
    None
}

/// The text and the colour the page draws its suggestion with.
fn suggestion(ui: &Headless) -> Option<(String, [f32; 4])> {
    let node = ui.find(".blinc-input-suggestion")?;
    let text = first_text(ui, node)?;
    let content = match ui.tree().get_render_node(text).map(|r| &r.element_type) {
        Some(ElementType::Text(t)) => t.content.clone(),
        Some(ElementType::StyledText(t)) => t.content.clone(),
        _ => return None,
    };
    Some((content, ui.tree().resolved_text_color(text)?))
}

fn is_tertiary(drawn: [f32; 4]) -> bool {
    let grey = ThemeState::get().color(ColorToken::TextTertiary);
    (drawn[0] - grey.r).abs() < 0.02
        && (drawn[1] - grey.g).abs() < 0.02
        && (drawn[2] - grey.b).abs() < 0.02
}

#[test]
fn a_text_area_suggestion_is_grey_and_tab_takes_it_in_then_moves_on() {
    let Some(mut ui) = session("") else { return };
    blinc_layout::widgets::text_input::blur_all_text_inputs();
    let area = text_area_state();
    let next = text_input_data();
    let (a, b) = (area.clone(), next.clone());
    ui.mount(move |_| {
        div()
            .w(W as f32)
            .h(H as f32)
            .flex_col()
            .items_center()
            .justify_center()
            .gap_px(12.0)
            .child(
                blinc_cn::textarea(&a)
                    .rows(3)
                    .w(300.0)
                    .suggestion("compute(1)\nmore"),
            )
            .child(blinc_cn::input(&b).w(300.0))
    });
    ui.leave().settle();
    ui.click(".cn-textarea").settle();
    ui.type_text("co").settle();

    let (text, colour) = suggestion(&ui).expect("the suggestion is drawn");
    assert_eq!(text, "mpute(1)");
    assert!(is_tertiary(colour), "drawn in {colour:?}");

    ui.key(9).settle();
    assert_eq!(area.lock().unwrap().value(), "compute(1)\nmore");
    assert!(area.lock().unwrap().visual.is_focused(), "Tab moved focus");
    // Nothing is left to take in, so the next Tab moves on.
    ui.key(9).settle();
    assert!(!area.lock().unwrap().visual.is_focused());
}

#[test]
fn a_code_editor_suggestion_is_grey_shows_its_first_line_and_tab_indents_after() {
    let Some(mut ui) = session("") else { return };
    blinc_layout::widgets::text_input::blur_all_text_inputs();
    let state = code_editor_state("");
    let editor = state.clone();
    ui.mount(move |_| {
        div().w(W as f32).h(H as f32).p(3.0).child(
            blinc_cn::code_editor::code_editor(&editor)
                .w_full()
                .h(160.0)
                .suggestion("compute(1);\n    run();\n}"),
        )
    });
    ui.settle();
    ui.move_to(200.0, 40.0).mouse_down().mouse_up();
    ui.settle();
    ui.type_text("co").settle();

    let (text, colour) = suggestion(&ui).expect("the suggestion is drawn");
    assert_eq!(text, "mpute(1);\u{2026}");
    assert!(is_tertiary(colour), "drawn in {colour:?}");

    ui.key(9).settle();
    assert_eq!(state.lock().unwrap().value(), "compute(1);\n    run();\n}");
    // With nothing offered, Tab indents again.
    ui.key(9).settle();
    assert!(state.lock().unwrap().value().ends_with("}    "));
}

#[test]
fn a_rich_text_editor_suggestion_is_grey_and_tab_takes_it_in() {
    use blinc_cn::components::rich_text_editor::RichTextStateExt;
    let Some(mut ui) = session("") else { return };
    blinc_layout::widgets::text_input::blur_all_text_inputs();
    let state = rich_text_state(RichDocument::from_markdown("", Color::WHITE));
    state.suggestion("jumps over");
    let editor = state.clone();
    ui.mount(move |_| {
        div()
            .w(W as f32)
            .h(H as f32)
            .child(rich_text_editor(&editor, RichTextTheme::dark(), 380.0))
    });
    ui.settle();
    ui.move_to(100.0, 20.0).mouse_down().mouse_up();
    ui.settle();
    ui.type_text("ju").settle();

    let (text, colour) = suggestion(&ui).expect("the suggestion is drawn");
    assert_eq!(text, "mps over");
    assert!(is_tertiary(colour), "drawn in {colour:?}");

    ui.key(9).settle();
    assert_eq!(state.lock().unwrap().document.plain_text(), "jumps over");
}

#[test]
fn a_rule_for_the_suggestion_class_sets_its_colour_in_every_field() {
    let Some(mut ui) = session(".blinc-input-suggestion { color: #ff0000; }") else {
        return;
    };
    blinc_layout::widgets::text_input::blur_all_text_inputs();
    let area = text_area_state();
    let a = area.clone();
    ui.mount(move |_| {
        div()
            .w(W as f32)
            .h(H as f32)
            .items_center()
            .justify_center()
            .child(
                blinc_cn::textarea(&a)
                    .rows(2)
                    .w(300.0)
                    .suggestion("compute(1)"),
            )
    });
    ui.leave().settle();
    ui.click(".cn-textarea").settle();
    ui.type_text("co").settle();
    let (_, colour) = suggestion(&ui).expect("the suggestion is drawn");
    assert!(
        (colour[0] - 1.0).abs() < 0.02 && colour[1] < 0.02 && colour[2] < 0.02,
        "a rule for the class did not set the colour: {colour:?}"
    );
}
