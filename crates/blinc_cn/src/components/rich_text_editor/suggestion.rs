//! The inline suggestion of the rich text editor: which part of it shows, where it is drawn, and
//! how it goes in.

use std::sync::Arc;

use blinc_core::{BlincContextState, Color, Signal};
use blinc_layout::div::{Div, FontFamily, FontWeight, div};
use blinc_layout::rich_text::rich_text_styled;
use blinc_layout::styled_text::{StyledLine, StyledText};
use blinc_layout::widgets::suggestion::accepts_key;

use super::render::{RichTextTheme, run_baseline};
use super::state::{RichTextData, RichTextState, measure_width};

impl RichTextData {
    /// The line the cursor is on, numbered among the lines of all the blocks.
    fn cursor_line_key(&self) -> usize {
        let before: usize = self
            .document
            .blocks
            .iter()
            .take(self.cursor.block)
            .map(|b| b.lines.len())
            .sum();
        before + self.cursor.line
    }

    fn cursor_line_text(&self) -> &str {
        self.document
            .blocks
            .get(self.cursor.block)
            .and_then(|b| b.lines.get(self.cursor.line))
            .map_or("", |l| l.text.as_str())
    }

    /// The part of the suggestion the editor shows now, empty when it shows none: it shows while
    /// the editor is focused, has text, has nothing selected or composing, and the cursor is at
    /// the end of the line the suggestion started on.
    pub fn suggestion_rest(&self) -> String {
        let selecting = self.selection.as_ref().is_some_and(|s| !s.is_empty());
        if !self.focused
            || selecting
            || self.ime.composing.is_some()
            || self.document.blocks.iter().all(|b| b.is_empty())
        {
            return String::new();
        }
        self.suggestion.rest_on(
            self.cursor_line_key(),
            self.cursor.col,
            self.cursor_line_text(),
        )
    }

    /// Whether `key_code` accepts the suggestion the editor shows now.
    pub(super) fn accepts_suggestion(&self, key_code: u32) -> bool {
        accepts_key(&self.suggestion_keys, key_code) && !self.suggestion_rest().is_empty()
    }
}

/// Offer `text` from the cursor and draw the editor again if that changed it.
pub(super) fn set(state: &RichTextState, text: String) {
    let changed = state
        .lock()
        .map(|mut d| {
            let (line, col) = (d.cursor_line_key(), d.cursor.col);
            let line_text = d.cursor_line_text().to_string();
            d.suggestion.set_on(&text, line, col, &line_text)
        })
        .unwrap_or(false);
    if changed && let Some(context) = BlincContextState::try_get() {
        let version: Signal<u32> =
            context.use_signal_keyed(&super::editor::version_key(state), || 0);
        version.update(|n| n.wrapping_add(1));
    }
}

/// What the cursor's line draws of the suggestion: its first line, and an ellipsis when there
/// are more.
fn shown_text(rest: &str) -> String {
    match rest.split_once('\n') {
        Some((first, _)) => format!("{first}\u{2026}"),
        None => rest.to_string(),
    }
}

/// The suggestion as drawn: after the cursor, in the face of the text before it.
#[derive(Clone)]
pub(super) struct Ghost {
    x: f32,
    y: f32,
    height: f32,
    text: String,
    font_size: f32,
    weight: FontWeight,
    italic: bool,
    family: FontFamily,
}

impl Ghost {
    /// What names it: a moved or changed suggestion is drawn again.
    pub(super) fn key(&self) -> (u32, u32, String) {
        (self.x.to_bits(), self.y.to_bits(), self.text.clone())
    }
}

pub(super) fn ghost(data: &RichTextData) -> Option<Ghost> {
    let rest = data.suggestion_rest();
    if rest.is_empty() {
        return None;
    }
    let (x, y, height) = data.cursor_geometry()?;
    let line = data.line_index.get(data.cursor_line()?)?;
    // The run the cursor ends, or the last one.
    let local = data.cursor.col.saturating_sub(line.start.col);
    let mut consumed = 0;
    let run = line
        .runs
        .iter()
        .find(|run| {
            consumed += run.text.chars().count();
            local <= consumed
        })
        .or(line.runs.last())?;
    let measure = |text: &str| {
        measure_width(
            text,
            run.font_size,
            run.weight,
            run.italic,
            Some(&run.font_family),
        )
    };
    // What fits in the editor's width.
    let room = (data.wrap_width - x).max(0.0);
    let mut text = shown_text(&rest);
    while measure(&text) > room && text.chars().count() > 1 {
        text.pop();
        text.pop();
        text.push('\u{2026}');
    }
    Some(Ghost {
        x,
        y,
        height,
        text,
        font_size: run.font_size,
        weight: run.weight,
        italic: run.italic,
        family: run.font_family.clone(),
    })
}

/// The greyed text after the cursor. Its colour is the `.blinc-input-suggestion` rule's, which
/// the transparent span takes from the wrapper. Text drops spaces at its start, so they are spent
/// on position instead.
pub(super) fn element(ghost: &Ghost, theme: &RichTextTheme) -> Div {
    let measure = |text: &str| {
        measure_width(
            text,
            ghost.font_size,
            ghost.weight,
            ghost.italic,
            Some(&ghost.family),
        )
    };
    let drawn = ghost.text.trim_start();
    let lead = measure(&ghost.text[..ghost.text.len() - drawn.len()]);
    let width = measure(drawn).ceil() + 1.0;
    let styled = StyledText::from_lines(vec![StyledLine::plain(
        drawn.to_string(),
        Color::TRANSPARENT,
    )]);
    let mut text = rich_text_styled(styled)
        .size(ghost.font_size)
        .weight(ghost.weight)
        .line_height(theme.line_height);
    if ghost.italic {
        text = text.italic();
    }
    if ghost.family.generic == FontFamily::monospace().generic {
        text = text.monospace();
    }
    let baseline = run_baseline(
        ghost.font_size,
        theme.line_height,
        ghost.weight,
        ghost.italic,
    );
    div()
        .class("blinc-input-suggestion")
        .absolute()
        .left(ghost.x + lead)
        .top(ghost.y)
        .w(width)
        .h(ghost.height)
        .pointer_events_none()
        .child(text.w(width).baseline(baseline))
}

/// Keep `state` alive for the effect that offers the suggestion.
pub(super) fn follow(
    state: &RichTextState,
    text: impl blinc_layout::binding::IntoReactive<String>,
) {
    match text.into_reactive() {
        blinc_layout::binding::Reactive::Const(s) => set(state, s),
        bound => {
            let state = Arc::clone(state);
            blinc_core::reactive::effect(move |g| {
                set(&state, bound.read(g).unwrap_or_default());
            });
        }
    }
}
