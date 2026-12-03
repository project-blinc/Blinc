//! The inline suggestion of a code editor: which part of it shows, and how it goes in.

use super::*;
use crate::widgets::suggestion::accepts_key;

impl CodeEditorData {
    /// The part of the suggestion the editor shows now, empty when it shows none: it shows while
    /// the editor is focused, editable, has text, has nothing selected or composing, and the caret
    /// is at the end of the line the suggestion started on.
    pub fn suggestion_rest(&self) -> String {
        let selecting = self
            .selection_start
            .is_some_and(|start| start != self.cursor);
        if !self.focused
            || self.config.read_only
            || self.search_active
            || selecting
            || self.ime.composing.is_some()
            || self.is_empty()
        {
            return String::new();
        }
        self.suggestion.rest(&self.lines, self.cursor)
    }

    /// Whether `key_code` accepts the suggestion the editor shows now.
    pub(super) fn accepts_suggestion(&self, key_code: u32) -> bool {
        accepts_key(&self.suggestion_keys, key_code) && !self.suggestion_rest().is_empty()
    }

    /// Put the suggestion in at the cursor exactly as written: the lines it adds take no
    /// indentation from the line they start from. One undo step.
    pub(super) fn insert_suggestion(&mut self, text: &str) {
        if self.config.read_only {
            return;
        }
        self.push_undo();
        self.delete_selection();
        let start_line = self.cursor.line;
        for (i, part) in text.split('\n').enumerate() {
            if i > 0 {
                self.split_line("");
            }
            for ch in part.chars() {
                self.insert_char(ch);
            }
        }
        for l in start_line..self.lines.len() {
            self.invalidate_highlight_line(l);
        }
        self.sync_highlight_cache();
    }
}

/// Offer `text` from the cursor and draw the editor again if that changed it.
pub(super) fn set_suggestion(state: &SharedCodeEditorState, text: String) {
    let changed = state
        .lock()
        .map(|mut d| {
            let CodeEditorData {
                suggestion,
                lines,
                cursor,
                ..
            } = &mut *d;
            suggestion.set(&text, lines, *cursor)
        })
        .unwrap_or(false);
    if changed {
        refresh_code_editor(state);
    }
}

/// What the line of the cursor draws of the suggestion: its first line, and an ellipsis when
/// there are more.
pub(super) fn shown_text(rest: &str) -> String {
    match rest.split_once('\n') {
        Some((first, _)) => format!("{first}\u{2026}"),
        None => rest.to_string(),
    }
}

/// The greyed run after the text of the cursor's line.
pub(super) fn run(shown: &str, config: &CodeConfig) -> crate::text::Text {
    code_face(text(shown.to_string()), config)
        .class("blinc-input-suggestion")
        .size(config.font_size)
        .no_wrap()
        .no_cursor()
}
