use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation as _;

/// Text with a selection, and every change a text field can make to it. Offsets are bytes on character bounds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edit {
    text: String,
    anchor: usize,
    head: usize,
    /// Text an input method is still composing.
    pub marked: Option<Range<usize>>,
    past: Vec<(String, usize)>,
    future: Vec<(String, usize)>,
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Edit {
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub const fn head(&self) -> usize {
        self.head
    }

    #[must_use]
    pub const fn reversed(&self) -> bool {
        self.head < self.anchor
    }

    #[must_use]
    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    #[must_use]
    pub fn selected(&self) -> &str {
        self.text.get(self.selection()).unwrap_or_default()
    }

    /// Replace everything and put the cursor at the end.
    pub fn set(&mut self, text: impl Into<String>) {
        *self = Self {
            text: text.into(),
            ..Self::default()
        };
        (self.anchor, self.head) = (self.text.len(), self.text.len());
    }

    fn snap(&self, mut at: usize) -> usize {
        at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }

    /// Put the cursor at `to`, or stretch the selection there.
    pub fn go(&mut self, to: usize, select: bool) {
        self.head = self.snap(to);
        if !select {
            self.anchor = self.head;
        }
    }

    pub fn select(&mut self, range: &Range<usize>) {
        (self.anchor, self.head) = (self.snap(range.start), self.snap(range.end));
    }

    pub fn select_all(&mut self) {
        (self.anchor, self.head) = (0, self.text.len());
    }

    #[must_use]
    pub fn before(&self, at: usize) -> usize {
        let text = self.text.get(..at).unwrap_or_default();
        text.grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
    }

    #[must_use]
    pub fn after(&self, at: usize) -> usize {
        let text = self.text.get(at..).unwrap_or_default();
        text.graphemes(true).next().map_or(self.text.len(), |g| at + g.len())
    }

    #[must_use]
    pub fn word_before(&self, at: usize) -> usize {
        let text = self.text.get(..at).unwrap_or_default();
        let trimmed = text.trim_end_matches(|c| !word(c));
        trimmed.trim_end_matches(word).len()
    }

    #[must_use]
    pub fn word_after(&self, at: usize) -> usize {
        let text = self.text.get(at..).unwrap_or_default();
        let rest = text.trim_start_matches(|c| !word(c)).trim_start_matches(word);
        self.text.len() - rest.len()
    }

    #[must_use]
    pub fn line_start(&self, at: usize) -> usize {
        self.text.get(..at).and_then(|t| t.rfind('\n')).map_or(0, |i| i + 1)
    }

    #[must_use]
    pub fn line_end(&self, at: usize) -> usize {
        self.text
            .get(at..)
            .and_then(|t| t.find('\n'))
            .map_or(self.text.len(), |i| at + i)
    }

    /// Select the word or the run of other text at `at`.
    pub fn select_word(&mut self, at: usize) {
        let at = self.snap(at);
        let left = self.text.get(..at).unwrap_or_default().trim_end_matches(word).len();
        let right = self.text.get(at..).unwrap_or_default().trim_start_matches(word).len();
        self.select(&(left..self.text.len() - right));
    }

    /// Replace `range`, or the composed text, or the selection.
    pub fn replace(&mut self, range: Option<Range<usize>>, new: &str) {
        let range = range.or_else(|| self.marked.take()).unwrap_or_else(|| self.selection());
        let range = self.snap(range.start)..self.snap(range.end.max(range.start));
        if range.is_empty() && new.is_empty() {
            return;
        }
        let typing = new.chars().count() == 1 && !new.chars().all(char::is_whitespace) && range.is_empty();
        let joins = typing && self.past.last().is_some_and(|(t, _)| t.len() + 24 > self.text.len());
        if !joins || self.past.is_empty() {
            self.past.push((self.text.clone(), self.head));
            if self.past.len() > 200 {
                self.past.remove(0);
            }
        }
        self.future.clear();
        self.text.replace_range(range.clone(), new);
        self.marked = None;
        self.go(range.start + new.len(), false);
    }

    /// Show text an input method is composing.
    pub fn compose(&mut self, range: Option<Range<usize>>, new: &str, select: Option<Range<usize>>) {
        let range = range.or_else(|| self.marked.take()).unwrap_or_else(|| self.selection());
        let start = self.snap(range.start);
        self.text.replace_range(start..self.snap(range.end.max(start)), new);
        self.marked = (!new.is_empty()).then(|| start..start + new.len());
        match select {
            Some(s) => {
                let at = |i| start + bytes(new, i);
                self.select(&(at(s.start)..at(s.end)));
            }
            None => self.go(start + new.len(), false),
        }
    }

    /// Delete the selection, or up to `to` when there is none.
    pub fn delete_to(&mut self, to: usize) {
        if self.anchor == self.head {
            self.head = self.snap(to);
        }
        self.replace(Some(self.selection()), "");
    }

    /// Take back the last change; false when there is none.
    pub fn undo(&mut self) -> bool {
        let Some((text, at)) = self.past.pop() else {
            return false;
        };
        self.future.push((std::mem::replace(&mut self.text, text), self.head));
        self.marked = None;
        self.go(at, false);
        true
    }

    pub fn redo(&mut self) {
        if let Some((text, at)) = self.future.pop() {
            self.past.push((std::mem::replace(&mut self.text, text), self.head));
            self.marked = None;
            self.go(at, false);
        }
    }

    #[must_use]
    pub fn to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        units(&self.text, range.start)..units(&self.text, range.end)
    }

    #[must_use]
    pub fn from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        bytes(&self.text, range.start)..bytes(&self.text, range.end)
    }
}

pub fn units(text: &str, at: usize) -> usize {
    text.get(..at).unwrap_or_default().encode_utf16().count()
}

pub fn bytes(text: &str, units: usize) -> usize {
    let mut seen = 0;
    for (i, c) in text.char_indices() {
        if seen >= units {
            return i;
        }
        seen += c.len_utf16();
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Edit {
        let mut e = Edit::default();
        e.set(text);
        e
    }

    #[test]
    fn deleting_takes_whole_characters_and_words() {
        let mut e = at("ok 👩‍👩‍👧 สวัสดี");
        e.delete_to(e.word_before(e.head()));
        e.delete_to(e.before(e.head()));
        assert!(e.text().starts_with("ok "));
        assert!(e.text().len() < "ok 👩‍👩‍👧 สวัสดี".len());
        let mut e = at("a👩‍👩‍👧");
        e.delete_to(e.before(e.head()));
        assert_eq!(e.text(), "a");
    }

    #[test]
    fn composing_marks_text_until_it_is_accepted() {
        let mut e = at("ab");
        e.go(1, false);
        e.compose(None, "に", None);
        e.compose(None, "日本", Some(0..1));
        assert_eq!((e.text(), e.marked.clone(), e.selected()), ("a日本b", Some(1..7), "日"));
        e.replace(None, "日本");
        assert_eq!((e.text(), e.marked.clone(), e.head()), ("a日本b", None, 7));
    }

    #[test]
    fn offsets_cross_utf16_and_back() {
        let e = at("a😀é");
        let r = 1..7;
        assert_eq!(e.to_utf16(&r), 1..4);
        assert_eq!(e.from_utf16(&(1..4)), r);
    }

    #[test]
    fn undo_and_redo_walk_the_same_path() {
        let mut e = at("");
        e.replace(None, "one");
        e.replace(None, " two");
        assert!(e.undo());
        assert_eq!(e.text(), "one");
        e.redo();
        assert_eq!(e.text(), "one two");
        assert!(e.undo());
        assert!(e.undo());
        assert!(!e.undo());
        assert_eq!(e.text(), "");
    }

    #[test]
    fn a_stale_offset_never_splits_a_character() {
        let mut e = at("é");
        e.go(1, false);
        assert_eq!(e.head(), 0);
        e.replace(Some(1..99), "x");
        assert_eq!(e.text(), "x");
    }
}
