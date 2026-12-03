//! The inline suggestion of a text area: which part of it shows, and the rows it takes.

use super::*;
use crate::widgets::suggestion::accepts_key;

impl TextAreaState {
    /// The part of the suggestion the field shows now: while it is focused, has text, has nothing
    /// selected or composing, and the caret is at the end of the line the suggestion started on.
    pub(super) fn suggestion_rest(&self) -> String {
        let selecting = self
            .selection_start
            .is_some_and(|start| start != self.cursor);
        if !self.visual.is_focused()
            || self.disabled
            || selecting
            || self.ime.composing.is_some()
            || self.is_empty()
        {
            return String::new();
        }
        self.suggestion.rest(&self.lines, self.cursor)
    }

    /// Whether `key_code` accepts the suggestion the field shows now.
    pub(crate) fn accepts_suggestion(&self, key_code: u32) -> bool {
        accepts_key(&self.suggestion_keys, key_code) && !self.suggestion_rest().is_empty()
    }
}

/// The rows the field lists: one per visual line, and one for each line of the suggestion after
/// its first, placed under the caret's row. A row past the visual lines is one of those, and the
/// lines below the caret keep their own numbers.
pub(super) fn row_order(d: &TextAreaState) -> Vec<usize> {
    let count = d.visual_lines.len().max(1);
    let extra = d.suggestion_rest().matches('\n').count();
    if extra == 0 {
        return (0..count).collect();
    }
    let caret = d.visual_line_for_cursor().min(count - 1);
    (0..=caret)
        .chain(count..count + extra)
        .chain(caret + 1..count)
        .collect()
}

/// What the suggestion shows on `row`: its first line after the text of the caret's row, and
/// each later line on the rows made for them.
pub(super) fn suggestion_on_row(d: &TextAreaState, row: usize) -> String {
    let rest = d.suggestion_rest();
    if rest.is_empty() {
        return String::new();
    }
    let count = d.visual_lines.len().max(1);
    let line = if row == d.visual_line_for_cursor() {
        0
    } else if row >= count {
        row - count + 1
    } else {
        return String::new();
    };
    rest.split('\n').nth(line).unwrap_or_default().to_string()
}
