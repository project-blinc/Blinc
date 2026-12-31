//! What the editor builds: the rows near the view, and in each row the text near the view. The
//! scroll extent is kept by the content's minimum height and width. The built rows sit at their
//! place under padding that stands in for the rows above them, and the built text sits after a
//! spacer that stands in for the text to its left, so nothing measures or lays out text that is
//! far from the view.

use super::{CodeEditorData, SharedCodeEditorState};
use crate::styled_text::StyledLine;

/// Rows built past each edge of the view.
const OVERSCAN_ROWS: usize = 24;

/// A scroll that brings the view within this many rows of an edge of the built rows rebuilds them.
const REFILL_ROWS: usize = 6;

/// The height assumed for a view that has not been laid out yet, in pixels.
const UNLAID_VIEW: f32 = 1200.0;

/// The width assumed for a view that has not been laid out yet, in pixels.
const UNLAID_VIEW_W: f32 = 1200.0;

/// Pixels of text built past each side of the view. The edges of the built text sit on multiples
/// of it, so a small pan finds its text already built.
const BUCKET_PX: f32 = 256.0;

/// A pan that brings the view within this many pixels of an edge of the built text builds more.
const REFILL_PX: f32 = 64.0;

/// What a line draws of its spans when it is wider than the columns built: the pieces inside
/// them, and the width of the text left out on each side, which spacers stand in for.
pub(super) struct LineCut {
    pub leading: f32,
    pub trailing: f32,
    /// A span, and the byte range of its text to draw.
    pub pieces: Vec<(usize, usize, usize)>,
}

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

    /// The view's left and right edges in the code area, in pixels.
    fn view_cols(&self) -> (f32, f32) {
        let (left, width) = self
            .h_scroll
            .lock()
            .map_or((0.0, 0.0), |p| (-p.offset_x, p.viewport_width));
        let left = left.max(0.0);
        (left, left + if width > 0.0 { width } else { UNLAID_VIEW_W })
    }

    /// The span of the code area to build text for, `[left, right)` in pixels: the view and a
    /// bucket past each side.
    pub(super) fn col_window(&self) -> (f32, f32) {
        let (left, right) = self.view_cols();
        (
            ((left - BUCKET_PX).max(0.0) / BUCKET_PX).floor() * BUCKET_PX,
            ((right + BUCKET_PX) / BUCKET_PX).ceil() * BUCKET_PX,
        )
    }

    /// What of `line` to draw, or `None` when the whole line is inside the columns built. A span
    /// of plain ASCII is cut at the edge of the columns, as every character in it is one cell
    /// wide. Any other span is drawn whole or left out, as its width is measured.
    pub(super) fn cut_line(&mut self, line: &StyledLine) -> Option<LineCut> {
        let (from, to) = self.built_cols?;
        self.char_width();
        // Without a fixed cell the width of a column is not known, so every span is drawn.
        let cell = self.fixed_cell()?;
        let pad = self.config.padding;
        // Every character is at most this many cells wide, so a line this short fits.
        if from <= 0.0 && pad + line.text.len() as f32 * cell <= to {
            return None;
        }
        let mut cut = LineCut {
            leading: 0.0,
            trailing: 0.0,
            pieces: Vec::new(),
        };
        // Widths are summed in f64: thousands of f32 additions onto a sum this large drift by
        // pixels, and the spacers must land the pieces on their columns.
        let (from, to, cell) = (f64::from(from), f64::from(to), f64::from(cell));
        let (mut leading, mut trailing) = (0.0f64, 0.0f64);
        let mut edge = f64::from(pad);
        let mut cut_any = false;
        for (index, span) in line.spans.iter().enumerate() {
            let text = &line.text[span.start..span.end];
            let plain = text.bytes().all(|b| (0x20..0x7f).contains(&b));
            let width = if plain {
                text.len() as f64 * cell
            } else {
                f64::from(self.measure_mono(text))
            };
            let (start, end) = (edge, edge + width);
            edge = end;
            if end <= from {
                leading += width;
                cut_any = true;
            } else if start >= to {
                trailing += width;
                cut_any = true;
            } else if plain && (start < from || end > to) {
                let first = if start < from {
                    ((from - start) / cell).floor() as usize
                } else {
                    0
                };
                let last = if end > to {
                    (((to - start) / cell).ceil() as usize).min(text.len())
                } else {
                    text.len()
                };
                leading += first as f64 * cell;
                trailing += (text.len() - last) as f64 * cell;
                cut.pieces
                    .push((index, span.start + first, span.start + last));
                cut_any = true;
            } else {
                cut.pieces.push((index, span.start, span.end));
            }
        }
        cut.leading = leading as f32;
        cut.trailing = trailing as f32;
        cut_any.then_some(cut)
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
        short_above || short_below || self.cols_are_stale()
    }

    /// Whether a sideways scroll has brought the view near an edge of the text last built, with
    /// more text past it.
    fn cols_are_stale(&self) -> bool {
        let Some((built_left, built_right)) = self.built_cols else {
            return false;
        };
        let (left, right) = self.view_cols();
        let content = self.h_scroll.lock().map_or(0.0, |p| p.content_width);
        let short_left = built_left > 0.0 && left < built_left + REFILL_PX;
        let short_right = built_right < content && right + REFILL_PX > built_right;
        short_left || short_right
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
