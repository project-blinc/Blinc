//! Code block widget with syntax highlighting
//!
//! Two modes of operation:
//!
//! - **Read-only** via `code("content")` — lightweight display widget, no Stateful overhead
//! - **Editable** via `code_editor(&state)` — full editor with Stateful incremental updates
//!
//! # Read-only Example
//!
//! ```ignore
//! use blinc_layout::prelude::*;
//! use blinc_layout::syntax::{SyntaxConfig, RustHighlighter};
//!
//! code(r#"fn main() { println!("Hello"); }"#)
//!     .syntax(SyntaxConfig::new(RustHighlighter::new()))
//!     .line_numbers(true)
//!     .font_size(14.0)
//! ```
//!
//! # Editable Example
//!
//! ```ignore
//! let state = code_editor_state("let x = 42;");
//! code_editor(&state)
//!     .syntax(SyntaxConfig::new(RustHighlighter::new()))
//!     .line_numbers(true)
//!     .h(400.0)
//!     .on_change(|new_content| {
//!         println!("Content changed: {}", new_content);
//!     })
//! ```
//!
//! # Editor Features
//!
//! **Editing:** Type, Enter (auto-indent), Backspace, Delete, Tab/Shift+Tab (indent/dedent),
//! Cmd+Backspace/Delete (delete word), Cmd+Z/Shift+Z (undo/redo)
//!
//! **Navigation:** Arrow keys, Cmd+Left/Right (word jump), Home (smart: first non-whitespace
//! then col 0), End, Page Up/Down, mouse click, mouse drag selection, double-click word select
//!
//! **Clipboard:** Cmd+A (select all), Cmd+C (copy), Cmd+X (cut), Cmd+V (paste)
//!
//! **Visual:** Syntax highlighting (cached per-line), line numbers, selection highlight,
//! current line highlight, cursor with blink animation, vertical scroll (overflow_y_scroll)

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex};

use blinc_core::{Brush, Color, CornerRadius, Rect};

use crate::canvas::canvas;
use crate::div::{Div, ElementBuilder, ElementTypeId, div};
use crate::element::RenderProps;
use crate::styled_text::StyledText;
use crate::syntax::{SyntaxConfig, SyntaxHighlighter, TokenHit};
use crate::text::text;
use crate::tree::{LayoutNodeId, LayoutTree};
use crate::widgets::cursor::{CursorAnimation, SharedCursorState, cursor_state};
use crate::widgets::scroll::{ScrollPhysics, SharedScrollPhysics};
use crate::widgets::text_area::TextPosition;
use crate::widgets::text_edit;

use crate::widgets::text_input::{
    SharedTextInputData, text_input, text_input_state_with_placeholder,
};
use crate::widgets::text_input::{
    decrement_focus_count, increment_focus_count, request_continuous_redraw_pub,
};

mod bound;
mod diagnostics;
mod find;
mod fold;
mod hscroll;
mod ime;
mod minimap;
pub use control::{
    focus_code_editor, focus_code_editor_deferred, refresh_code_editor, replace_all_code_matches,
    replace_code_match, set_code_top_inset, set_code_value,
};
pub use minimap::code_minimap;
mod control;
mod search;
mod suggestion;
mod window;

pub use diagnostics::{CodeDiagnostic, DiagnosticSeverity, set_code_diagnostics};

use search::*;

// ============================================================================
// Configuration
// ============================================================================

/// Code block configuration
#[derive(Clone)]
#[non_exhaustive]
pub struct CodeConfig {
    /// Font size in pixels
    pub font_size: f32,
    /// Line height multiplier
    pub line_height: f32,
    /// Show line numbers in gutter
    pub line_numbers: bool,
    /// Gutter width (for line numbers)
    pub gutter_width: f32,
    /// Padding inside the code block
    pub padding: f32,
    /// Corner radius over the `.blinc-code` rule's, when set
    pub corner_radius: Option<f32>,
    /// Background over the `.blinc-code` rule's, when set
    pub bg_color: Option<Color>,
    /// Text colour without syntax highlighting, over the `.blinc-code`
    /// rule's, when set
    pub text_color: Option<Color>,
    /// Line number colour over the `.blinc-code-line-number` rule's, when set
    pub line_number_color: Option<Color>,
    /// Caret colour over `--blinc-code-caret`, when set
    pub cursor_color: Option<Color>,
    /// Selection colour over the `.blinc-code-selection` rule's, when set
    pub selection_color: Option<Color>,
    /// Show minimap on the right side
    pub minimap: bool,
    /// Minimap width in pixels
    pub minimap_width: f32,
    /// Show indentation guides
    pub indent_guides: bool,
    /// Indent guide and current line colour over the `.blinc-code-guide`
    /// and `.blinc-code-active-line` rules', when set
    pub indent_guide_color: Option<Color>,
    /// Enable code folding
    pub code_folding: bool,
    /// Enable the find / replace search overlay (Cmd+F to open,
    /// Cmd+G / Cmd+Shift+G next/prev, Cmd+H toggle replace,
    /// Cmd+R toggle regex). Disabled by default — the search bar
    /// is pushed via the legacy overlay manager (a sibling
    /// top-level overlay, not nested under the host's content),
    /// and clicks inside it dismiss the host popover via the
    /// click_outside registry. Opt in for hosts that own the full
    /// viewport; leave off when embedding inside a `cn::popover`
    /// or any host overlay that uses click_outside dismissal.
    pub search_enabled: bool,
    /// Whether the text can be read, selected and copied but not changed.
    pub read_only: bool,
    /// How many columns a tab is: what Tab and Shift+Tab indent and dedent by.
    pub tab_size: usize,
    /// Shown, dimmed, while there is no text.
    pub placeholder: Option<String>,
}

impl Default for CodeConfig {
    fn default() -> Self {
        Self {
            font_size: 13.0,
            line_height: 1.5,
            line_numbers: false,
            gutter_width: 48.0,
            padding: 16.0,
            corner_radius: None,
            bg_color: None,
            text_color: None,
            line_number_color: None,
            cursor_color: None,
            selection_color: None,
            minimap: false,
            minimap_width: 60.0,
            indent_guides: false,
            indent_guide_color: None,
            code_folding: false,
            search_enabled: false,
            read_only: false,
            tab_size: 4,
            placeholder: None,
        }
    }
}

impl CodeConfig {
    /// The height of a row in pixels: the font size times the line height,
    /// whole, so rows laid out one under another are all the same height.
    pub fn line_height_px(&self) -> f32 {
        (self.font_size * self.line_height).round()
    }

    /// The colour plain text is styled with. Without a configured one it is
    /// a placeholder: [`build_styled_line`] leaves such text uncoloured.
    fn plain_ink(&self) -> Color {
        self.text_color.unwrap_or(Color::TRANSPARENT)
    }

    /// Take the colours `highlighter` names. What it leaves unnamed stays as configured, or
    /// with the stylesheet.
    fn take_colors(&mut self, highlighter: &dyn SyntaxHighlighter) {
        self.bg_color = highlighter.background_color().or(self.bg_color);
        self.text_color = highlighter.default_color().or(self.text_color);
        self.line_number_color = highlighter.line_number_color().or(self.line_number_color);
    }
}

/// The caret's colour: `--blinc-code-caret`, else the accent.
fn caret_ink() -> Color {
    crate::ua_styles::stylesheet_color(
        "var(--blinc-code-caret, var(--accent))",
        blinc_theme::ColorToken::Accent,
    )
}

// ============================================================================
// Shared Editor State
// ============================================================================

/// Callback type for content changes
type OnChangeCallback = Arc<dyn Fn(&str) + Send + Sync>;

/// Internal state for code editing
#[derive(Clone)]
pub struct CodeEditorData {
    /// Lines of text
    pub lines: Vec<String>,
    /// Cursor position
    pub cursor: TextPosition,
    /// Selection start (if selecting)
    pub selection_start: Option<TextPosition>,
    /// Whether currently focused
    pub focused: bool,
    /// Canvas-based cursor state
    pub cursor_state: SharedCursorState,
    /// On-change callback
    pub on_change: Option<OnChangeCallback>,
    /// Syntax highlighter
    pub highlighter: Option<Arc<dyn SyntaxHighlighter>>,
    /// Configuration snapshot (updated from builder)
    pub config: CodeConfig,
    /// Undo stack
    pub undo_stack: Vec<UndoEntry>,
    /// Redo stack
    pub redo_stack: Vec<UndoEntry>,
    ime: crate::ime::ImeSession<UndoEntry>,
    /// Cached monospace character width for current font_size.
    /// Avoids calling measure_text() for every cursor/selection calculation.
    mono_char_width: f32,
    /// Font size that mono_char_width was computed for
    mono_char_width_font_size: f32,
    /// Face that mono_char_width was computed in
    mono_char_width_family: Option<String>,
    /// Whether the face gives every printable ASCII character the width of `mono_char_width`.
    mono_fixed: bool,
    /// Cached per-line syntax highlight results. Indexed by line number.
    /// Cleared when content changes on that line.
    highlight_cache: Vec<Option<crate::styled_text::StyledLine>>,
    /// Drag selection anchor (mouse-down position, set to selection_start on drag)
    pub drag_anchor: Option<TextPosition>,
    /// Last click time for double-click detection (ms since epoch)
    last_click_time: f64,
    /// Last click position for double-click detection
    last_click_pos: TextPosition,
    /// Search state
    pub search_active: bool,
    /// Current search query
    pub search_query: String,
    /// Shared text input state for the search bar
    pub search_input_state: SharedTextInputData,
    /// Shared text input state for the replace bar
    pub replace_input_state: SharedTextInputData,
    /// Current replace text
    pub replace_text: String,
    /// Whether regex mode is enabled
    pub search_regex: bool,
    /// Case sensitive search
    pub search_case_sensitive: bool,
    /// Whole word match
    pub search_whole_word: bool,
    /// Whether replace row is visible
    pub replace_active: bool,
    /// Overlay handle for the search bar (if open)
    pub search_overlay_handle: Option<crate::widgets::overlay::OverlayHandle>,
    /// Editor bounds (updated on mouse events for overlay positioning)
    pub editor_bounds: (f32, f32, f32, f32), // (x, y, width, height)
    /// Signal ID for search state changes (repaints the find bar)
    pub search_signal_id: Option<blinc_core::reactive::SignalId>,
    /// Whether the press that started the current drag was on the docked minimap.
    minimap_drag: bool,
    /// Whether the press that started the current drag was on the vertical scrollbar, which the
    /// scroll container's own handlers drive.
    scrollbar_drag: bool,
    /// The editor's own refresh handle, so the find bar can redraw it.
    pub(crate) editor_stateful:
        Option<crate::stateful::SharedState<crate::stateful::TextFieldState>>,
    /// A find bar other than the built-in one is open, so the matches are marked.
    pub find_open: bool,
    /// How much of the top of the view something floats over, such as that bar:
    /// the first line starts below it and the cursor is kept clear of it. Set
    /// with [`set_code_top_inset`].
    top_inset: f32,
    /// The editor's node, as of the last press on it, for giving it the focus again.
    pub(crate) editor_node: Option<LayoutNodeId>,
    /// All match positions: (line, start_col, end_col)
    pub search_matches: Vec<(usize, usize, usize)>,
    /// Why the query matches nothing, when it is a regex that does not compile.
    pub search_error: Option<String>,
    /// Index of the currently focused match
    pub search_match_idx: usize,
    /// Scroll physics for vertical scrolling
    pub scroll_physics: SharedScrollPhysics,
    /// Cached viewport height (content area minus padding)
    pub viewport_height: f32,
    /// The rows, `[first, last)` of those shown, the last build made elements for.
    built_rows: Option<(usize, usize)>,
    /// The span of the code area, `[left, right)` in pixels, the last build made text for.
    built_cols: Option<(f32, f32)>,
    /// Reports the code area's sideways offset, so a pan that nears the edge of the built text
    /// builds more.
    pub(crate) h_ref: crate::selector::ScrollRef,
    /// Folded line ranges: each entry is (start_line, end_line) where
    /// start_line is the line with `{` and end_line is the matching `}`.
    /// Lines start_line+1..end_line are hidden when folded.
    pub folded_regions: Vec<(usize, usize)>,
    /// The lines the folds were last placed on
    fold_basis: Vec<String>,
    /// Diagnostics shown inline; see [`set_code_diagnostics`].
    pub diagnostics: Vec<CodeDiagnostic>,
    /// The code area's sideways scroll. The code area is its own horizontal scroll container
    /// inside the editor's vertical one, so the gutter does not move with it.
    pub h_scroll: SharedScrollPhysics,
    /// The text offered from the caret, shown greyed until it is accepted or typed over.
    pub(crate) suggestion: crate::widgets::suggestion::LineSuggestion,
    /// The keys that accept the suggestion.
    pub(crate) suggestion_keys: Vec<crate::widgets::suggestion::SuggestionKey>,
}

/// A foldable region detected from bracket matching
#[derive(Debug, Clone, Copy)]
pub struct FoldRegion {
    /// Line containing the opening bracket
    pub start_line: usize,
    /// Line containing the closing bracket
    pub end_line: usize,
}

/// Undo/redo entry
#[derive(Debug, Clone)]
pub struct UndoEntry {
    pub lines: Vec<String>,
    pub cursor: TextPosition,
    pub selection_start: Option<TextPosition>,
}

/// Shared code editor state (thread-safe, persists across rebuilds)
pub type SharedCodeEditorState = Arc<Mutex<CodeEditorData>>;

/// Create a new shared code editor state
pub fn code_editor_state(content: impl Into<String>) -> SharedCodeEditorState {
    let content = content.into();
    let lines: Vec<String> = if content.is_empty() {
        vec![String::new()]
    } else {
        content.lines().map(|s| s.to_string()).collect()
    };

    let num_lines = lines.len();
    Arc::new(Mutex::new(CodeEditorData {
        lines,
        cursor: TextPosition::default(),
        selection_start: None,
        focused: false,
        cursor_state: cursor_state(),
        on_change: None,
        highlighter: None,
        config: CodeConfig::default(),
        undo_stack: Vec::new(),
        redo_stack: Vec::new(),
        ime: Default::default(),
        mono_char_width: 0.0,
        mono_char_width_font_size: 0.0,
        mono_char_width_family: None,
        mono_fixed: false,
        highlight_cache: vec![None; num_lines],
        drag_anchor: None,
        last_click_time: 0.0,
        last_click_pos: TextPosition::default(),
        search_active: false,
        search_query: String::new(),
        search_input_state: text_input_state_with_placeholder("Find..."),
        replace_input_state: text_input_state_with_placeholder("Replace..."),
        replace_text: String::new(),
        search_regex: false,
        search_case_sensitive: false,
        search_whole_word: false,
        replace_active: false,
        search_overlay_handle: None,
        editor_bounds: (0.0, 0.0, 800.0, 300.0),
        search_signal_id: None,
        minimap_drag: false,
        scrollbar_drag: false,
        editor_stateful: None,
        diagnostics: Vec::new(),
        h_scroll: Arc::new(Mutex::new(ScrollPhysics::default())),
        find_open: false,
        top_inset: 0.0,
        editor_node: None,
        search_matches: Vec::new(),
        search_error: None,
        search_match_idx: 0,
        scroll_physics: Arc::new(Mutex::new(ScrollPhysics::default())),
        viewport_height: 0.0,
        built_rows: None,
        built_cols: None,
        h_ref: crate::selector::ScrollRef::new(),
        folded_regions: Vec::new(),
        fold_basis: Vec::new(),
        suggestion: Default::default(),
        suggestion_keys: crate::widgets::suggestion::SuggestionKey::DEFAULT.to_vec(),
    }))
}

impl CodeEditorData {
    /// Get full text content
    pub fn value(&self) -> String {
        self.lines.join("\n")
    }

    /// Check if empty
    pub fn is_empty(&self) -> bool {
        self.lines.len() == 1 && self.lines[0].is_empty()
    }

    /// The width of one cell, once measured for the current size and face of a face that gives
    /// every printable ASCII character that width.
    pub(super) fn fixed_cell(&self) -> Option<f32> {
        let current = (self.mono_char_width_font_size - self.config.font_size).abs() <= 0.01
            && self.mono_char_width_family == code_font_family();
        (self.mono_fixed && self.mono_char_width > 0.0 && current).then_some(self.mono_char_width)
    }

    /// Measure text width using monospace font options (matches rendered text). Printable ASCII
    /// in a fixed-width face is its length in cells: a measure of a long line adds up error.
    pub fn measure_mono(&self, text: &str) -> f32 {
        if let Some(cell) = self.fixed_cell()
            && text.bytes().all(|b| (0x20..0x7f).contains(&b))
        {
            return cell * text.len() as f32;
        }
        let opts = crate::text_measure::TextLayoutOptions {
            font_name: code_font_family(),
            generic_font: crate::div::GenericFont::Monospace,
            ..crate::text_measure::TextLayoutOptions::new()
        };
        crate::text_measure::measure_text_with_options(text, self.config.font_size, &opts).width
    }

    /// Get the cached monospace character width, recomputing if font size changed.
    pub fn char_width(&mut self) -> f32 {
        let fs = self.config.font_size;
        let family = code_font_family();
        if (self.mono_char_width_font_size - fs).abs() > 0.01
            || self.mono_char_width <= 0.0
            || self.mono_char_width_family != family
        {
            self.mono_char_width_font_size = fs;
            self.mono_char_width_family = family;
            self.mono_fixed = false;
            self.mono_char_width = self.measure_mono("M");
            self.mono_fixed = ["i", "l", ".", "W", "@"]
                .iter()
                .all(|c| (self.measure_mono(c) - self.mono_char_width).abs() < 0.01);
        }
        self.mono_char_width
    }

    /// Measure the pixel width of `char_count` monospace characters.
    pub fn measure_chars(&mut self, char_count: usize) -> f32 {
        self.char_width() * char_count as f32
    }

    /// Invalidate highlight cache for a specific line
    fn invalidate_highlight_line(&mut self, line: usize) {
        if line < self.highlight_cache.len() {
            self.highlight_cache[line] = None;
        }
    }

    /// Resize highlight cache to match line count
    fn sync_highlight_cache(&mut self) {
        self.highlight_cache.resize(self.lines.len(), None);
    }

    /// Invalidate entire highlight cache
    fn invalidate_all_highlights(&mut self) {
        self.highlight_cache.fill(None);
        self.sync_highlight_cache();
    }

    /// Save current state to undo stack
    pub fn push_undo(&mut self) {
        self.undo_stack.push(UndoEntry {
            lines: self.lines.clone(),
            cursor: self.cursor,
            selection_start: self.selection_start,
        });
        self.redo_stack.clear();
        // Cap undo history
        if self.undo_stack.len() > 200 {
            self.undo_stack.remove(0);
        }
    }

    /// Undo last change
    pub fn undo(&mut self) -> bool {
        if self.config.read_only {
            return false;
        }
        if let Some(entry) = self.undo_stack.pop() {
            self.redo_stack.push(UndoEntry {
                lines: self.lines.clone(),
                cursor: self.cursor,
                selection_start: self.selection_start,
            });
            self.lines = entry.lines;
            self.cursor = entry.cursor;
            self.selection_start = entry.selection_start;
            self.invalidate_all_highlights();
            true
        } else {
            false
        }
    }

    /// Redo last undone change
    pub fn redo(&mut self) -> bool {
        if self.config.read_only {
            return false;
        }
        if let Some(entry) = self.redo_stack.pop() {
            self.undo_stack.push(UndoEntry {
                lines: self.lines.clone(),
                cursor: self.cursor,
                selection_start: self.selection_start,
            });
            self.lines = entry.lines;
            self.cursor = entry.cursor;
            self.selection_start = entry.selection_start;
            self.invalidate_all_highlights();
            true
        } else {
            false
        }
    }

    /// Insert text at cursor position
    pub fn insert(&mut self, text: &str) {
        if self.config.read_only {
            return;
        }
        self.push_undo();
        self.delete_selection();
        let start_line = self.cursor.line;
        for ch in text.chars() {
            if ch == '\n' {
                self.insert_newline();
            } else {
                self.insert_char(ch);
            }
        }
        // Invalidate from start_line to end — inserting/removing lines shifts
        // all subsequent cache entries, so they're all stale
        for l in start_line..self.lines.len() {
            self.invalidate_highlight_line(l);
        }
        self.sync_highlight_cache();
    }

    fn insert_char(&mut self, ch: char) {
        if self.cursor.line < self.lines.len() {
            let line = &mut self.lines[self.cursor.line];
            let byte_pos = char_to_byte_pos(line, self.cursor.column);
            line.insert(byte_pos, ch);
            self.cursor.column += 1;
        }
    }

    fn insert_newline(&mut self) {
        if self.cursor.line < self.lines.len() {
            // Auto-indent: the new line keeps the leading whitespace of the one it starts from.
            let indent: String = self.lines[self.cursor.line]
                .chars()
                .take_while(|c| c.is_whitespace())
                .collect();
            self.split_line(&indent);
        }
    }

    /// Break the line at the cursor. The new line starts with `indent`, then the text that
    /// followed the cursor, and the cursor sits after the indent.
    fn split_line(&mut self, indent: &str) {
        if self.cursor.line < self.lines.len() {
            let current_line = &self.lines[self.cursor.line];
            let byte_pos = char_to_byte_pos(current_line, self.cursor.column);
            let rest = current_line[byte_pos..].to_string();
            self.lines[self.cursor.line] = current_line[..byte_pos].to_string();
            self.cursor.line += 1;
            let new_line = format!("{}{}", indent, rest);
            self.cursor.column = indent.chars().count();
            self.lines.insert(self.cursor.line, new_line);
        }
    }

    /// Delete backward (backspace)
    pub fn delete_backward(&mut self) {
        if self.config.read_only {
            return;
        }
        if self.delete_selection() {
            return;
        }
        self.push_undo();
        let line_removed = self.cursor.column == 0 && self.cursor.line > 0;
        if self.cursor.column > 0 {
            let line = &mut self.lines[self.cursor.line];
            let byte_pos = char_to_byte_pos(line, self.cursor.column - 1);
            let next_byte = char_to_byte_pos(line, self.cursor.column);
            line.replace_range(byte_pos..next_byte, "");
            self.cursor.column -= 1;
        } else if self.cursor.line > 0 {
            let current_line = self.lines.remove(self.cursor.line);
            self.cursor.line -= 1;
            self.cursor.column = self.lines[self.cursor.line].chars().count();
            self.lines[self.cursor.line].push_str(&current_line);
        }
        if line_removed {
            // Line removal shifts all subsequent entries
            self.invalidate_all_highlights();
        } else {
            self.invalidate_highlight_line(self.cursor.line);
            self.sync_highlight_cache();
        }
    }

    /// Delete forward (delete key)
    pub fn delete_forward(&mut self) {
        if self.config.read_only {
            return;
        }
        if self.delete_selection() {
            return;
        }
        self.push_undo();
        let mut line_removed = false;
        if self.cursor.line < self.lines.len() {
            let line_len = self.lines[self.cursor.line].chars().count();
            if self.cursor.column < line_len {
                let line = &mut self.lines[self.cursor.line];
                let byte_pos = char_to_byte_pos(line, self.cursor.column);
                let next_byte = char_to_byte_pos(line, self.cursor.column + 1);
                line.replace_range(byte_pos..next_byte, "");
            } else if self.cursor.line + 1 < self.lines.len() {
                let next_line = self.lines.remove(self.cursor.line + 1);
                self.lines[self.cursor.line].push_str(&next_line);
                line_removed = true;
            }
        }
        if line_removed {
            self.invalidate_all_highlights();
        } else {
            self.invalidate_highlight_line(self.cursor.line);
            self.sync_highlight_cache();
        }
    }

    /// Delete selection. Returns true if a selection was deleted.
    pub fn delete_selection(&mut self) -> bool {
        if self.config.read_only {
            return false;
        }
        if let Some(sel_start) = self.selection_start.take() {
            let (start, end) = order_positions(sel_start, self.cursor);
            if start == end {
                return false;
            }
            self.push_undo();

            if start.line == end.line {
                let line = &mut self.lines[start.line];
                let start_byte = char_to_byte_pos(line, start.column);
                let end_byte = char_to_byte_pos(line, end.column);
                line.replace_range(start_byte..end_byte, "");
            } else {
                let start_byte = char_to_byte_pos(&self.lines[start.line], start.column);
                let end_byte = char_to_byte_pos(&self.lines[end.line], end.column);
                let end_remainder = self.lines[end.line][end_byte..].to_string();
                self.lines[start.line] = self.lines[start.line][..start_byte].to_string();
                self.lines[start.line].push_str(&end_remainder);
                self.lines.drain((start.line + 1)..=end.line);
            }

            self.cursor = start;
            self.selection_start = None;
            self.invalidate_all_highlights();
            true
        } else {
            false
        }
    }

    /// Get selected text
    pub fn selected_text(&self) -> Option<String> {
        let sel_start = self.selection_start?;
        let (start, end) = order_positions(sel_start, self.cursor);
        if start == end {
            return None;
        }

        if start.line == end.line {
            let line = &self.lines[start.line];
            let s = char_to_byte_pos(line, start.column);
            let e = char_to_byte_pos(line, end.column);
            Some(line[s..e].to_string())
        } else {
            let mut result = String::new();
            for (line_idx, line) in self
                .lines
                .iter()
                .enumerate()
                .take(end.line + 1)
                .skip(start.line)
            {
                if line_idx == start.line {
                    let s = char_to_byte_pos(line, start.column);
                    result.push_str(&line[s..]);
                } else if line_idx == end.line {
                    result.push('\n');
                    let e = char_to_byte_pos(line, end.column);
                    result.push_str(&line[..e]);
                } else {
                    result.push('\n');
                    result.push_str(line);
                }
            }
            Some(result)
        }
    }

    /// Select all text
    pub fn select_all(&mut self) {
        self.selection_start = Some(TextPosition::new(0, 0));
        let last_line = self.lines.len().saturating_sub(1);
        let last_col = self.lines.last().map(|l| l.chars().count()).unwrap_or(0);
        self.cursor = TextPosition::new(last_line, last_col);
    }

    // ========================================================================
    // Cursor movement
    // ========================================================================

    pub fn move_left(&mut self, select: bool) {
        if select && self.selection_start.is_none() {
            self.selection_start = Some(self.cursor);
        } else if !select {
            // Collapse selection to start
            if let Some(sel) = self.selection_start.take() {
                let (start, _) = order_positions(sel, self.cursor);
                self.cursor = start;
                return;
            }
        }
        if self.cursor.column > 0 {
            self.cursor.column -= 1;
        } else if let Some(line) = self.line_above(self.cursor.line) {
            self.cursor.line = line;
            self.cursor.column = self.lines[line].chars().count();
        }
    }

    pub fn move_right(&mut self, select: bool) {
        if select && self.selection_start.is_none() {
            self.selection_start = Some(self.cursor);
        } else if !select && let Some(sel) = self.selection_start.take() {
            let (_, end) = order_positions(sel, self.cursor);
            self.cursor = end;
            return;
        }
        if self.cursor.line < self.lines.len() {
            let line_len = self.lines[self.cursor.line].chars().count();
            if self.cursor.column < line_len {
                self.cursor.column += 1;
            } else if let Some(line) = self.line_below(self.cursor.line) {
                self.cursor.line = line;
                self.cursor.column = 0;
            }
        }
    }

    pub fn move_up(&mut self, select: bool) {
        if select && self.selection_start.is_none() {
            self.selection_start = Some(self.cursor);
        } else if !select {
            self.selection_start = None;
        }
        if let Some(line) = self.line_above(self.cursor.line) {
            self.cursor.line = line;
            let line_len = self.lines[line].chars().count();
            self.cursor.column = self.cursor.column.min(line_len);
        }
    }

    pub fn move_down(&mut self, select: bool) {
        if select && self.selection_start.is_none() {
            self.selection_start = Some(self.cursor);
        } else if !select {
            self.selection_start = None;
        }
        if let Some(line) = self.line_below(self.cursor.line) {
            self.cursor.line = line;
            let line_len = self.lines[line].chars().count();
            self.cursor.column = self.cursor.column.min(line_len);
        }
    }

    pub fn move_to_line_start(&mut self, select: bool) {
        if select && self.selection_start.is_none() {
            self.selection_start = Some(self.cursor);
        } else if !select {
            self.selection_start = None;
        }
        self.cursor.column = 0;
    }

    pub fn move_to_line_end(&mut self, select: bool) {
        if select && self.selection_start.is_none() {
            self.selection_start = Some(self.cursor);
        } else if !select {
            self.selection_start = None;
        }
        if self.cursor.line < self.lines.len() {
            self.cursor.column = self.lines[self.cursor.line].chars().count();
        }
    }

    pub fn move_word_left(&mut self, select: bool) {
        if select && self.selection_start.is_none() {
            self.selection_start = Some(self.cursor);
        } else if !select {
            self.selection_start = None;
        }
        if self.cursor.column == 0
            && let Some(line) = self.line_above(self.cursor.line)
        {
            self.cursor.line = line;
            self.cursor.column = self.lines[line].chars().count();
        } else if self.cursor.line < self.lines.len() {
            self.cursor.column =
                text_edit::word_boundary_left(&self.lines[self.cursor.line], self.cursor.column);
        }
    }

    pub fn move_word_right(&mut self, select: bool) {
        if select && self.selection_start.is_none() {
            self.selection_start = Some(self.cursor);
        } else if !select {
            self.selection_start = None;
        }
        if self.cursor.line < self.lines.len() {
            let line_len = self.lines[self.cursor.line].chars().count();
            if self.cursor.column >= line_len
                && let Some(line) = self.line_below(self.cursor.line)
            {
                self.cursor.line = line;
                self.cursor.column = 0;
            } else {
                self.cursor.column = text_edit::word_boundary_right(
                    &self.lines[self.cursor.line],
                    self.cursor.column,
                );
            }
        }
    }

    /// Delete word backward (Ctrl/Cmd+Backspace)
    pub fn delete_word_backward(&mut self) {
        if self.config.read_only {
            return;
        }
        if self.delete_selection() {
            return;
        }
        self.push_undo();
        if self.cursor.column == 0 && self.cursor.line > 0 {
            // Merge with previous line
            let current_line = self.lines.remove(self.cursor.line);
            self.cursor.line -= 1;
            self.cursor.column = self.lines[self.cursor.line].chars().count();
            self.lines[self.cursor.line].push_str(&current_line);
            self.invalidate_all_highlights();
        } else if self.cursor.line < self.lines.len() {
            let new_col =
                text_edit::word_boundary_left(&self.lines[self.cursor.line], self.cursor.column);
            let line = &mut self.lines[self.cursor.line];
            let start_byte = char_to_byte_pos(line, new_col);
            let end_byte = char_to_byte_pos(line, self.cursor.column);
            line.replace_range(start_byte..end_byte, "");
            self.cursor.column = new_col;
            self.invalidate_highlight_line(self.cursor.line);
            self.sync_highlight_cache();
        }
    }

    /// Delete word forward (Ctrl/Cmd+Delete)
    pub fn delete_word_forward(&mut self) {
        if self.config.read_only {
            return;
        }
        if self.delete_selection() {
            return;
        }
        self.push_undo();
        if self.cursor.line < self.lines.len() {
            let line_len = self.lines[self.cursor.line].chars().count();
            if self.cursor.column >= line_len && self.cursor.line + 1 < self.lines.len() {
                let next_line = self.lines.remove(self.cursor.line + 1);
                self.lines[self.cursor.line].push_str(&next_line);
                self.invalidate_all_highlights();
            } else {
                let new_col = text_edit::word_boundary_right(
                    &self.lines[self.cursor.line],
                    self.cursor.column,
                );
                let line = &mut self.lines[self.cursor.line];
                let start_byte = char_to_byte_pos(line, self.cursor.column);
                let end_byte = char_to_byte_pos(line, new_col);
                line.replace_range(start_byte..end_byte, "");
                self.invalidate_highlight_line(self.cursor.line);
                self.sync_highlight_cache();
            }
        }
    }

    /// Smart Home: toggle between first non-whitespace and column 0
    pub fn move_to_line_start_smart(&mut self, select: bool) {
        if select && self.selection_start.is_none() {
            self.selection_start = Some(self.cursor);
        } else if !select {
            self.selection_start = None;
        }
        if self.cursor.line < self.lines.len() {
            let line = &self.lines[self.cursor.line];
            let first_non_ws = line.chars().take_while(|c| c.is_whitespace()).count();
            if self.cursor.column == first_non_ws || first_non_ws == line.chars().count() {
                self.cursor.column = 0;
            } else {
                self.cursor.column = first_non_ws;
            }
        }
    }

    /// Page Up: move cursor up by viewport_height / line_height lines
    pub fn page_up(&mut self, select: bool) {
        if select && self.selection_start.is_none() {
            self.selection_start = Some(self.cursor);
        } else if !select {
            self.selection_start = None;
        }
        let line_height = self.config.line_height_px();
        let page_lines = (self.view_height() / line_height).floor() as usize;
        let row = self.row_of(self.cursor.line);
        self.cursor.line = self.line_at_row(row.saturating_sub(page_lines.max(1)));
        let line_len = self.lines[self.cursor.line].chars().count();
        self.cursor.column = self.cursor.column.min(line_len);
    }

    /// Page Down: move cursor down by viewport_height / line_height lines
    pub fn page_down(&mut self, select: bool) {
        if select && self.selection_start.is_none() {
            self.selection_start = Some(self.cursor);
        } else if !select {
            self.selection_start = None;
        }
        let line_height = self.config.line_height_px();
        let page_lines = (self.view_height() / line_height).floor() as usize;
        let row = self.row_of(self.cursor.line);
        self.cursor.line = self.line_at_row(row + page_lines.max(1));
        let line_len = self.lines[self.cursor.line].chars().count();
        self.cursor.column = self.cursor.column.min(line_len);
    }

    /// Indent selected lines (Tab with selection) or indent at cursor
    pub fn indent_lines(&mut self) {
        if self.config.read_only {
            return;
        }
        let width = self.config.tab_size.max(1);
        let indent = " ".repeat(width);
        if let Some(sel_start) = self.selection_start {
            let (start, end) = order_positions(sel_start, self.cursor);
            self.push_undo();
            for line_idx in start.line..=end.line {
                if line_idx < self.lines.len() {
                    self.lines[line_idx] = format!("{indent}{}", self.lines[line_idx]);
                    self.invalidate_highlight_line(line_idx);
                }
            }
            // Adjust selection and cursor columns
            self.selection_start = Some(TextPosition::new(start.line, start.column + width));
            self.cursor = TextPosition::new(end.line, end.column + width);
            self.sync_highlight_cache();
        } else {
            self.insert(&indent);
        }
    }

    /// Dedent selected lines (Shift+Tab)
    pub fn dedent_lines(&mut self) {
        if self.config.read_only {
            return;
        }
        let width = self.config.tab_size.max(1);
        let (start_line, end_line) = if let Some(sel_start) = self.selection_start {
            let (start, end) = order_positions(sel_start, self.cursor);
            (start.line, end.line)
        } else {
            (self.cursor.line, self.cursor.line)
        };
        self.push_undo();
        for line_idx in start_line..=end_line {
            if line_idx < self.lines.len() {
                let line = &self.lines[line_idx];
                let spaces = line.chars().take(width).take_while(|c| *c == ' ').count();
                if spaces > 0 {
                    self.lines[line_idx] = self.lines[line_idx][spaces..].to_string();
                    self.invalidate_highlight_line(line_idx);
                }
            }
        }
        // Adjust cursor column
        if self.cursor.line < self.lines.len() {
            let line_len = self.lines[self.cursor.line].chars().count();
            self.cursor.column = self.cursor.column.saturating_sub(width).min(line_len);
        }
        if let Some(ref mut sel) = self.selection_start {
            sel.column = sel.column.saturating_sub(width);
        }
        self.sync_highlight_cache();
    }

    /// Position cursor from click coordinates
    pub fn cursor_from_click(&mut self, x: f32, y: f32) {
        self.cursor = self.position_at(x, y);
        self.selection_start = None;
    }

    /// The position in the text nearest `(x, y)`, measured from the first row's top left.
    fn position_at(&mut self, x: f32, y: f32) -> TextPosition {
        let line_height = self.config.line_height_px();
        let line_idx = self.line_at_row((y / line_height).floor() as usize);

        let line = self.lines[line_idx].clone();
        let char_count = line.chars().count();
        let mut best_col = char_count;
        for col in 0..=char_count {
            let text_before: String = line.chars().take(col).collect();
            let w = self.measure_mono(&text_before);
            if w >= x {
                if col > 0 {
                    let prev: String = line.chars().take(col - 1).collect();
                    let prev_w = self.measure_mono(&prev);
                    best_col = if (x - prev_w).abs() < (x - w).abs() {
                        col - 1
                    } else {
                        col
                    };
                } else {
                    best_col = 0;
                }
                break;
            }
        }

        TextPosition::new(line_idx, best_col)
    }

    /// The space above the first line: the padding, and the room under whatever
    /// floats over the top of the view.
    pub(crate) fn top_pad(&self) -> f32 {
        self.config.padding + self.top_inset
    }

    /// Total content height in pixels (includes padding)
    pub fn content_height(&self) -> f32 {
        let line_height = self.config.line_height_px();
        let pad = self.top_pad() + self.config.padding;
        self.visible_lines().len() as f32 * line_height + pad
    }

    /// The height of the view: the box as laid out, or the height asked for before that.
    fn view_height(&self) -> f32 {
        let laid_out = self
            .scroll_physics
            .lock()
            .map_or(0.0, |p| p.viewport_height);
        if laid_out > 0.0 {
            laid_out
        } else {
            self.viewport_height
        }
    }

    /// Whether the cursor's row is at least partly in the view.
    pub(crate) fn cursor_in_view(&self) -> bool {
        let line_height = self.config.line_height_px();
        let top = self.row_of(self.cursor.line) as f32 * line_height + self.top_pad();
        let offset = self.scroll_physics.lock().map_or(0.0, |p| -p.offset_y);
        top + line_height > offset && top < offset + self.view_height()
    }

    /// Ensure cursor is within the visible scroll viewport.
    /// Only scrolls when cursor would be outside the visible area.
    pub fn ensure_cursor_visible(&mut self) {
        self.settle_folds();
        self.reveal_cursor();
        self.keep_caret_in_view_x();
        let line_height = self.config.line_height_px();
        let (pad, covered) = (self.top_pad(), self.top_inset);
        let viewport = self.view_height();
        if viewport <= 0.0 {
            return;
        }

        // Cursor Y in scroll content coordinates (includes top padding)
        let cursor_y = self.row_of(self.cursor.line) as f32 * line_height + pad;
        let cursor_bottom = cursor_y + line_height;

        let mut physics = self.scroll_physics.lock().unwrap();
        let current_offset = -physics.offset_y;
        let visible_bottom = current_offset + viewport;

        // Only scroll if cursor is outside the visible range, which starts below
        // what covers the top of the view.
        let clear_top = cursor_y - covered;
        if clear_top >= current_offset && cursor_bottom <= visible_bottom {
            return; // Cursor is visible, no scroll needed
        }

        let mut new_offset = current_offset;
        if clear_top < current_offset {
            new_offset = clear_top;
        }
        if cursor_bottom > visible_bottom {
            new_offset = cursor_bottom - viewport;
        }

        let content = physics.fitted_height(self.content_height(), viewport);
        let max_scroll = (content - viewport).max(0.0);
        new_offset = new_offset.clamp(0.0, max_scroll);
        physics.offset_y = -new_offset;
    }

    /// Reset cursor blink
    pub fn reset_cursor_blink(&self) {
        if let Ok(mut cs) = self.cursor_state.lock() {
            cs.reset_blink();
        }
    }
}

/// Convert character position to byte position
fn char_to_byte_pos(s: &str, char_pos: usize) -> usize {
    s.char_indices()
        .nth(char_pos)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

/// Order two positions (earlier, later)
fn order_positions(a: TextPosition, b: TextPosition) -> (TextPosition, TextPosition) {
    if a.line < b.line || (a.line == b.line && a.column <= b.column) {
        (a, b)
    } else {
        (b, a)
    }
}

// ============================================================================
// Read-only Code Widget
// ============================================================================

/// Read-only code block widget
///
/// For editable code, use `code_editor()` instead.
pub struct Code {
    inner: Div,
    content: String,
    /// The text to follow, for a block made with [`Code::bound`].
    source: Option<crate::binding::Reactive<String>>,
    config: CodeConfig,
    highlighter: Option<Arc<dyn SyntaxHighlighter>>,
}

impl Deref for Code {
    type Target = Div;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for Code {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl Code {
    pub fn new(content: impl Into<String>) -> Self {
        let content = content.into();
        let config = CodeConfig::default();
        let mut code = Self {
            inner: Div::new(),
            content,
            source: None,
            config,
            highlighter: None,
        };
        code.rebuild_inner();
        code
    }

    /// A block that shows the text `source` holds, followed in place: a change rebuilds only
    /// the lines it touched, and the gutter follows the line count.
    pub fn bound(source: impl crate::binding::IntoReactive<String>) -> Self {
        use crate::binding::Reactive;
        match source.into_reactive() {
            Reactive::Const(text) => Self::new(text),
            source => {
                let mut code = Self::new(String::new());
                code.source = Some(source);
                code.rebuild_inner();
                code
            }
        }
    }

    fn rebuild_inner(&mut self) {
        self.inner = self.create_visual_structure();
    }

    pub fn line_numbers(mut self, enabled: bool) -> Self {
        self.config.line_numbers = enabled;
        self.rebuild_inner();
        self
    }

    pub fn syntax(mut self, config: SyntaxConfig) -> Self {
        self.config.take_colors(config.highlighter());
        self.highlighter = Some(config.into_arc());
        self.rebuild_inner();
        self
    }

    pub fn font_size(mut self, size: f32) -> Self {
        self.config.font_size = size;
        self.rebuild_inner();
        self
    }

    pub fn line_height(mut self, multiplier: f32) -> Self {
        self.config.line_height = multiplier;
        self.rebuild_inner();
        self
    }

    pub fn padding(mut self, padding: f32) -> Self {
        self.config.padding = padding;
        self.rebuild_inner();
        self
    }

    pub fn code_bg(mut self, color: Color) -> Self {
        self.config.bg_color = Some(color);
        self
    }

    pub fn text_color(mut self, color: Color) -> Self {
        self.config.text_color = Some(color);
        self
    }

    fn get_styled_content(&self) -> StyledText {
        if let Some(ref highlighter) = self.highlighter {
            highlighter.highlight(&self.content)
        } else {
            StyledText::plain(&self.content, self.config.plain_ink())
        }
    }

    fn create_visual_structure(&self) -> Div {
        let mut container = div().class("blinc-code").flex_row().overflow_clip();
        if let Some(radius) = self.config.corner_radius {
            container = container.rounded(radius);
        }
        if let Some(bg) = self.config.bg_color {
            container = container.bg(bg);
        }
        if let Some(source) = &self.source {
            return bound::structure(
                source.clone(),
                self.highlighter.clone(),
                &self.config,
                container,
            );
        }

        let styled = self.get_styled_content();
        let line_height_px = self.config.line_height_px();
        let num_lines = styled.line_count().max(1);

        if self.config.line_numbers {
            let visible: Vec<usize> = (0..num_lines).collect();
            container = container.child(build_gutter(
                &visible,
                line_height_px,
                &self.config,
                &[],
                &[],
                None,
                (self.config.padding, self.config.padding),
            ));
        }

        let mut code_area = div()
            .flex_col()
            .flex_grow()
            .padding_x_px(self.config.padding)
            .padding_y_px(self.config.padding);

        for styled_line in &styled.lines {
            code_area = code_area.child(build_styled_line(
                styled_line,
                &self.config,
                line_height_px,
                None,
            ));
        }

        container.child(scroll_sideways(code_area))
    }

    // Shadowed Div methods
    pub fn w(mut self, px: f32) -> Self {
        self.inner = std::mem::take(&mut self.inner).w(px);
        self
    }
    pub fn h(mut self, px: f32) -> Self {
        self.inner = std::mem::take(&mut self.inner).h(px);
        self
    }
    pub fn w_full(mut self) -> Self {
        self.inner = std::mem::take(&mut self.inner).w_full();
        self
    }
    pub fn rounded(mut self, radius: f32) -> Self {
        self.config.corner_radius = Some(radius);
        self
    }
    pub fn border(mut self, width: f32, color: Color) -> Self {
        self.inner = std::mem::take(&mut self.inner).border(width, color);
        self
    }
    pub fn m(mut self, value: f32) -> Self {
        self.inner = std::mem::take(&mut self.inner).m(value);
        self
    }
    pub fn mt(mut self, value: f32) -> Self {
        self.inner = std::mem::take(&mut self.inner).mt(value);
        self
    }
    pub fn mb(mut self, value: f32) -> Self {
        self.inner = std::mem::take(&mut self.inner).mb(value);
        self
    }
}

impl ElementBuilder for Code {
    fn build(&self, tree: &mut LayoutTree) -> LayoutNodeId {
        self.inner.build(tree)
    }
    fn render_props(&self) -> RenderProps {
        self.inner.render_props()
    }
    fn children_builders(&self) -> &[Box<dyn ElementBuilder>] {
        self.inner.children_builders()
    }
    fn element_type_id(&self) -> ElementTypeId {
        ElementTypeId::Div
    }
    fn semantic_type_name(&self) -> Option<&'static str> {
        Some("code")
    }
    fn event_handlers(&self) -> Option<&crate::event_handler::EventHandlers> {
        ElementBuilder::event_handlers(&self.inner)
    }
    fn layout_style(&self) -> Option<&taffy::Style> {
        self.inner.layout_style()
    }
    fn element_classes(&self) -> &[std::sync::Arc<str>] {
        ElementBuilder::element_classes(&self.inner)
    }
    fn element_id(&self) -> Option<&str> {
        ElementBuilder::element_id(&self.inner)
    }
}

// ============================================================================
// Editable Code Editor Widget (Stateful, incremental updates)
// ============================================================================

/// Editable code editor widget using Stateful for incremental updates
pub struct CodeEditor {
    inner: crate::stateful::Stateful<crate::stateful::TextFieldState>,
    state: SharedCodeEditorState,
    /// Reports the scroll offset, so the rows built follow the view.
    scroll_ref: crate::selector::ScrollRef,
    /// Unique instance key for state persistence
    instance_key: String,
}

impl CodeEditor {
    #[track_caller]
    pub fn new(state: &SharedCodeEditorState) -> Self {
        use crate::stateful::{
            SharedState, StateTransitions, Stateful, StatefulInner, TextFieldState,
            refresh_stateful,
        };
        use blinc_core::events::event_types;

        let instance_key = crate::InstanceKey::new("code_editor").get().to_string();
        let state_key = format!("_code_editor_{}", instance_key);
        let shared_state = crate::stateful::use_fsm_keyed::<_, TextFieldState>(
            &state_key,
            TextFieldState::default(),
        );
        if let Ok(mut d) = state.lock() {
            d.editor_stateful = Some(Arc::clone(&shared_state));
        }

        let data_for_click = Arc::clone(state);
        let data_for_resize = Arc::clone(state);
        let data_for_drag = Arc::clone(state);
        let data_for_key = Arc::clone(state);
        let data_for_text = Arc::clone(state);
        let shared_for_click = Arc::clone(&shared_state);
        let shared_for_drag = Arc::clone(&shared_state);
        let shared_for_key = Arc::clone(&shared_state);
        let shared_for_text = Arc::clone(&shared_state);

        let mut inner = Stateful::with_shared_state(Arc::clone(&shared_state))
            .on_mouse_down(move |ctx| {
                ime::commit(&data_for_click);
                let click_x = ctx.local_x;
                let click_y = ctx.local_y;

                {
                    let mut d = match data_for_click.lock() {
                        Ok(d) => d,
                        Err(_) => return,
                    };
                    d.editor_node = Some(ctx.node_id);

                    // Store editor bounds for overlay positioning
                    d.editor_bounds = (
                        ctx.bounds_x,
                        ctx.bounds_y,
                        ctx.bounds_width,
                        ctx.bounds_height,
                    );

                    // A press on the scrollbar is the scroll container's; one on the docked
                    // minimap scrolls. Neither places the caret.
                    d.scrollbar_drag = d.scroll_physics.lock().is_ok_and(|p| {
                        p.hit_test_scrollbar(click_x, click_y)
                            != crate::widgets::scroll::ScrollbarHitResult::None
                    });
                    if d.scrollbar_drag {
                        d.minimap_drag = false;
                        return;
                    }
                    d.minimap_drag =
                        d.config.minimap && click_x >= ctx.bounds_width - d.config.minimap_width;
                    if d.minimap_drag {
                        drop(d);
                        minimap::scroll_to(&data_for_click, click_y, ctx.bounds_height);
                        return;
                    }

                    // Focus via FSM
                    {
                        let mut shared = shared_for_click.lock().unwrap();
                        if !shared.state.is_focused()
                            && let Some(new_state) = shared
                                .state
                                .on_event(event_types::POINTER_DOWN)
                                .or_else(|| shared.state.on_event(event_types::FOCUS))
                        {
                            shared.state = new_state;
                            shared.needs_visual_update = true;
                        }
                    }

                    if !d.focused {
                        d.focused = true;
                        increment_focus_count();
                        request_continuous_redraw_pub();
                    }

                    // Bump the focus-tap generation counter and
                    // register this node id as the generic focused
                    // editable so the mobile runner's
                    // scroll-into-view helper picks this up. See
                    // `text_input::focus_tap_generation` for the
                    // rationale and `RenderTree::scroll_focused_text_input_above_keyboard`
                    // for the consumer.
                    //
                    // The blur callback captures `state` so
                    // `blur_all_text_inputs` (called when the user
                    // taps outside any editable widget) can flip
                    // `d.focused = false`, hide the cursor, and
                    // decrement the focus count — which dismisses
                    // the soft keyboard. Without this, tapping
                    // outside the editor would leave it visually
                    // focused with the keyboard still up.
                    crate::widgets::text_input::bump_focus_tap_generation();
                    let blur_state = Arc::clone(&data_for_click);
                    crate::widgets::text_input::set_focused_editable_node(
                        ctx.node_id,
                        Some(Box::new(move || {
                            if let Ok(mut d) = blur_state.lock()
                                && d.focused
                            {
                                d.focused = false;
                                d.selection_start = None;
                                if let Ok(mut cs) = d.cursor_state.lock() {
                                    cs.visible = false;
                                }
                                decrement_focus_count();
                            }
                        })),
                    );

                    // Don't close search on code click — use Escape or close button

                    // Account for gutter, padding, and scroll in click coordinates
                    let gutter_w = if d.config.line_numbers || d.config.code_folding {
                        d.config.gutter_width
                    } else {
                        0.0
                    };
                    let scroll_offset = d.scroll_physics.lock().map(|p| -p.offset_y).unwrap_or(0.0);
                    let adjusted_y = (click_y - d.top_pad() + scroll_offset).max(0.0);

                    // Check if click is in the gutter → toggle fold only, skip cursor logic
                    if d.config.code_folding && click_x < gutter_w {
                        let line_height = d.config.line_height_px();
                        let line_idx = d.line_at_row((adjusted_y / line_height).floor() as usize);
                        d.toggle_fold(line_idx);
                        d.invalidate_all_highlights();
                        // Don't touch cursor, selection, or drag state
                    } else {
                        // Code area click — position cursor
                        let adjusted_x =
                            (click_x - gutter_w - d.config.padding).max(0.0) + d.scroll_x();
                        d.cursor_from_click(adjusted_x, adjusted_y);

                        // Double-click detection: select word
                        let now = web_time::SystemTime::now()
                            .duration_since(web_time::UNIX_EPOCH)
                            .map(|t| t.as_secs_f64() * 1000.0)
                            .unwrap_or(0.0);
                        let is_double_click =
                            (now - d.last_click_time) < 350.0 && d.last_click_pos == d.cursor;
                        d.last_click_time = now;
                        d.last_click_pos = d.cursor;

                        let touch = crate::widgets::text_input::is_touch_input();

                        if is_double_click && d.cursor.line < d.lines.len() {
                            let line = &d.lines[d.cursor.line];
                            let (start, end) = text_edit::word_at_position(
                                line,
                                d.cursor.column.min(line.chars().count().saturating_sub(1)),
                            );
                            d.selection_start = Some(TextPosition::new(d.cursor.line, start));
                            d.cursor.column = end;
                            d.drag_anchor = None;
                            // On touch: heavier impact + show native
                            // edit menu over the selected word.
                            if touch {
                                crate::widgets::text_edit::haptic_impact_light();
                                use crate::widgets::text_edit::edit_menu_actions;
                                crate::widgets::text_edit::show_edit_menu(
                                    ctx.bounds_x + click_x,
                                    ctx.bounds_y + click_y,
                                    ctx.bounds_x + click_x,
                                    ctx.bounds_y + click_y,
                                    0.0,
                                    d.config.line_height_px(),
                                    if d.config.read_only {
                                        edit_menu_actions::COPY | edit_menu_actions::SELECT_ALL
                                    } else {
                                        edit_menu_actions::CUT
                                            | edit_menu_actions::COPY
                                            | edit_menu_actions::PASTE
                                            | edit_menu_actions::SELECT_ALL
                                    },
                                );
                            }
                        } else if touch {
                            // Single touch: position cursor only,
                            // no drag anchor, light haptic. Also
                            // arm the long-press timer so a press-
                            // and-hold of 500 ms selects the word
                            // under the finger and shows the edit
                            // menu — matches the iOS UITextField
                            // long-press UX and stays consistent
                            // with the double-tap behavior above.
                            d.drag_anchor = None;
                            let line_height = d.config.line_height_px();
                            let captured_cursor = d.cursor;
                            crate::widgets::text_edit::haptic_selection();
                            crate::widgets::text_edit::hide_edit_menu();
                            let data_for_long_press = Arc::clone(&data_for_click);
                            let shared_for_long_press = Arc::clone(&shared_for_click);
                            crate::widgets::text_input::arm_long_press_timer(
                                ctx.bounds_x + click_x,
                                ctx.bounds_y + click_y,
                                line_height,
                                Some(Box::new(move || {
                                    let did_update = {
                                        let mut d = match data_for_long_press.lock() {
                                            Ok(d) => d,
                                            Err(_) => return,
                                        };
                                        if !d.focused || captured_cursor.line >= d.lines.len() {
                                            return;
                                        }
                                        let line = &d.lines[captured_cursor.line];
                                        let line_chars = line.chars().count();
                                        if line_chars == 0 {
                                            return;
                                        }
                                        let col = captured_cursor
                                            .column
                                            .min(line_chars.saturating_sub(1));
                                        let (start, end) = text_edit::word_at_position(line, col);
                                        if start == end {
                                            return;
                                        }
                                        d.selection_start =
                                            Some(TextPosition::new(captured_cursor.line, start));
                                        d.cursor = TextPosition::new(captured_cursor.line, end);
                                        d.drag_anchor = None;
                                        true
                                    };
                                    if did_update {
                                        refresh_stateful(&shared_for_long_press);
                                    }
                                })),
                            );
                        } else {
                            d.drag_anchor = Some(d.cursor);
                        }
                        d.reset_cursor_blink();
                    }
                }

                refresh_stateful(&shared_for_click);
            })
            .on_event(event_types::DRAG, move |ctx| {
                let mut d = match data_for_drag.lock() {
                    Ok(d) => d,
                    Err(_) => return,
                };
                if d.scrollbar_drag {
                    return;
                }
                if d.minimap_drag {
                    drop(d);
                    minimap::scroll_to(&data_for_drag, ctx.local_y, ctx.bounds_height);
                    return;
                }
                if !d.focused {
                    return;
                }

                let gutter_offset = if d.config.line_numbers || d.config.code_folding {
                    d.config.gutter_width
                } else {
                    0.0
                };
                let adjusted_x =
                    (ctx.local_x - gutter_offset - d.config.padding).max(0.0) + d.scroll_x();
                let scroll_offset = d.scroll_physics.lock().map(|p| -p.offset_y).unwrap_or(0.0);
                let adjusted_y = (ctx.local_y - d.top_pad() + scroll_offset).max(0.0);

                // Move cursor to drag position (selection_start stays at mouse-down position)
                let new_cursor = d.position_at(adjusted_x, adjusted_y);

                if crate::widgets::text_input::is_touch_input() {
                    // Touch drag = move cursor without starting a
                    // selection. Each step gets a subtle haptic so
                    // the user feels the cursor traveling between
                    // characters / lines, matching the iOS
                    // UITextField cursor-drag UX.
                    //
                    // Also drift-cancel the long-press timer so a
                    // real cursor drag doesn't also fire the paste
                    // menu mid-gesture.
                    crate::widgets::text_input::check_long_press_drift(ctx.mouse_x, ctx.mouse_y);
                    if new_cursor != d.cursor {
                        d.cursor = new_cursor;
                        d.selection_start = None;
                        d.drag_anchor = None;
                        crate::widgets::text_edit::haptic_selection();
                    }
                } else {
                    d.cursor = new_cursor;
                    // Set selection from drag anchor to current cursor
                    if let Some(anchor) = d.drag_anchor {
                        if anchor != d.cursor {
                            d.selection_start = Some(anchor);
                        } else {
                            d.selection_start = None;
                        }
                    }
                }

                drop(d);
                crate::stateful::refresh_stateful(&shared_for_drag);
            })
            .on_event(event_types::TEXT_INPUT, move |ctx| {
                if ctx.command_modifier()
                    || !ctx
                        .key_char
                        .is_some_and(|ch| !ch.is_control() || ch == '\t')
                {
                    return;
                }
                ime::commit(&data_for_text);
                // Called once the editor is unlocked: a callback may read or edit it.
                let mut changed: Option<(OnChangeCallback, String)> = None;
                let needs_refresh = {
                    let mut d = match data_for_text.lock() {
                        Ok(d) => d,
                        Err(_) => return,
                    };
                    if !d.focused || d.config.read_only {
                        return;
                    }
                    // Skip control characters and modifier combos (Cmd+C/V/Z etc.)
                    if ctx.command_modifier() {
                        return;
                    }
                    if let Some(c) = ctx.key_char {
                        if c.is_control() && c != '\t' {
                            return;
                        }
                        if d.search_active {
                            // text_input widget handles search input;
                            // don't insert into code while searching
                        } else {
                            d.insert(&c.to_string());
                            d.reset_cursor_blink();
                            d.ensure_cursor_visible();
                            changed = d.on_change.clone().map(|cb| (cb, d.value()));
                        }
                        true
                    } else {
                        false
                    }
                };
                if let Some((cb, value)) = changed {
                    cb(&value);
                }
                if needs_refresh {
                    refresh_stateful(&shared_for_text);
                }
            })
            .on_key_down(move |ctx| {
                if matches!(ctx.key_code, 8 | 13 | 27 | 35..=40 | 46)
                    || (ctx.command_modifier()
                        && matches!(ctx.key_code, 65 | 67 | 86 | 88 | 89 | 90))
                {
                    ime::commit(&data_for_key);
                }
                // Called once the editor is unlocked: a callback may read or edit it.
                let mut changed: Option<(OnChangeCallback, String)> = None;
                let needs_refresh = {
                    let mut d = match data_for_key.lock() {
                        Ok(d) => d,
                        Err(_) => return,
                    };
                    if !d.focused {
                        return;
                    }

                    // When search is active, only allow specific keys through
                    if d.search_active {
                        let mod_key = ctx.command_modifier();
                        if !mod_key {
                            if ctx.key_code == 27 {
                                close_search_overlay(&mut d);
                                drop(d);
                                refresh_stateful(&shared_for_key);
                            }
                            return;
                        }
                        // Only allow Cmd+F, Cmd+G, Cmd+H, Cmd+R through to code editor
                        // Block everything else (Cmd+A, Cmd+C etc. go to text_input)
                        match ctx.key_code {
                            70 | 71 | 72 | 82 => {} // F, G, H, R — fall through
                            _ => return,
                        }
                    }

                    let mut cursor_changed = true;
                    let mut text_changed = false;
                    let mut needs_visual_refresh = false;
                    // The find bar shows what a shortcut changed: its count, toggles and replace row.
                    let mut search_changed = false;

                    // Platform modifier: Cmd on macOS, Ctrl elsewhere
                    let mod_key = ctx.command_modifier();

                    match ctx.key_code {
                        9 | 13 | 35 | 39
                            if !ctx.shift && !mod_key && d.accepts_suggestion(ctx.key_code) =>
                        {
                            // The suggestion goes in at the cursor. The key does nothing else.
                            let rest = d.suggestion_rest();
                            d.insert_suggestion(&rest);
                            text_changed = true;
                            ctx.prevent_default();
                        }
                        // Nothing changes a read-only editor.
                        8 | 9 | 13 | 127 if d.config.read_only => cursor_changed = false,
                        8 => {
                            // Backspace / Cmd+Backspace
                            if mod_key {
                                d.delete_word_backward();
                            } else {
                                d.delete_backward();
                            }
                            text_changed = true;
                        }
                        127 => {
                            // Delete / Cmd+Delete
                            if mod_key {
                                d.delete_word_forward();
                            } else {
                                d.delete_forward();
                            }
                            text_changed = true;
                        }
                        13 => {
                            d.insert("\n");
                            text_changed = true;
                        }
                        37 => {
                            // Left / Cmd+Left
                            if mod_key {
                                d.move_word_left(ctx.shift);
                            } else {
                                d.move_left(ctx.shift);
                            }
                        }
                        39 => {
                            // Right / Cmd+Right
                            if mod_key {
                                d.move_word_right(ctx.shift);
                            } else {
                                d.move_right(ctx.shift);
                            }
                        }
                        38 => {
                            // Up
                            d.move_up(ctx.shift);
                        }
                        40 => {
                            // Down
                            d.move_down(ctx.shift);
                        }
                        36 => {
                            // Home — smart home
                            d.move_to_line_start_smart(ctx.shift);
                        }
                        35 => d.move_to_line_end(ctx.shift),
                        33 => {
                            // Page Up
                            d.page_up(ctx.shift);
                        }
                        34 => {
                            // Page Down
                            d.page_down(ctx.shift);
                        }
                        9 => {
                            // Tab / Shift+Tab
                            if ctx.shift {
                                d.dedent_lines();
                            } else {
                                d.indent_lines();
                            }
                            text_changed = true;
                        }
                        // A find bar of its owner's is open: Esc closes that, not the editor.
                        27 if d.find_open => cursor_changed = false,
                        27 => {
                            // Escape — blur editor
                            d.focused = false;
                            d.selection_start = None;
                            if let Ok(mut cs) = d.cursor_state.lock() {
                                cs.visible = false;
                            }
                            decrement_focus_count();
                            crate::widgets::text_input::clear_focused_editable_node();
                        }
                        _ => {
                            // Check for Cmd+key combos
                            if mod_key {
                                match ctx.key_code {
                                    // A = Select All (visual refresh only, no scroll)
                                    65 => {
                                        d.select_all();
                                        cursor_changed = false;
                                        needs_visual_refresh = true;
                                    }
                                    // C = Copy
                                    67 => {
                                        if let Some(selected) = d.selected_text() {
                                            text_edit::clipboard_write(&selected);
                                        }
                                        cursor_changed = false;
                                    }
                                    // X = Cut, which only copies from a read-only editor
                                    88 => {
                                        if let Some(selected) = d.selected_text() {
                                            text_edit::clipboard_write(&selected);
                                            text_changed = d.delete_selection();
                                        }
                                    }
                                    // V = Paste
                                    86 if !d.config.read_only => {
                                        if let Some(clip) = text_edit::clipboard_read() {
                                            d.insert(&clip);
                                            text_changed = true;
                                        }
                                    }
                                    // F = Find (toggle search bar overlay)
                                    70 if d.config.search_enabled => {
                                        if d.search_active {
                                            // Close search
                                            close_search_overlay(&mut d);
                                        } else {
                                            d.search_active = true;
                                            // A one-line selection is what to look for.
                                            if let Some(picked) = d.take_search_seed() {
                                                if let Ok(mut field) = d.search_input_state.lock() {
                                                    field.cursor = picked.chars().count();
                                                    field.selection_start = Some(0);
                                                    field.value = picked.clone();
                                                }
                                                d.apply_search_query(picked);
                                            }
                                        }
                                        needs_visual_refresh = true;
                                        cursor_changed = false;
                                    }
                                    // G = Next match / Shift+G = Previous match
                                    71 if d.config.search_enabled => {
                                        if d.search_active {
                                            if ctx.shift {
                                                d.search_prev();
                                            } else {
                                                d.search_next();
                                            }
                                            search_changed = true;
                                        }
                                    }
                                    // H = Toggle replace bar
                                    72 if d.config.search_enabled => {
                                        if !d.search_active {
                                            d.search_active = true;
                                        }
                                        d.replace_active = !d.replace_active;
                                        needs_visual_refresh = true;
                                        search_changed = true;
                                        cursor_changed = false;
                                    }
                                    // R = Toggle regex mode (when search active)
                                    82 if d.config.search_enabled => {
                                        if d.search_active {
                                            d.search_regex = !d.search_regex;
                                            d.execute_search();
                                            needs_visual_refresh = true;
                                            search_changed = true;
                                            cursor_changed = false;
                                        }
                                    }
                                    // Z = Undo / Shift+Z = Redo
                                    90 if !d.config.read_only => {
                                        if ctx.shift {
                                            d.redo();
                                        } else {
                                            d.undo();
                                        }
                                        text_changed = true;
                                    }
                                    _ => {
                                        cursor_changed = false;
                                    }
                                }
                            } else {
                                cursor_changed = false;
                            }
                        }
                    }

                    if cursor_changed {
                        d.reset_cursor_blink();
                        d.ensure_cursor_visible();
                    }
                    if text_changed {
                        changed = d.on_change.clone().map(|cb| (cb, d.value()));
                    }
                    let should_open_search = d.search_active && d.search_overlay_handle.is_none();
                    let needs_editor_refresh =
                        cursor_changed || text_changed || needs_visual_refresh;
                    (needs_editor_refresh, should_open_search, search_changed)
                };
                if let Some((cb, value)) = changed {
                    cb(&value);
                }
                if needs_refresh.2 {
                    fire_search_signal(&data_for_key);
                }
                if needs_refresh.1 {
                    // Open search overlay — don't refresh editor for this
                    open_search_overlay(&data_for_key, &format!("{}:search", "code_editor"));
                } else if needs_refresh.0 {
                    refresh_stateful(&shared_for_key);
                }
            })
            .on_blur(move |_ctx| {
                // Blur handled by FSM transition
            })
            .on_resize(move |_| window::refill(&data_for_resize))
            .class("blinc-code")
            .overflow_y_scroll()
            .relative()
            .cursor_text();

        // Register the state callback that builds visual content
        {
            let data_for_callback = Arc::clone(state);
            let instance_key_for_cb = instance_key.clone();
            let mut shared = shared_state.lock().unwrap();
            shared.state_callback = Some(Arc::new(
                move |visual: &crate::stateful::TextFieldState, container: &mut Div| {
                    let instance_key = &instance_key_for_cb;
                    let mut data = data_for_callback.lock().unwrap();
                    let cw = data.char_width();
                    // Sync search query from text_input state
                    if data.search_active {
                        let new_query = data
                            .search_input_state
                            .lock()
                            .map(|d| d.value.clone())
                            .unwrap_or_default();
                        if new_query != data.search_query {
                            data.apply_search_query(new_query);
                        }
                        // Sync replace text from text_input
                        if data.replace_active {
                            data.replace_text = data
                                .replace_input_state
                                .lock()
                                .map(|d| d.value.clone())
                                .unwrap_or_default();
                        }
                    }
                    let content = build_editor_content(
                        &mut data,
                        visual.is_focused(),
                        cw,
                        Some(&data_for_callback),
                        instance_key,
                    );

                    // Apply visual styling
                    if let Some(bg) = data.config.bg_color {
                        container.set_bg(bg);
                    }
                    if let Some(radius) = data.config.corner_radius {
                        container.set_rounded(radius);
                    }

                    container.set_child(content);
                },
            ));
            shared.needs_visual_update = true;
        }

        inner.ensure_state_handlers_registered();

        // Store the Stateful's scroll physics in CodeEditorData so
        // ensure_cursor_visible can programmatically scroll
        if let Some(ref physics) = inner.inner_scroll_physics() {
            state.lock().unwrap().scroll_physics = Arc::clone(physics);
        }

        // The rows built follow the scroll: a scroll that nears the edge of them builds more.
        let scroll_ref = crate::selector::ScrollRef::new();
        let offset = scroll_ref.watch_y(0.0);
        let h_offset = state.lock().unwrap().h_ref.watch_x(0.0);
        let watching = Arc::clone(state);
        blinc_core::reactive::effect(move |g| {
            let _ = g.get(offset);
            let _ = g.get(h_offset);
            window::refill(&watching);
        });

        Self {
            inner,
            state: Arc::clone(state),
            scroll_ref,
            instance_key,
        }
    }

    // Builder methods that update shared state config
    pub fn line_numbers(self, enabled: bool) -> Self {
        self.state.lock().unwrap().config.line_numbers = enabled;
        self
    }

    pub fn syntax(self, syntax_config: SyntaxConfig) -> Self {
        {
            let mut d = self.state.lock().unwrap();
            d.config.take_colors(syntax_config.highlighter());
            d.highlighter = Some(syntax_config.into_arc());
        }
        self
    }

    pub fn font_size(self, size: f32) -> Self {
        self.state.lock().unwrap().config.font_size = size;
        self
    }

    /// Width (px) of the gutter column that hosts line numbers and
    /// fold icons. Defaults to 48 px — enough for 3-4 digit line
    /// numbers. Editors hosting short snippets (popovers, inline
    /// node-content) can drop this to 28-32 px so the line-number
    /// column doesn't look like dead space next to a 4-line
    /// script. Has no effect when `line_numbers(false)`.
    pub fn gutter_width(self, px: f32) -> Self {
        self.state.lock().unwrap().config.gutter_width = px;
        self
    }

    /// Enable the Cmd+F / Cmd+G / Cmd+H / Cmd+R find / replace
    /// keybindings + search-bar overlay. Disabled by default
    /// because the search bar is pushed via the legacy overlay
    /// manager (a sibling top-level overlay, not nested under the
    /// host's content), and clicks inside it dismiss the host
    /// popover through the click_outside registry. Opt in for
    /// hosts that own the full viewport; leave off when embedding
    /// inside a `cn::popover` or any host overlay that uses
    /// click_outside dismissal — the keybindings then no-op so
    /// host shortcuts (Cmd+F = browser find on web, etc.) pass
    /// through cleanly.
    pub fn search_enabled(self, enabled: bool) -> Self {
        self.state.lock().unwrap().config.search_enabled = enabled;
        self
    }

    /// Let the text be read, selected and copied but not changed.
    pub fn read_only(self, read_only: bool) -> Self {
        self.state.lock().unwrap().config.read_only = read_only;
        self
    }

    /// How many columns Tab and Shift+Tab indent and dedent by, 4 unless set.
    pub fn tab_size(self, columns: usize) -> Self {
        self.state.lock().unwrap().config.tab_size = columns.max(1);
        self
    }

    /// Text shown, dimmed, while there is none.
    pub fn placeholder(self, text: impl Into<String>) -> Self {
        self.state.lock().unwrap().config.placeholder = Some(text.into());
        self
    }

    /// The text to offer at the caret: a string, Signal or Computed. The text starts where the
    /// caret was when it was set. While the caret is at the end of that line, the editor shows
    /// the first line of it greyed after the caret, with an ellipsis when it has more lines. Typing
    /// the start of it shortens it. Any other edit or move hides it. Tab, the right arrow and End
    /// put all of it in at the caret exactly as written, as one undo step. It is never part of the
    /// text, the selection or the clipboard until then.
    pub fn suggestion(self, text: impl crate::binding::IntoReactive<String>) -> Self {
        match text.into_reactive() {
            crate::binding::Reactive::Const(s) => suggestion::set_suggestion(&self.state, s),
            bound => {
                let state = Arc::clone(&self.state);
                blinc_core::reactive::effect(move |g| {
                    suggestion::set_suggestion(&state, bound.read(g).unwrap_or_default());
                });
            }
        }
        self
    }

    /// The keys that accept the suggestion while it shows. The default is Tab, the right arrow and
    /// End. Enter is left out unless set here, and then it accepts instead of starting a new line.
    /// Tab indents as before while no suggestion shows.
    pub fn suggestion_keys(
        self,
        keys: impl IntoIterator<Item = crate::widgets::suggestion::SuggestionKey>,
    ) -> Self {
        self.state.lock().unwrap().suggestion_keys = keys.into_iter().collect();
        self
    }

    pub fn line_height(self, multiplier: f32) -> Self {
        self.state.lock().unwrap().config.line_height = multiplier;
        self
    }

    pub fn padding(self, padding: f32) -> Self {
        self.state.lock().unwrap().config.padding = padding;
        self
    }

    pub fn on_change<F: Fn(&str) + Send + Sync + 'static>(self, callback: F) -> Self {
        self.state.lock().unwrap().on_change = Some(Arc::new(callback));
        self
    }

    pub fn code_bg(self, color: Color) -> Self {
        self.state.lock().unwrap().config.bg_color = Some(color);
        self
    }

    pub fn text_color(self, color: Color) -> Self {
        self.state.lock().unwrap().config.text_color = Some(color);
        self
    }

    /// Dock a minimap at the editor's right edge: a bar for each visible line and a slider for
    /// the part in view, which follow scrolling and edits. A press or a drag on it scrolls the
    /// editor. The code area is narrowed by `minimap_width` to make room for it.
    pub fn minimap(self, enabled: bool) -> Self {
        self.state.lock().unwrap().config.minimap = enabled;
        self
    }

    /// Show indentation guides
    pub fn indent_guides(self, enabled: bool) -> Self {
        self.state.lock().unwrap().config.indent_guides = enabled;
        self
    }

    /// Enable code folding (collapsible blocks)
    pub fn code_folding(self, enabled: bool) -> Self {
        self.state.lock().unwrap().config.code_folding = enabled;
        self
    }

    // Shadowed Div methods
    pub fn w(mut self, px: f32) -> Self {
        self.inner = self.inner.w(px);
        self
    }
    pub fn h(mut self, px: f32) -> Self {
        self.inner = self.inner.h(px);
        // The view's height until layout reports it
        let physics = {
            let mut d = self.state.lock().unwrap();
            d.viewport_height = px;
            Arc::clone(&d.scroll_physics)
        };
        if let Ok(mut p) = physics.lock() {
            p.viewport_height = px;
        }
        self
    }
    pub fn w_full(mut self) -> Self {
        self.inner = self.inner.w_full();
        self
    }
    pub fn border(mut self, width: f32, color: Color) -> Self {
        self.inner = self.inner.border(width, color);
        self
    }
    pub fn rounded(self, radius: f32) -> Self {
        self.state.lock().unwrap().config.corner_radius = Some(radius);
        self
    }
    pub fn m(mut self, value: f32) -> Self {
        self.inner = self.inner.m(value);
        self
    }
    pub fn mt(mut self, value: f32) -> Self {
        self.inner = self.inner.mt(value);
        self
    }
    pub fn mb(mut self, value: f32) -> Self {
        self.inner = self.inner.mb(value);
        self
    }
}

impl ElementBuilder for CodeEditor {
    fn ime_binding(&self) -> Option<crate::ime::ImeBinding> {
        Some(ime::binding(&self.state))
    }
    fn build(&self, tree: &mut LayoutTree) -> LayoutNodeId {
        {
            let shared_state = self.inner.shared_state();
            let mut shared = shared_state.lock().unwrap();
            shared.base_render_props = Some(self.inner.inner_render_props());
            shared.base_style = self
                .inner
                .inner_layout_style()
                .map(crate::stateful::SharedStyle);
        }
        self.inner.build(tree)
    }
    fn render_props(&self) -> RenderProps {
        self.inner.render_props()
    }
    fn children_builders(&self) -> &[Box<dyn ElementBuilder>] {
        self.inner.children_builders()
    }
    fn element_type_id(&self) -> ElementTypeId {
        ElementTypeId::Div
    }
    fn semantic_type_name(&self) -> Option<&'static str> {
        Some("code-editor")
    }
    fn event_handlers(&self) -> Option<&crate::event_handler::EventHandlers> {
        ElementBuilder::event_handlers(&self.inner)
    }
    fn scroll_physics(&self) -> Option<crate::widgets::scroll::SharedScrollPhysics> {
        self.inner.scroll_physics()
    }
    fn bound_scroll_ref(&self) -> Option<&crate::selector::ScrollRef> {
        Some(&self.scroll_ref)
    }
    fn layout_style(&self) -> Option<&taffy::Style> {
        self.inner.layout_style()
    }
    fn element_classes(&self) -> &[std::sync::Arc<str>] {
        ElementBuilder::element_classes(&self.inner)
    }
    fn element_id(&self) -> Option<&str> {
        ElementBuilder::element_id(&self.inner)
    }
}

// ============================================================================
// Shared Visual Building Helpers
// ============================================================================

/// SVG for fold chevron (right-pointing = collapsed)
const FOLD_COLLAPSED_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M6 3l5 5-5 5z" fill="currentColor"/></svg>"#;
/// SVG for fold chevron (down-pointing = expanded)
const FOLD_EXPANDED_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M3 6l5 5 5-5z" fill="currentColor"/></svg>"#;

/// A block's lines in their own horizontal scroll container, so the gutter beside them stays put
/// while they scroll sideways.
fn scroll_sideways(code_area: Div) -> crate::widgets::scroll::Scroll {
    crate::widgets::scroll::Scroll::new()
        .direction(crate::scroll::ScrollDirection::Horizontal)
        .flex_grow()
        .child(code_area.class("blinc-code-area"))
}

fn build_gutter(
    visible_lines: &[usize],
    line_height_px: f32,
    config: &CodeConfig,
    fold_regions: &[FoldRegion],
    folded_starts: &[usize],
    diagnostics: Option<&[CodeDiagnostic]>,
    (top, pad): (f32, f32),
) -> Div {
    let has_fold = config.code_folding;

    let mut col = div().flex_col().justify_start().padding_y_px(pad);
    col.style.padding.top = taffy::LengthPercentage::length(top);
    let number = |line_idx: usize| {
        let txt = code_face(
            text(format!("{}", line_idx + 1))
                .class("blinc-code-line-number")
                .size(config.font_size),
            config,
        )
        .no_wrap();
        match config.line_number_color {
            Some(c) => txt.color(c),
            None => txt,
        }
    };

    for &line_idx in visible_lines {
        let mut row = div().h(line_height_px).flex_row().items_center();
        // An editor keeps a slot for diagnostic marks, so numbers do not move when one appears.
        if let Some(diagnostics) = diagnostics {
            row = row.child(diagnostics::gutter_mark(diagnostics, line_idx, config));
        }

        // Line number — monospace, right-aligned, flex_grow to fill available space
        row = row.child(
            div()
                .flex_grow()
                .flex_row()
                .justify_end()
                .pr(1.0)
                .child(number(line_idx)),
        );

        // Fold icon (SVG element)
        if has_fold {
            let is_fold_point = fold_regions.iter().any(|r| r.start_line == line_idx);
            let is_folded = folded_starts.contains(&line_idx);
            if is_fold_point {
                let svg_src = if is_folded {
                    FOLD_COLLAPSED_SVG
                } else {
                    FOLD_EXPANDED_SVG
                };
                let icon_size = config.font_size;
                let icon_w = config.font_size;
                let mut icon = crate::svg::svg(svg_src).size(icon_size, icon_size);
                if let Some(c) = config.line_number_color {
                    icon = icon.tint(c);
                }
                row = row.child(
                    div()
                        .class("blinc-code-fold")
                        .w(icon_w)
                        .h(line_height_px)
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .child(icon),
                );
            } else {
                row = row.child(div().w(config.font_size));
            }
        }

        col = col.child(row);
    }

    div()
        .class("blinc-code-gutter")
        .flex_col()
        .w(config.gutter_width)
        .flex_shrink_0()
        .child(col)
        .child(div().flex_grow()) // fill remaining height (no bg)
}

/// The face code is set in: `--blinc-code-font-family`, the first family it lists, else the
/// generic monospace face. Drawing and caret measurement both read it, so they cannot differ.
fn code_font_family() -> Option<String> {
    crate::ua_styles::stylesheet_variable("blinc-code-font-family").and_then(|v| {
        let first = v
            .split(',')
            .next()?
            .trim()
            .trim_matches(['"', '\''])
            .to_string();
        (!first.is_empty() && first != "monospace").then_some(first)
    })
}

/// Text in the code face.
fn code_face(txt: crate::text::Text, _config: &CodeConfig) -> crate::text::Text {
    match code_font_family() {
        Some(family) => txt.font_with_fallback(family, crate::div::GenericFont::Monospace),
        None => txt.monospace(),
    }
}

/// A line of code. `plain` text without a configured colour takes the
/// container rule's by inheritance; highlighted spans keep their own.
fn build_styled_line(
    styled_line: &crate::styled_text::StyledLine,
    config: &CodeConfig,
    line_height_px: f32,
    cut: Option<&window::LineCut>,
) -> Div {
    let mut line_div = div().h(line_height_px).flex_row().items_center();

    if styled_line.spans.is_empty() {
        line_div = line_div.child(text(" ").size(config.font_size));
    } else {
        let drawn: Vec<(&crate::styled_text::TextSpan, &str)> = match cut {
            Some(cut) => cut
                .pieces
                .iter()
                .map(|&(span, from, to)| (&styled_line.spans[span], &styled_line.text[from..to]))
                .collect(),
            None => styled_line
                .spans
                .iter()
                .map(|span| (span, &styled_line.text[span.start..span.end]))
                .collect(),
        };
        if let Some(cut) = cut.filter(|c| c.leading > 0.0) {
            line_div = line_div.child(div().w(cut.leading).h(1.0).flex_shrink_0());
        }
        for (span, span_text) in drawn {
            let mut txt = text(span_text).size(config.font_size).no_wrap();
            if let Some(token) = &span.token_type {
                txt = txt.class(token.css_class());
            }
            // A transparent span is the stylesheet's to colour, by its token's class or from
            // the block, unless a text colour is configured for what is no token.
            if span.color.a > 0.0 {
                txt = txt.color(span.color);
            } else if span.token_type.is_none()
                && let Some(color) = config.text_color
            {
                txt = txt.color(color);
            }
            if span.bold {
                txt = txt.bold();
            }
            txt = code_face(txt, config);
            line_div = line_div.child(txt);
        }
        // What follows the text on the line keeps its place after what was left out.
        if let Some(cut) = cut.filter(|c| c.trailing > 0.0) {
            line_div = line_div.child(div().w(cut.trailing).h(1.0).flex_shrink_0());
        }
    }

    line_div
}

/// Build indentation guides as absolutely-positioned vertical lines.
/// Each guide spans only the block of consecutive lines at that indent level.
/// Find the matching bracket pair when cursor is adjacent to a bracket.
/// Returns Some((open_pos, close_pos)) if cursor is beside a bracket.
fn find_matching_brackets(data: &CodeEditorData) -> Option<(TextPosition, TextPosition)> {
    let line = data.cursor.line;
    let col = data.cursor.column;
    if line >= data.lines.len() {
        return None;
    }
    let line_text = &data.lines[line];
    let chars: Vec<char> = line_text.chars().collect();

    // Check char at cursor and char before cursor
    let at_cursor = if col < chars.len() {
        Some(chars[col])
    } else {
        None
    };
    let before_cursor = if col > 0 { Some(chars[col - 1]) } else { None };

    // Determine which bracket to match and its position
    let (bracket_char, bracket_col) = if let Some(c) = at_cursor {
        if matches!(c, '{' | '}' | '(' | ')' | '[' | ']') {
            (c, col)
        } else {
            let c2 = before_cursor?;
            if matches!(c2, '{' | '}' | '(' | ')' | '[' | ']') {
                (c2, col - 1)
            } else {
                return None;
            }
        }
    } else {
        let c = before_cursor?;
        if matches!(c, '{' | '}' | '(' | ')' | '[' | ']') {
            (c, col - 1)
        } else {
            return None;
        }
    };

    let (open, close) = match bracket_char {
        '{' | '}' => ('{', '}'),
        '(' | ')' => ('(', ')'),
        '[' | ']' => ('[', ']'),
        _ => return None,
    };

    let is_open = bracket_char == open;
    let bracket_pos = TextPosition::new(line, bracket_col);

    if is_open {
        // Search forward for matching close
        let mut depth = 0i32;
        for (l, text) in data.lines.iter().enumerate().skip(line) {
            let start_col = if l == line { bracket_col } else { 0 };
            for (ci, ch) in text.chars().enumerate() {
                if ci < start_col {
                    continue;
                }
                if ch == open {
                    depth += 1;
                } else if ch == close {
                    depth -= 1;
                    if depth == 0 {
                        return Some((bracket_pos, TextPosition::new(l, ci)));
                    }
                }
            }
        }
    } else {
        // Search backward for matching open
        let mut depth = 0i32;
        for l in (0..=line).rev() {
            let line_chars: Vec<char> = data.lines[l].chars().collect();
            let end_col = if l == line {
                bracket_col
            } else {
                line_chars.len().saturating_sub(1)
            };
            for ci in (0..=end_col).rev() {
                if ci >= line_chars.len() {
                    continue;
                }
                let ch = line_chars[ci];
                if ch == close {
                    depth += 1;
                } else if ch == open {
                    depth -= 1;
                    if depth == 0 {
                        return Some((TextPosition::new(l, ci), bracket_pos));
                    }
                }
            }
        }
    }

    None
}

/// Build indent guides based on fold regions (bracket-matched blocks only).
/// Each guide runs vertically from the line after `{` to the line with `}`, cut to the rows built.
fn build_indent_guides(
    data: &CodeEditorData,
    visible_lines: &[usize],
    (first_row, last_row): (usize, usize),
    line_height_px: f32,
    (top_pad, pad): (f32, f32),
) -> Vec<Div> {
    let guide_color = data.config.indent_guide_color;
    let fold_regions = data.detect_fold_regions();
    let mut guides = Vec::new();

    for region in &fold_regions {
        // Skip folded regions (they're not visible)
        if data.is_fold_start(region.start_line) {
            continue;
        }

        // Guide runs from line after { to line with }
        let guide_start = region.start_line + 1;
        let guide_end = region.end_line;

        if let (Ok(vis_start), Ok(vis_end)) = (
            visible_lines.binary_search(&guide_start),
            visible_lines.binary_search(&guide_end),
        ) {
            let from = vis_start.max(first_row);
            let to = vis_end.min(last_row.saturating_sub(1));
            if last_row == 0 || from > to {
                continue;
            }
            // Get the indent level of the opening line
            let open_line = &data.lines[region.start_line];
            let indent_chars = open_line.chars().take_while(|c| c.is_whitespace()).count();
            let x = data.measure_mono(&" ".repeat(indent_chars + 1)) + pad;
            let top = from as f32 * line_height_px + top_pad;
            let h = (to - from + 1) as f32 * line_height_px;
            let guide = div()
                .class("blinc-code-guide")
                .absolute()
                .left(x)
                .top(top)
                .w(1.0)
                .h(h);
            guides.push(match guide_color {
                Some(c) => guide.bg(c),
                None => guide,
            });
        }
    }

    guides
}

/// Build the visual content for the editable code editor
fn build_editor_content(
    data: &mut CodeEditorData,
    is_focused: bool,
    char_width: f32,
    shared_state: Option<&SharedCodeEditorState>,
    instance_key: &str,
) -> Div {
    data.settle_folds();
    data.reveal_cursor();
    // A box that cuts only the padding under the text has nothing to scroll.
    if let Ok(mut physics) = data.scroll_physics.lock() {
        physics.fit_slack = data.config.padding;
    }
    let (content_w, h_scroll) = (data.content_width(), Arc::clone(&data.h_scroll));
    let h_ref = data.h_ref.clone();
    // Only the rows near the view are built; the rest are the padding above them and the
    // container's minimum height below.
    let visible_lines = data.visible_lines();
    let (first_row, last_row) = data.row_window(visible_lines.len());
    data.built_rows = Some((first_row, last_row));
    data.built_cols = Some(data.col_window());
    let window_lines = &visible_lines[first_row..last_row];
    let styled: Vec<Option<crate::styled_text::StyledLine>> = window_lines
        .iter()
        .map(|&line| data.styled_line(line))
        .collect();
    // Text far to the side of the view is not built; a spacer stands in for it.
    let cuts: Vec<Option<window::LineCut>> = styled
        .iter()
        .map(|line| line.as_ref().and_then(|line| data.cut_line(line)))
        .collect();
    // Diagnostics measure text, which needs the editor mutably, before its config is borrowed.
    let diagnostic_overlays = {
        let (lh, pad) = (data.config.line_height_px(), data.config.padding);
        let top = data.top_pad() + first_row as f32 * lh;
        diagnostics::overlays(data, window_lines, lh, (top, pad))
    };
    let top = data.top_pad();
    let suggested = suggestion::shown_text(&data.suggestion_rest());
    let config = &data.config;
    let line_height_px = config.line_height_px();

    // The Stateful container uses overflow_y_scroll, so its direct child
    // must grow taller than the viewport for scrolling to work.
    // Use a single flex_row: [gutter | code_area | minimap spacer], the minimap fixed over it.
    // The row is as tall as its lines: the code area sits in a horizontal scroll, which does not
    // pass its height up, so without a gutter nothing else would make the row overflow.
    let pad = config.padding;
    let mut container = div()
        .flex_row()
        .w_full()
        .min_h(visible_lines.len() as f32 * line_height_px + top + pad);
    let mut code_area = div().flex_col().flex_grow().relative();

    // Current line highlight (subtle background behind active line)
    if is_focused && data.selection_start.is_none() {
        let line_top = data.row_of(data.cursor.line) as f32 * line_height_px + top;
        let line = div()
            .class("blinc-code-active-line")
            .absolute()
            .left(0.0)
            .top(line_top)
            .w_full()
            .h(line_height_px);
        code_area = code_area.child(match config.indent_guide_color {
            Some(c) => line.bg(c),
            None => line,
        });
    }

    // Selection highlights (behind text)
    if let Some(sel_start) = data.selection_start {
        let (start, end) = order_positions(sel_start, data.cursor);
        if start != end {
            let sel_color = config.selection_color;
            for (offset, &line_idx) in window_lines.iter().enumerate() {
                if line_idx < start.line || line_idx > end.line {
                    continue;
                }
                let row = first_row + offset;
                let line_text = &data.lines[line_idx];
                let line_char_count = line_text.chars().count();
                let col_start = if line_idx == start.line {
                    start.column
                } else {
                    0
                };
                let col_end = if line_idx == end.line {
                    end.column
                } else {
                    line_char_count
                };

                let x_start = if col_start > 0 {
                    let before: String = line_text.chars().take(col_start).collect();
                    data.measure_mono(&before)
                } else {
                    0.0
                };
                let x_end = if col_end > 0 {
                    let before: String = line_text.chars().take(col_end).collect();
                    data.measure_mono(&before)
                } else {
                    0.0
                };
                let width = if col_end == line_char_count && line_idx != end.line {
                    (x_end - x_start) + config.font_size * 0.5
                } else {
                    x_end - x_start
                };

                if width > 0.0 {
                    let sel_top = row as f32 * line_height_px + top;
                    let sel = div()
                        .class("blinc-code-selection")
                        .absolute()
                        .left(x_start + pad)
                        .top(sel_top)
                        .w(width)
                        .h(line_height_px);
                    code_area = code_area.child(match sel_color {
                        Some(c) => sel.bg(c),
                        None => sel,
                    });
                }
            }
        }
    }

    // Bracket matching highlights
    if is_focused {
        let bracket_positions = find_matching_brackets(data);
        if let Some((open, close)) = bracket_positions {
            for pos in [open, close] {
                // Find visible row for this line
                if let Ok(vis_row) = visible_lines.binary_search(&pos.line)
                    && (first_row..last_row).contains(&vis_row)
                    && pos.line < data.lines.len()
                {
                    let before: String = data.lines[pos.line].chars().take(pos.column).collect();
                    let x = data.measure_mono(&before) + pad;
                    let char_w = data.measure_mono(
                        &data.lines[pos.line]
                            .chars()
                            .skip(pos.column)
                            .take(1)
                            .collect::<String>(),
                    );
                    let y = vis_row as f32 * line_height_px + top;
                    code_area = code_area.child(
                        div()
                            .class("blinc-code-bracket")
                            .absolute()
                            .left(x)
                            .top(y)
                            .w(char_w.max(2.0))
                            .h(line_height_px)
                            .rounded(2.0),
                    );
                }
            }
        }
    }

    // Indentation guides (behind text)
    if config.indent_guides {
        let window = (first_row, last_row);
        for guide_div in
            build_indent_guides(data, &visible_lines, window, line_height_px, (top, pad))
        {
            code_area = code_area.child(guide_div);
        }
    }

    // Search match highlights
    if (data.search_active || data.find_open) && !data.search_matches.is_empty() {
        for (match_idx, &(line_idx, col_start, col_end)) in data.search_matches.iter().enumerate() {
            if let Ok(vis_row) = visible_lines.binary_search(&line_idx)
                && (first_row..last_row).contains(&vis_row)
                && line_idx < data.lines.len()
            {
                let before: String = data.lines[line_idx].chars().take(col_start).collect();
                let matched: String = data.lines[line_idx]
                    .chars()
                    .skip(col_start)
                    .take(col_end - col_start)
                    .collect();
                let x = data.measure_mono(&before) + pad;
                let w = data.measure_mono(&matched);
                let y = vis_row as f32 * line_height_px + top;
                let mut mark = div()
                    .class("blinc-code-find-match")
                    .absolute()
                    .left(x)
                    .top(y)
                    .w(w)
                    .h(line_height_px)
                    .rounded(2.0);
                if match_idx == data.search_match_idx {
                    mark = mark.attr("data-active", "");
                }
                code_area = code_area.child(mark);
            }
        }
    }

    for overlay in diagnostic_overlays {
        code_area = code_area.child(overlay);
    }

    if data.is_empty()
        && let Some(hint) = &config.placeholder
    {
        code_area = code_area.child(
            div()
                .class("blinc-code-placeholder")
                .absolute()
                .left(pad)
                .top(top)
                .h(line_height_px)
                .pointer_events_none()
                .child(
                    text(hint.clone())
                        .size(config.font_size)
                        .monospace()
                        .no_wrap()
                        .pointer_events_none(),
                ),
        );
    }

    // Text lines in a padded wrapper (only visible lines)
    let mut text_wrapper = div()
        .flex_col()
        .justify_start()
        .padding_x_px(pad)
        .padding_y_px(pad);
    let window_top = top + first_row as f32 * line_height_px;
    text_wrapper.style.padding.top = taffy::LengthPercentage::length(window_top);
    for ((&line_idx, styled_line), cut) in window_lines.iter().zip(&styled).zip(&cuts) {
        let line_div = if let Some(styled_line) = styled_line {
            let mut ld = build_styled_line(styled_line, config, line_height_px, cut.as_ref());
            if line_idx == data.cursor.line && !suggested.is_empty() {
                ld = ld.child(suggestion::run(&suggested, config));
            }
            // Show fold indicator on fold start lines
            if config.code_folding && data.is_fold_start(line_idx) {
                let hint = code_face(
                    text(" ...")
                        .class("blinc-code-fold-hint")
                        .size(config.font_size * 0.85),
                    config,
                );
                ld = ld.child(match config.line_number_color {
                    Some(c) => hint.color(c),
                    None => hint,
                });
            }
            if let Some(lens) = diagnostics::message(&data.diagnostics, line_idx, config) {
                ld = ld.child(lens);
            }
            ld
        } else {
            // Fallback for lines beyond styled content (shouldn't happen but safety)
            div()
                .h(line_height_px)
                .flex_row()
                .items_center()
                .child(text(" ").size(config.font_size))
        };
        text_wrapper = text_wrapper.child(line_div);
    }
    code_area = code_area.child(text_wrapper);

    // Cursor (offset by padding to align with text)
    if is_focused {
        let cursor_height = config.font_size * 1.2;
        let cursor_line = data.cursor.line;
        let cursor_col = data.cursor.column;

        let cursor_x = if cursor_col > 0 && cursor_line < data.lines.len() {
            let text_before: String = data.lines[cursor_line].chars().take(cursor_col).collect();
            data.measure_mono(&text_before) + pad
        } else {
            pad
        };

        let cursor_row = visible_lines.binary_search(&cursor_line).unwrap_or(0);
        let cursor_top =
            (cursor_row as f32 * line_height_px) + (line_height_px - cursor_height) / 2.0 + top;

        let cursor_state_clone = Arc::clone(&data.cursor_state);
        let cursor_color = config.cursor_color.unwrap_or_else(caret_ink);

        {
            if let Ok(mut cs) = cursor_state_clone.lock() {
                cs.visible = true;
                cs.color = cursor_color;
                cs.x = cursor_x;
                cs.animation = CursorAnimation::SmoothFade;
            }
        }

        let cursor_state_for_canvas = Arc::clone(&data.cursor_state);
        let cursor_state_for_frames = Arc::clone(&data.cursor_state);
        let cursor_canvas = canvas(
            move |ctx: &mut dyn blinc_core::DrawContext, bounds: crate::canvas::CanvasBounds| {
                let cs = cursor_state_for_canvas.lock().unwrap();
                if !cs.visible {
                    return;
                }
                let opacity = cs.current_opacity();
                if opacity < 0.01 {
                    return;
                }
                let color = Color::rgba(
                    cursor_color.r,
                    cursor_color.g,
                    cursor_color.b,
                    cursor_color.a * opacity,
                );
                ctx.fill_rect(
                    Rect::new(0.0, 0.0, bounds.width, bounds.height),
                    CornerRadius::default(),
                    Brush::Solid(color),
                );
            },
        )
        .redraw_while(move || cursor_state_for_frames.lock().unwrap().visible)
        .absolute()
        .top(cursor_top)
        .left(cursor_x)
        .w(2.0)
        .h(cursor_height);

        code_area = code_area.child(cursor_canvas);
    }

    // Build layout: [gutter | code_area] (scrollable), then the minimap when it is on.
    // overflow_y_scroll on the Stateful parent handles scrolling
    if config.line_numbers || config.code_folding {
        let fold_regions = data.detect_fold_regions();
        let folded_starts: Vec<usize> = data.folded_regions.iter().map(|&(s, _)| s).collect();
        container = container.child(build_gutter(
            window_lines,
            line_height_px,
            config,
            &fold_regions,
            &folded_starts,
            Some(&data.diagnostics),
            (window_top, pad),
        ));
    }
    // Search bar is rendered as an overlay (not inside scroll content). The code area scrolls
    // sideways in its own container, at least as wide as its widest line; the gutter stays.
    container = container.child(
        crate::widgets::scroll::Scroll::with_physics(h_scroll)
            .bind(&h_ref)
            .direction(crate::scroll::ScrollDirection::Horizontal)
            .flex_grow()
            .child(code_area.class("blinc-code-area").min_w(content_w)),
    );
    if let Some(state) = shared_state.filter(|_| config.minimap) {
        // The minimap is fixed over the editor's right edge; the spacer keeps text from under it.
        container = container
            .child(div().w(config.minimap_width).flex_shrink_0())
            .child(minimap::docked(state, config.minimap_width));
    }
    container
}

// ============================================================================
// Convenience Constructors
// ============================================================================

/// Create a read-only code block
pub fn code(content: impl Into<String>) -> Code {
    Code::new(content)
}

/// Create a preformatted text block (alias for code)
pub fn pre(content: impl Into<String>) -> Code {
    Code::new(content)
}

/// Create an editable code editor widget
#[track_caller]
pub fn code_editor(state: &SharedCodeEditorState) -> CodeEditor {
    CodeEditor::new(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Once;

    static THEME_INIT: Once = Once::new();

    fn ensure_theme_initialized() {
        THEME_INIT.call_once(blinc_theme::ThemeState::init_default);
    }

    /// The search bar is built once: stepping through matches and opening
    /// the replace row patch it in place, with no subtree rebuilt.
    #[test]
    fn the_search_bar_follows_the_search_in_place() {
        use crate::renderer::{ElementType, RenderTree};
        use blinc_core::reactive::{global_graph, signal};
        ensure_theme_initialized();
        if !blinc_core::BlincContextState::is_initialized() {
            blinc_core::BlincContextState::init(
                global_graph(),
                Arc::new(Mutex::new(blinc_core::context_state::HookState::new())),
                Arc::new(std::sync::atomic::AtomicBool::new(false)),
            );
        }
        let state = code_editor_state("one two one");
        let revision = signal(0u64);
        {
            let mut d = state.lock().unwrap();
            d.search_signal_id = Some(revision.id());
            d.search_query = "one".to_string();
            d.execute_search();
        }
        let bar = build_search_bar(&state, "search-test", revision);
        let mut tree = RenderTree::from_element(&bar);
        tree.compute_layout(800.0, 200.0);
        let texts = |tree: &RenderTree| {
            let mut out = Vec::new();
            let mut stack = vec![tree.root().unwrap()];
            while let Some(node) = stack.pop() {
                if let Some(ElementType::Text(t)) =
                    tree.get_render_node(node).map(|r| &r.element_type)
                {
                    out.push(t.content.clone());
                }
                stack.extend(tree.layout_tree.children(node));
            }
            out
        };
        let frame = |tree: &mut RenderTree| {
            assert!(
                !crate::stateful::has_pending_subtree_rebuilds(),
                "the search bar queued a subtree rebuild"
            );
            let updates = crate::stateful::take_pending_partial_prop_updates();
            tree.apply_partial_property_updates(updates);
            tree.compute_layout(800.0, 200.0);
        };
        assert!(
            texts(&tree).contains(&"1 of 2".to_string()),
            "{:?}",
            texts(&tree)
        );
        let nodes = tree.layout_tree.len();

        state.lock().unwrap().search_next();
        fire_search_signal(&state);
        frame(&mut tree);
        assert!(
            texts(&tree).contains(&"2 of 2".to_string()),
            "the count did not follow: {:?}",
            texts(&tree)
        );

        state.lock().unwrap().replace_active = true;
        fire_search_signal(&state);
        frame(&mut tree);
        assert!(
            tree.layout_tree.len() > nodes,
            "the replace row did not open"
        );
    }

    #[test]
    fn test_code_creation() {
        ensure_theme_initialized();
        let c = code("fn main() {}");
        assert!(!c.config.line_numbers);
    }

    #[test]
    fn test_code_builder() {
        ensure_theme_initialized();
        let c = code("let x = 42;")
            .line_numbers(true)
            .font_size(14.0)
            .rounded(12.0);

        assert!(c.config.line_numbers);
        assert_eq!(c.config.font_size, 14.0);
        assert_eq!(c.config.corner_radius, Some(12.0));
    }

    #[test]
    fn test_editor_state_insert() {
        ensure_theme_initialized();
        let state = code_editor_state("hello");
        {
            let mut d = state.lock().unwrap();
            d.cursor = TextPosition::new(0, 5);
            d.insert(" world");
            assert_eq!(d.value(), "hello world");
        }
    }

    #[test]
    fn test_editor_state_newline() {
        ensure_theme_initialized();
        let state = code_editor_state("hello world");
        {
            let mut d = state.lock().unwrap();
            d.cursor = TextPosition::new(0, 5);
            d.insert("\n");
            assert_eq!(d.lines.len(), 2);
            assert_eq!(d.lines[0], "hello");
            assert_eq!(d.lines[1], " world");
        }
    }

    #[test]
    fn test_editor_state_undo_redo() {
        ensure_theme_initialized();
        let state = code_editor_state("hello");
        {
            let mut d = state.lock().unwrap();
            d.cursor = TextPosition::new(0, 5);
            d.insert(" world");
            assert_eq!(d.value(), "hello world");
            d.undo();
            assert_eq!(d.value(), "hello");
            d.redo();
            assert_eq!(d.value(), "hello world");
        }
    }

    #[test]
    fn test_editor_state_select_all() {
        ensure_theme_initialized();
        let state = code_editor_state("line1\nline2");
        {
            let mut d = state.lock().unwrap();
            d.select_all();
            assert_eq!(d.selected_text(), Some("line1\nline2".to_string()));
        }
    }

    #[test]
    fn test_editor_state_word_nav() {
        ensure_theme_initialized();
        let state = code_editor_state("hello world");
        {
            let mut d = state.lock().unwrap();
            d.cursor = TextPosition::new(0, 0);
            d.move_word_right(false);
            assert_eq!(d.cursor.column, 6); // after "hello "
            d.move_word_left(false);
            assert_eq!(d.cursor.column, 0);
        }
    }
}
