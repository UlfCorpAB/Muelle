//! One line of text being written: where the caret is, what is selected and
//! what each key does to it. Drawing it is up to `view`.
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    text: String,
    /// In bytes, always between two characters as they are seen.
    caret: usize,
    /// The other end of the selection; the caret's place without one.
    anchor: usize,
    /// How many characters fit.
    most: usize,
}

impl Field {
    pub fn new(most: usize) -> Self {
        Self {
            text: String::new(),
            caret: 0,
            anchor: 0,
            most,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn selected(&self) -> &str {
        &self.text[self.selection()]
    }

    /// Replaces everything, with the caret at the end.
    pub fn set(&mut self, text: &str) {
        self.select_all();
        self.insert(text);
    }

    pub fn clear(&mut self) {
        self.text.clear();
        (self.caret, self.anchor) = (0, 0);
    }

    /// Takes the place of what is selected. Lines become one, and what does
    /// not fit is left out; whether anything changed.
    pub fn insert(&mut self, text: &str) -> bool {
        let selection = self.selection();
        let kept = self.text.chars().count() - self.selected().chars().count();
        let line: String = text
            .replace("\r\n", " ")
            .chars()
            .map(|sign| match sign {
                '\t'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => ' ',
                sign => sign,
            })
            .filter(|sign| !sign.is_control())
            .collect();
        // Never half of a character as it is seen.
        let fits = |end: &&usize| line[..**end].chars().count() + kept <= self.most;
        let end = stops(&line).iter().rfind(fits).copied().unwrap_or(0);
        let added = &line[..end];
        if added.is_empty() && selection.is_empty() {
            return false;
        }
        self.text.replace_range(selection.clone(), added);
        self.put(selection.start + added.len(), false);
        true
    }

    /// Whether anything changed.
    pub fn erase(&mut self, toward: Move) -> bool {
        if self.selection().is_empty() {
            self.go(toward, true);
        }
        let selection = self.selection();
        if selection.is_empty() {
            return false;
        }
        self.text.replace_range(selection.clone(), "");
        self.put(selection.start, false);
        true
    }

    pub fn go(&mut self, toward: Move, select: bool) {
        let selection = self.selection();
        // Letting go of a selection lands on its end, as everywhere else.
        if !select && !selection.is_empty() && matches!(toward, Move::Left | Move::Right) {
            let end = if toward == Move::Left {
                selection.start
            } else {
                selection.end
            };
            return self.put(end, false);
        }
        let stops = stops(&self.text);
        let before = |from: usize| stops.iter().rfind(|stop| **stop < from).copied();
        let after = |from: usize| stops.iter().find(|stop| **stop > from).copied();
        let blank = |at: usize| self.text[at..].starts_with(char::is_whitespace);
        let to = match toward {
            Move::Left => before(self.caret).unwrap_or(0),
            Move::Right => after(self.caret).unwrap_or(self.text.len()),
            Move::Start => 0,
            Move::End => self.text.len(),
            Move::WordLeft => {
                let mut at = self.caret;
                let mut word = false;
                while let Some(stop) = before(at) {
                    if word && blank(stop) {
                        break;
                    }
                    word |= !blank(stop);
                    at = stop;
                }
                at
            }
            Move::WordRight => {
                let mut at = self.caret;
                let mut gap = false;
                while at < self.text.len() && (!gap || blank(at)) {
                    gap |= blank(at);
                    at = after(at).unwrap_or(self.text.len());
                }
                at
            }
        };
        self.put(to, select);
    }

    pub fn select_all(&mut self) {
        (self.anchor, self.caret) = (0, self.text.len());
    }

    /// Puts the caret at the nearest place to `at`, in bytes.
    pub fn put(&mut self, at: usize, select: bool) {
        let stops = stops(&self.text);
        let nearest = stops.iter().min_by_key(|stop| stop.abs_diff(at));
        self.caret = nearest.copied().unwrap_or(0);
        if !select {
            self.anchor = self.caret;
        }
    }
}

/// Where a caret can stand, in bytes: between characters as they are seen,
/// never inside a letter with its accent or an emoji made of several.
pub fn stops(text: &str) -> Vec<usize> {
    let mut stops = vec![0];
    let mut joined = false;
    let mut flags = 0;
    for (at, sign) in text.char_indices() {
        let flag = matches!(sign, '\u{1F1E6}'..='\u{1F1FF}');
        let extends = matches!(sign,
            '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}' | '\u{FE00}'..='\u{FE0F}' | '\u{200D}'
            | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}');
        if at > 0 && !extends && !joined && !(flag && flags % 2 == 1) {
            stops.push(at);
        }
        joined = sign == '\u{200D}';
        flags = if flag { flags + 1 } else { 0 };
    }
    if !text.is_empty() {
        stops.push(text.len());
    }
    stops
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(text: &str) -> Field {
        let mut field = Field::new(500);
        field.insert(text);
        field
    }

    #[test]
    fn typing_should_go_where_the_caret_is_and_replace_what_is_selected() {
        let mut field = field("Kick är för hög");
        assert_eq!(field.caret(), field.text().len());
        field.go(Move::WordLeft, true);
        assert_eq!(field.selected(), "hög");
        assert!(field.insert("låg"));
        assert_eq!(field.text(), "Kick är för låg");
        field.go(Move::Start, false);
        field.insert("Min ");
        assert_eq!((field.text(), field.caret()), ("Min Kick är för låg", 4));
        field.select_all();
        field.insert("a");
        assert_eq!(field.text(), "a");
        assert!(!field.insert(""));
    }

    #[test]
    fn a_character_should_be_what_one_sees() {
        // An accent of its own, a family, a flag, a thumb with a skin tone.
        for one in ["e\u{301}", "👩‍👩‍👧", "🇸🇪", "👍🏽", "❤️", "ö"] {
            let mut field = field(&format!("a{one}b"));
            field.go(Move::Left, false);
            assert!(field.erase(Move::Left), "{one}");
            assert_eq!(field.text(), "ab", "{one}");
            assert_eq!(stops(one), [0, one.len()], "{one}");
        }
        assert_eq!(stops("🇸🇪🇳🇴").len(), 3, "two flags");
        assert_eq!(stops(""), [0]);
    }

    #[test]
    fn keys_should_move_and_erase_as_everywhere_else() {
        let mut field = field("one  two three");
        field.go(Move::WordLeft, false);
        assert_eq!(field.caret(), 9);
        field.go(Move::WordLeft, false);
        assert_eq!(field.caret(), 5);
        field.go(Move::WordRight, false);
        assert_eq!(field.caret(), 9);
        assert!(field.erase(Move::WordLeft));
        assert_eq!(field.text(), "one  three");
        assert!(field.erase(Move::Right));
        assert_eq!(field.text(), "one  hree");
        field.go(Move::Start, false);
        assert!(!field.erase(Move::Left));
        assert!(field.erase(Move::WordRight));
        assert_eq!(field.text(), "hree");
        field.go(Move::Right, true);
        field.go(Move::Right, true);
        assert_eq!(field.selection(), 0..2);
        field.go(Move::Right, false);
        assert_eq!((field.caret(), field.selected()), (2, ""));
        field.go(Move::End, true);
        field.go(Move::Left, false);
        assert_eq!(field.caret(), 2, "lets go at its start");
    }

    #[test]
    fn it_should_stay_one_line_of_the_longest_length() {
        let mut lines = field("a\r\nb\nc\td\u{7}e");
        assert_eq!(lines.text(), "a b c de");
        lines.set("x");
        assert_eq!((lines.text(), lines.caret()), ("x", 1));
        let mut short = Field::new(5);
        assert!(short.insert("abcdefgh"));
        assert_eq!(short.text(), "abcde");
        assert!(!short.insert("f"));
        short.select_all();
        assert!(short.insert("ab👩‍👩‍👧"));
        assert_eq!(short.text(), "ab", "not half a family");
        short.set("abcd👍🏽");
        assert_eq!(short.text(), "abcd");
    }

    #[test]
    fn a_click_should_put_the_caret_between_two_characters() {
        let mut field = field("aöb");
        field.put(2, false);
        assert!([1, 3].contains(&field.caret()));
        field.put(900, true);
        assert_eq!(field.caret(), 4);
        assert!(!field.selected().is_empty());
        field.clear();
        assert_eq!((field.text(), field.selection()), ("", 0..0));
    }
}
