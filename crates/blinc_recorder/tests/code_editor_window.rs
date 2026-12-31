#![cfg(feature = "headless")]
//! A code editor builds the rows near its view, not every line: the work of a mount and of a
//! keystroke follows the size of the view, and the rows are where the text puts them as it scrolls.

use blinc_layout::LayoutNodeId;
use blinc_layout::div::div;
use blinc_layout::renderer::ElementType;
use blinc_layout::syntax::{RustHighlighter, SyntaxConfig};
use blinc_layout::widgets::code::{
    SharedCodeEditorState, code_editor, code_editor_state, refresh_code_editor,
};
use blinc_recorder::Headless;
use blinc_theme::{ColorScheme, HybridTheme};

const W: u32 = 480;
const H: u32 = 360;
const VIEW: f32 = 320.0;
const UP: u32 = 38;

fn document(lines: usize) -> String {
    (1..=lines)
        .map(|n| format!("    let value_{n} = compute({n});"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// An editor of `lines` lines and its box, `VIEW` tall, with the keyboard.
fn editor(lines: usize) -> Option<(Headless, SharedCodeEditorState)> {
    editor_of(lines, VIEW, H)
}

fn editor_of(lines: usize, height: f32, window: u32) -> Option<(Headless, SharedCodeEditorState)> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let state = code_editor_state(document(lines));
    let mut ui = Headless::new(W, window).unwrap();
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    ui.scroll_physics();
    let shown = state.clone();
    ui.mount(move |_| {
        div()
            .w(W as f32)
            .h(window as f32)
            .child(code_editor(&shown).line_numbers(true).w(440.0).h(height))
    });
    ui.settle();
    ui.move_to(200.0, 24.0).mouse_down().mouse_up();
    ui.settle();
    Some((ui, state))
}

/// Every gutter number built, with its line and the top and bottom of its row on screen.
fn numbers(ui: &Headless) -> Vec<(usize, f32, f32)> {
    let tree = ui.tree();
    let mut found = Vec::new();
    let mut stack = vec![tree.root().unwrap()];
    while let Some(node) = stack.pop() {
        if tree
            .element_registry()
            .has_class(node, "blinc-code-line-number")
            && let Some(ElementType::Text(t)) = tree.get_render_node(node).map(|r| &r.element_type)
            && let Ok(line) = t.content.parse::<usize>()
        {
            let b = tree.get_absolute_bounds(node).unwrap();
            found.push((line, b.y, b.y + b.height));
        }
        stack.extend(tree.layout_tree.children(node));
    }
    found.sort_by_key(|n| n.0);
    found
}

fn count_class(ui: &Headless, class: &str) -> usize {
    let tree = ui.tree();
    let mut count = 0;
    let mut stack: Vec<LayoutNodeId> = vec![tree.root().unwrap()];
    while let Some(node) = stack.pop() {
        if tree.element_registry().has_class(node, class) {
            count += 1;
        }
        stack.extend(tree.layout_tree.children(node));
    }
    count
}

fn scrolled(state: &SharedCodeEditorState) -> f32 {
    -state
        .lock()
        .unwrap()
        .scroll_physics
        .lock()
        .unwrap()
        .offset_y
}

fn frames(ui: &mut Headless, count: usize) {
    for _ in 0..count {
        ui.frame(16);
    }
}

#[test]
fn a_long_text_builds_only_the_rows_near_the_view() {
    let Some((ui, _)) = editor(5000) else {
        return;
    };
    let rows = numbers(&ui);
    assert_eq!(rows.first().map(|r| r.0), Some(1));
    assert!(
        rows.len() < 100,
        "{} rows built for a view of a few",
        rows.len()
    );
    // The elements do not grow with the text.
    let (small, _) = editor(1000).unwrap();
    assert_eq!(ui.tree().layout().len(), small.tree().layout().len());
}

#[test]
fn the_scroll_extent_is_the_whole_text() {
    let Some((_, state)) = editor(5000) else {
        return;
    };
    let d = state.lock().unwrap();
    let content = d.scroll_physics.lock().unwrap().content_height;
    assert!(
        (content - d.content_height()).abs() < 1.0 && content > 5000.0 * 16.0,
        "{content} for {}",
        d.content_height()
    );
}

#[test]
fn a_scroll_builds_the_rows_it_brings_into_view_in_place() {
    let Some((mut ui, state)) = editor(5000) else {
        return;
    };
    // Where line 1 sits before any scroll.
    let base = numbers(&ui)[0].1;
    // A long way down: the wheel, then the glide ends.
    for _ in 0..30 {
        ui.scroll(0.0, -400.0);
        frames(&mut ui, 4);
    }
    ui.settle();
    let offset = scrolled(&state);
    assert!(offset > 4000.0, "scrolled {offset}");
    let rows = numbers(&ui);
    assert!(rows.len() < 100, "{} rows", rows.len());
    assert!(rows.iter().all(|r| r.0 > 100), "rows from the top are kept");
    let row = state.lock().unwrap().config.line_height_px();
    // Each row is where its line is in the text, less what the view has scrolled.
    for (line, top, _) in rows
        .iter()
        .filter(|(_, top, bottom)| *bottom > 0.0 && *top < VIEW)
    {
        let at = base + (*line as f32 - 1.0) * row - offset;
        let gutter = (top - at).abs();
        assert!(gutter < row, "line {line} at {top}, text puts it at {at}");
    }
}

#[test]
fn every_row_in_the_view_is_built_while_scrolling_in_small_steps() {
    let Some((mut ui, _)) = editor(5000) else {
        return;
    };
    let mut last = 0;
    for step in 0..120 {
        ui.scroll(0.0, -30.0);
        frames(&mut ui, 3);
        let rows = numbers(&ui);
        let shown: Vec<usize> = rows
            .iter()
            .filter(|(_, top, bottom)| *bottom > 4.0 && *top < VIEW - 4.0)
            .map(|r| r.0)
            .collect();
        assert!(
            shown.len() >= 10,
            "step {step}: only {} rows in the view",
            shown.len()
        );
        // The rows in the view follow one another.
        assert!(
            shown.windows(2).all(|w| w[1] == w[0] + 1),
            "step {step}: {shown:?}"
        );
        assert!(shown[0] >= last, "step {step}: went back");
        last = shown[0];
    }
    assert!(last > 100, "the scroll moved: {last}");
}

#[test]
fn a_key_that_moves_the_caret_far_builds_the_rows_it_scrolls_to() {
    let Some((mut ui, state)) = editor(5000) else {
        return;
    };
    state.lock().unwrap().cursor.line = 3000;
    ui.key(UP);
    ui.settle();
    assert_eq!(state.lock().unwrap().cursor.line, 2999);
    let rows = numbers(&ui);
    let at = rows
        .iter()
        .find(|r| r.0 == 3000)
        .expect("the caret's row is built");
    assert!(at.1 >= 0.0 && at.2 <= VIEW + 4.0, "{at:?} is in the view");
    assert!(rows.len() < 100, "{} rows", rows.len());
}

#[test]
fn typing_far_into_a_long_text_stays_in_the_rows_built() {
    let Some((mut ui, state)) = editor(5000) else {
        return;
    };
    state.lock().unwrap().cursor.line = 2500;
    ui.key(UP);
    ui.settle();
    ui.type_text("x");
    ui.settle();
    assert!(state.lock().unwrap().lines[2499].contains('x'));
    let rows = numbers(&ui);
    assert!(rows.iter().any(|r| r.0 == 2500), "the edited row is built");
    assert!(rows.len() < 100, "{} rows", rows.len());
}

#[test]
fn a_selection_of_the_whole_text_marks_only_the_rows_built() {
    let Some((mut ui, state)) = editor(5000) else {
        return;
    };
    state.lock().unwrap().select_all();
    refresh_code_editor(&state);
    ui.settle();
    let marked = count_class(&ui, "blinc-code-selection");
    assert!(marked > 5 && marked < 100, "{marked} marks");
}

#[test]
fn matches_of_a_search_are_marked_on_the_rows_built() {
    let Some((mut ui, state)) = editor(5000) else {
        return;
    };
    {
        let mut d = state.lock().unwrap();
        d.find_open = true;
        d.apply_search_query("value".to_string());
        assert_eq!(d.search_matches.len(), 5000);
    }
    refresh_code_editor(&state);
    ui.settle();
    let marked = count_class(&ui, "blinc-code-find-match");
    assert!(marked > 5 && marked < 100, "{marked} marks");
}

#[test]
fn a_view_taller_than_the_first_guess_is_filled() {
    // 3000 px is more rows than a view that has not been laid out is taken to hold.
    let Some((ui, _)) = editor_of(5000, 3000.0, 3000) else {
        return;
    };
    let rows = numbers(&ui);
    let last = rows
        .iter()
        .filter(|(_, top, _)| *top < 2990.0)
        .map(|r| r.0)
        .max()
        .unwrap();
    // The first guess of 1200 px builds about 85 rows; the view holds about 150.
    assert!(last > 140, "{last}");
    // Every row to the foot of the view is built, with none missing.
    let shown: Vec<usize> = rows
        .iter()
        .filter(|(_, top, bottom)| *bottom > 0.0 && *top < 2990.0)
        .map(|r| r.0)
        .collect();
    assert!(shown.windows(2).all(|w| w[1] == w[0] + 1), "{shown:?}");
}

/// Lines of `tokens` short statements each, so a column says which statement is there.
fn long_document(lines: usize, tokens: usize) -> String {
    let line = (0..tokens)
        .map(|n| format!("v{n}=f({n});"))
        .collect::<Vec<_>>()
        .join("");
    vec![line; lines].join("\n")
}

/// An editor of long lines, plain or highlighted as Rust, with the caret on its first line.
fn long_editor(text: String, rust: bool) -> Option<(Headless, SharedCodeEditorState)> {
    if !Headless::available() {
        eprintln!("no GPU adapter: skipped");
        return None;
    }
    let state = code_editor_state(text);
    let mut ui = Headless::new(W, H).unwrap();
    ui.theme(HybridTheme::bundle(), ColorScheme::Dark);
    ui.scroll_physics();
    let shown = state.clone();
    ui.mount(move |_| {
        let editor = code_editor(&shown).line_numbers(true).w(440.0).h(VIEW);
        div().w(W as f32).h(H as f32).child(if rust {
            editor.syntax(SyntaxConfig::new(RustHighlighter::new()))
        } else {
            editor
        })
    });
    ui.settle();
    ui.move_to(200.0, 24.0).mouse_down().mouse_up();
    ui.settle();
    Some((ui, state))
}

/// The text built on the first line, left to right: its content and where it starts on screen.
fn runs(ui: &Headless) -> Vec<(String, f32)> {
    let (_, top, bottom) = numbers(ui)[0];
    let tree = ui.tree();
    let mut found = Vec::new();
    let mut stack = vec![tree.root().unwrap()];
    while let Some(node) = stack.pop() {
        if !tree
            .element_registry()
            .has_class(node, "blinc-code-line-number")
            && let Some(ElementType::Text(t)) = tree.get_render_node(node).map(|r| &r.element_type)
            && !t.content.trim().is_empty()
            && let Some(b) = tree.get_absolute_bounds(node)
            && b.y >= top - 1.0
            && b.y + b.height <= bottom + 1.0
        {
            found.push((t.content.to_string(), b.x));
        }
        stack.extend(tree.layout_tree.children(node));
    }
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    found
}

fn pan(state: &SharedCodeEditorState) -> f32 {
    -state.lock().unwrap().h_scroll.lock().unwrap().offset_x
}

fn cell(state: &SharedCodeEditorState) -> f32 {
    state.lock().unwrap().char_width()
}

#[test]
fn a_long_line_builds_only_the_text_near_the_view() {
    for rust in [false, true] {
        let Some((ui, state)) = long_editor(long_document(20, 4000), rust) else {
            return;
        };
        let built: usize = runs(&ui).iter().map(|r| r.0.chars().count()).sum();
        let reach = built as f32 * cell(&state);
        // The view and a bucket past each side, with the buckets rounded outward.
        assert!(
            reach > 300.0 && reach < 1600.0,
            "rust={rust}: {built} characters ({reach} px) built for a view of 440 px"
        );
    }
}

#[test]
fn a_pan_puts_the_text_where_the_line_has_it() {
    for rust in [false, true] {
        let Some((mut ui, state)) = long_editor(long_document(20, 4000), rust) else {
            return;
        };
        let line = state.lock().unwrap().lines[0].clone();
        let cw = cell(&state);
        // Where column 0 is on screen before any pan.
        let origin = runs(&ui)[0].1;
        for step in 0..14 {
            ui.scroll(-200.0, 0.0);
            frames(&mut ui, 4);
            ui.settle();
            let x = pan(&state);
            let drawn = runs(&ui);
            assert!(!drawn.is_empty(), "rust={rust} step {step}: nothing built");
            // Each piece of text sits at the column the line has it, less the pan.
            let mut reaches = false;
            for (content, left) in &drawn {
                let column = ((left - origin + x) / cw).round() as usize;
                let want: String = line
                    .chars()
                    .skip(column)
                    .take(content.chars().count())
                    .collect();
                assert_eq!(
                    content, &want,
                    "rust={rust} step {step} (pan {x}): text at {left} is not column {column}"
                );
                let right = left + content.chars().count() as f32 * cw;
                // The view is 440 px wide, its left edge a gutter in from the origin.
                if *left <= origin + 220.0 && right >= origin + 220.0 {
                    reaches = true;
                }
            }
            assert!(
                reaches,
                "rust={rust} step {step} (pan {x}): the view is empty"
            );
        }
        assert!(pan(&state) > 1500.0, "the pan moved: {}", pan(&state));
    }
}

#[test]
fn the_caret_sits_on_its_character_far_along_a_long_line() {
    for rust in [false, true] {
        let Some((mut ui, state)) = long_editor(long_document(20, 4000), rust) else {
            return;
        };
        let origin = runs(&ui)[0].1;
        let column = 45_000;
        {
            let mut d = state.lock().unwrap();
            d.cursor.line = 0;
            d.cursor.column = column;
        }
        ui.key(UP);
        ui.settle();
        let x = pan(&state);
        assert!(x > 10_000.0, "the caret was scrolled into view: {x}");
        let (line, caret) = {
            let d = state.lock().unwrap();
            let before: String = d.lines[0].chars().take(column).collect();
            (d.lines[0].clone(), d.measure_mono(&before))
        };
        let drawn = runs(&ui);
        let cw = cell(&state);
        // The character at the caret is drawn where the caret is.
        let (content, left) = drawn
            .iter()
            .find(|(content, left)| {
                let first = ((left - origin + x) / cw).round() as usize;
                first <= column && column < first + content.chars().count()
            })
            .unwrap_or_else(|| panic!("rust={rust}: nothing built at the caret: {drawn:?}"));
        let first = ((left - origin + x) / cw).round() as usize;
        let at = left + (column - first) as f32 * cw;
        let want = origin + caret - x;
        // On the cell of its character, within the whole-pixel snapping of each piece.
        // The spacer left of the pieces must not drift with the column.
        assert!(
            (at - want).abs() < 1.0,
            "rust={rust}: the character is drawn at {at}, the caret at {want}"
        );
        let char_there: String = line.chars().skip(column).take(1).collect();
        assert!(content.contains(&char_there));
    }
}

#[test]
fn a_small_pan_builds_nothing_and_a_far_one_builds_more() {
    let Some((mut ui, state)) = long_editor(long_document(20, 4000), false) else {
        return;
    };
    let before = runs(&ui);
    ui.scroll(-40.0, 0.0);
    ui.settle();
    let small = pan(&state);
    assert!(small > 0.0 && small < 64.0, "a small pan: {small}");
    assert_eq!(
        runs(&ui).iter().map(|r| &r.0).collect::<Vec<_>>(),
        before.iter().map(|r| &r.0).collect::<Vec<_>>(),
        "the text built did not change for a pan of {small}"
    );
    for _ in 0..10 {
        ui.scroll(-200.0, 0.0);
        ui.settle();
    }
    let far: Vec<String> = runs(&ui).into_iter().map(|r| r.0).collect();
    assert_ne!(far, before.into_iter().map(|r| r.0).collect::<Vec<_>>());
}

#[test]
fn the_scroll_width_is_the_widest_line() {
    let Some((_, state)) = long_editor(long_document(20, 4000), false) else {
        return;
    };
    let d = state.lock().unwrap();
    let width = d.h_scroll.lock().unwrap().content_width;
    let widest = d.lines.iter().map(|l| l.chars().count()).max().unwrap() as f32;
    drop(d);
    let cw = cell(&state);
    assert!(
        (width - widest * cw).abs() < 100.0 && width > widest * cw,
        "{width} for {widest} columns of {cw}"
    );
}
