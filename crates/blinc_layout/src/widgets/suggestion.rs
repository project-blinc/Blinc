//! What the text fields share about an inline suggestion: the keys that accept it, and for the
//! fields that hold their text as lines, which part of it is still to show.

use crate::widgets::text_area::TextPosition;

/// A key that accepts the suggestion a text field shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionKey {
    Tab,
    Right,
    End,
    Enter,
}

impl SuggestionKey {
    /// The keys that accept a suggestion unless the field sets its own.
    pub const DEFAULT: [SuggestionKey; 3] = [Self::Tab, Self::Right, Self::End];

    pub(crate) fn key_code(self) -> u32 {
        match self {
            Self::Tab => 9,
            Self::Enter => 13,
            Self::End => 35,
            Self::Right => 39,
        }
    }
}

/// Whether `key_code` is one of `keys`.
pub fn accepts_key(keys: &[SuggestionKey], key_code: u32) -> bool {
    keys.iter().any(|k| k.key_code() == key_code)
}

/// A suggestion in a field that holds its text as lines: the text that goes in from where the
/// caret was when the app set the suggestion.
///
/// What the field shows is the part after what the user typed since then. The match is read
/// from the line and the caret, so typing along with the suggestion shortens it, and any
/// other edit or move hides it. A line is named by a number: a field whose lines are not in one
/// list gives each of them one of its own.
#[derive(Clone, Debug, Default)]
pub struct LineSuggestion {
    text: String,
    line: usize,
    column: usize,
    /// The line's text before `column`, so a change in front of it hides the suggestion.
    before: String,
}

impl LineSuggestion {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Offers `text` from `caret` in `lines`. Returns whether the suggestion changed.
    pub fn set(&mut self, text: &str, lines: &[String], caret: TextPosition) -> bool {
        let line_text = lines.get(caret.line).map_or("", String::as_str);
        self.set_on(text, caret.line, caret.column, line_text)
    }

    /// Offers `text` from `column` of line `line`, which holds `line_text`. Returns whether the
    /// suggestion changed.
    pub fn set_on(&mut self, text: &str, line: usize, column: usize, line_text: &str) -> bool {
        if text.is_empty() {
            return !std::mem::take(&mut self.text).is_empty();
        }
        if self.text == text {
            return false;
        }
        self.text = text.to_string();
        self.line = line;
        self.column = column;
        self.before = line_text.chars().take(column).collect();
        true
    }

    /// The part of the suggestion to show with the caret at `caret`: empty unless the caret is
    /// at the end of the line the suggestion started on, with the text typed since then a start of
    /// the suggestion.
    pub fn rest(&self, lines: &[String], caret: TextPosition) -> String {
        match lines.get(caret.line) {
            Some(line_text) => self.rest_on(caret.line, caret.column, line_text),
            None => String::new(),
        }
    }

    /// [`Self::rest`] for the caret at `column` of line `line`, which holds `line_text`.
    pub fn rest_on(&self, line: usize, column: usize, line_text: &str) -> String {
        if self.text.is_empty() || line != self.line || column < self.column {
            return String::new();
        }
        if line_text.chars().count() != column {
            return String::new();
        }
        let mut chars = line_text.chars();
        let before: String = chars.by_ref().take(self.column).collect();
        if before != self.before {
            return String::new();
        }
        let typed: String = chars.collect();
        self.text
            .strip_prefix(typed.as_str())
            .unwrap_or_default()
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.split('\n').map(str::to_string).collect()
    }

    fn at(line: usize, column: usize) -> TextPosition {
        TextPosition::new(line, column)
    }

    fn offered(text: &str, doc: &[String], caret: TextPosition) -> LineSuggestion {
        let mut s = LineSuggestion::default();
        s.set(text, doc, caret);
        s
    }

    #[test]
    fn the_whole_text_shows_at_the_caret_it_was_set_at() {
        let doc = lines("let x = ");
        let s = offered("compute(1)", &doc, at(0, 8));
        assert_eq!(s.rest(&doc, at(0, 8)), "compute(1)");
    }

    #[test]
    fn typing_along_shortens_it() {
        let doc = lines("let x = ");
        let s = offered("compute(1)", &doc, at(0, 8));
        assert_eq!(s.rest(&lines("let x = com"), at(0, 11)), "pute(1)");
        assert_eq!(s.rest(&lines("let x = compute(1)"), at(0, 18)), "");
    }

    #[test]
    fn typing_something_else_hides_it() {
        let doc = lines("let x = ");
        let s = offered("compute(1)", &doc, at(0, 8));
        assert_eq!(s.rest(&lines("let x = cx"), at(0, 10)), "");
    }

    #[test]
    fn it_comes_back_when_the_stray_text_is_deleted() {
        let doc = lines("let x = ");
        let s = offered("compute(1)", &doc, at(0, 8));
        assert_eq!(s.rest(&lines("let x = cx"), at(0, 10)), "");
        assert_eq!(s.rest(&lines("let x = c"), at(0, 9)), "ompute(1)");
    }

    #[test]
    fn a_move_hides_it() {
        let doc = lines("let x = ");
        let s = offered("compute(1)", &doc, at(0, 8));
        assert_eq!(s.rest(&doc, at(0, 4)), "");
        assert_eq!(s.rest(&lines("let x = \n"), at(1, 0)), "");
        assert_eq!(s.rest(&doc, at(2, 8)), "");
    }

    #[test]
    fn it_waits_for_the_end_of_the_line() {
        let doc = lines("let x = ");
        let s = offered("compute(1)", &doc, at(0, 8));
        assert_eq!(s.rest(&lines("let x = ;"), at(0, 8)), "");
    }

    #[test]
    fn an_edit_in_front_of_it_hides_it() {
        let doc = lines("let x = ");
        let s = offered("compute(1)", &doc, at(0, 8));
        assert_eq!(s.rest(&lines("let y = "), at(0, 8)), "");
        assert_eq!(s.rest(&lines("  let x = "), at(0, 10)), "");
    }

    #[test]
    fn more_lines_are_kept_whole() {
        let doc = lines("fn main() {");
        let s = offered("\n    run();\n}", &doc, at(0, 11));
        assert_eq!(s.rest(&doc, at(0, 11)), "\n    run();\n}");
    }

    #[test]
    fn it_can_start_on_a_later_line() {
        let doc = lines("one\ntwo");
        let s = offered(" and more", &doc, at(1, 3));
        assert_eq!(s.rest(&doc, at(1, 3)), " and more");
        assert_eq!(s.rest(&doc, at(0, 3)), "");
    }

    #[test]
    fn setting_the_same_text_keeps_where_it_started() {
        let doc = lines("let x = ");
        let mut s = offered("compute(1)", &doc, at(0, 8));
        assert!(!s.set("compute(1)", &lines("let x = com"), at(0, 11)));
        assert_eq!(s.rest(&lines("let x = com"), at(0, 11)), "pute(1)");
    }

    #[test]
    fn setting_new_text_starts_at_the_new_caret() {
        let doc = lines("let x = ");
        let mut s = offered("compute(1)", &doc, at(0, 8));
        let later = lines("let x = com");
        assert!(s.set("pute(2)", &later, at(0, 11)));
        assert_eq!(s.rest(&later, at(0, 11)), "pute(2)");
    }

    #[test]
    fn an_empty_text_clears_it() {
        let doc = lines("a");
        let mut s = offered("bc", &doc, at(0, 1));
        assert!(s.set("", &doc, at(0, 1)));
        assert_eq!(s.rest(&doc, at(0, 1)), "");
        assert!(!s.set("", &doc, at(0, 1)));
    }

    #[test]
    fn columns_count_characters() {
        let doc = lines("café ");
        let s = offered("crème", &doc, at(0, 5));
        assert_eq!(s.rest(&lines("café cr"), at(0, 7)), "ème");
    }

    #[test]
    fn keys_match_by_code() {
        assert!(accepts_key(&SuggestionKey::DEFAULT, 9));
        assert!(accepts_key(&SuggestionKey::DEFAULT, 39));
        assert!(accepts_key(&SuggestionKey::DEFAULT, 35));
        assert!(!accepts_key(&SuggestionKey::DEFAULT, 13));
        assert!(accepts_key(&[SuggestionKey::Enter], 13));
    }
}
