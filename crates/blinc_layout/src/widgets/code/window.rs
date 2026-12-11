//! The rows the editor builds: those near the view, not every line. The scroll extent is kept by
//! the content's minimum height, and the built rows sit at their place under padding that stands
//! in for the rows above them, so nothing measures or lays out a line that is far from the view.

use super::{CodeEditorData, SharedCodeEditorState};
use crate::styled_text::StyledLine;

/// Rows built past each edge of the view.
const OVERSCAN_ROWS: usize = 24;

/// A scroll that brings the view within this many rows of an edge of the built rows rebuilds them.
const REFILL_ROWS: usize = 6;

/// The height assumed for a view that has not been laid out yet, in pixels.
const UNLAID_VIEW: f32 = 1200.0;

impl CodeEditorData {
    /// The rows the view shows, `[first, last)`, of `total` rows.
    fn view_rows(&self, total: usize) -> (usize, usize) {
        let row_height = self.config.line_height_px().max(1.0);
        let offset = self
            .scroll_physics
            .lock()
            .map_or(0.0, |p| -p.offset_y)
            .max(0.0);
        let view = match self.view_height() {
            h if h > 0.0 => h,
            _ => UNLAID_VIEW,
        };
        let top = self.top_pad();
        let first = ((offset - top).max(0.0) / row_height).floor() as usize;
        let last = ((offset + view - top).max(0.0) / row_height).ceil() as usize;
        (first.min(total), last.min(total))
    }

    /// The rows to build for `total` rows: the view and the overscan about it.
    pub(super) fn row_window(&self, total: usize) -> (usize, usize) {
        let (first, last) = self.view_rows(total);
        (
            first.saturating_sub(OVERSCAN_ROWS),
            (last + OVERSCAN_ROWS).min(total),
        )
    }

    /// Whether the rows last built no longer hold the view with room to scroll. False before the
    /// first build, which takes its window from the scroll as it stands.
    pub(super) fn window_is_stale(&self) -> bool {
        let Some((built_first, built_last)) = self.built_rows else {
            return false;
        };
        let total = self.visible_lines().len();
        let (first, last) = self.view_rows(total);
        let short_above = built_first > 0 && first < built_first + REFILL_ROWS;
        let short_below = built_last < total && last + REFILL_ROWS > built_last;
        short_above || short_below
    }

    /// The line as the build draws it: highlighted, or in the plain ink. Without a highlighter a
    /// trailing empty line has no styled line, as the text split into lines leaves it out.
    pub(super) fn styled_line(&mut self, line: usize) -> Option<StyledLine> {
        let count = self.lines.len();
        if line >= count {
            return None;
        }
        self.sync_highlight_cache();
        let Some(highlighter) = self.highlighter.clone() else {
            if line + 1 == count && self.lines[line].is_empty() {
                return None;
            }
            return Some(StyledLine::plain(
                &self.lines[line],
                self.config.plain_ink(),
            ));
        };
        if self.highlight_cache[line].is_none() {
            let styled = highlighter.highlight(&self.lines[line]);
            self.highlight_cache[line] = Some(styled.lines.into_iter().next().unwrap_or_else(
                || StyledLine {
                    text: self.lines[line].clone(),
                    spans: Vec::new(),
                },
            ));
        }
        self.highlight_cache[line].clone()
    }

    /// Highlight every line not yet highlighted, for what draws the whole text at once.
    pub(super) fn highlight_all(&mut self) {
        if self.highlighter.is_some() {
            for line in 0..self.lines.len() {
                self.styled_line(line);
            }
        }
    }
}

/// Rebuild the editor if a scroll has taken the view out of the rows it built.
pub(super) fn refill(state: &SharedCodeEditorState) {
    let editor = state.lock().ok().and_then(|d| {
        if d.window_is_stale() {
            d.editor_stateful.clone()
        } else {
            None
        }
    });
    if let Some(editor) = editor {
        crate::stateful::refresh_stateful(&editor);
    }
}
