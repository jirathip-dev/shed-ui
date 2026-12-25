use std::ops::Range;

/// A piece of text that follows others, and what is between it and the one before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line<K> {
    pub key: K,
    pub lead: String,
    pub text: String,
}

/// A place in one of the lines.
pub type Place<K> = (K, usize);

/// A selection that can go over many pieces of text, also ones that are not on screen any more.
#[derive(Debug, Clone)]
pub struct Stretch<K> {
    lines: Vec<Line<K>>,
    from: Place<K>,
    to: Place<K>,
}

impl<K: Clone + PartialEq> Stretch<K> {
    pub fn new(lines: Vec<Line<K>>, from: Place<K>, to: Place<K>) -> Self {
        Self { lines, from, to }
    }

    pub fn from(&self) -> &Place<K> {
        &self.from
    }

    pub fn reach(&mut self, to: Place<K>) {
        self.to = to;
    }

    fn at(&self, key: &K) -> Option<usize> {
        self.lines.iter().position(|l| l.key == *key)
    }

    /// Take in what is on screen now; what went off it stays known where the two meet.
    pub fn learn(&mut self, now: Vec<Line<K>>) {
        let first = now.first().and_then(|l| self.at(&l.key));
        let last = now.last().and_then(|l| self.at(&l.key));
        let before = first.unwrap_or(0);
        let after = last.map_or(self.lines.len(), |i| i + 1);
        if first.is_none() && last.is_none() {
            if !now.is_empty() {
                self.lines = now;
            }
        } else if before <= after {
            self.lines.splice(before..after, now);
        }
    }

    fn ends(&self) -> Option<((usize, usize), (usize, usize))> {
        let a = (self.at(&self.from.0)?, self.from.1);
        let b = (self.at(&self.to.0)?, self.to.1);
        Some(if a <= b { (a, b) } else { (b, a) })
    }

    fn part(&self, i: usize) -> Option<Range<usize>> {
        let ((first, start), (last, end)) = self.ends()?;
        let long = self.lines.get(i)?.text.len();
        let start = if i == first { start } else { 0 };
        let end = if i == last { end.min(long) } else { long };
        ((first..=last).contains(&i) && start <= end).then_some(start..end)
    }

    /// What is selected of one piece.
    pub fn within(&self, key: &K) -> Option<Range<usize>> {
        self.part(self.at(key)?)
    }

    pub fn is_empty(&self) -> bool {
        self.from == self.to
    }

    /// Where the selection starts.
    pub fn start(&self) -> Option<Place<K>> {
        let ((first, at), _) = self.ends()?;
        Some((self.lines.get(first)?.key.clone(), at))
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        for (i, line) in self.lines.iter().enumerate() {
            if let Some(range) = self.part(i) {
                if !out.is_empty() {
                    out.push_str(&line.lead);
                }
                out.push_str(line.text.get(range).unwrap_or_default());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(all: &[(&'static str, &str, &str)]) -> Vec<Line<&'static str>> {
        let line = |(key, lead, text): &(&'static str, &str, &str)| Line {
            key: *key,
            lead: (*lead).to_owned(),
            text: (*text).to_owned(),
        };
        all.iter().map(line).collect()
    }

    const A: (&str, &str, &str) = ("a", "\n\n", "First one");
    const B: (&str, &str, &str) = ("b", "\n• ", "second");
    const C: (&str, &str, &str) = ("c", "\n• ", "third");
    const D: (&str, &str, &str) = ("d", "\n\n", "last");

    #[test]
    fn a_selection_goes_over_pieces_both_ways() {
        let mut held = Stretch::new(lines(&[A, B, C]), ("a", 6), ("a", 6));
        assert!(held.is_empty() && held.text().is_empty());
        held.reach(("c", 2));
        assert_eq!(held.text(), "one\n• second\n• th");
        assert_eq!(held.within(&"b"), Some(0..6));
        let mut back = Stretch::new(lines(&[A, B, C]), ("c", 2), ("c", 2));
        back.reach(("a", 6));
        assert_eq!(back.text(), held.text());
        assert_eq!(back.start(), Some(("a", 6)));
        assert_eq!(held.within(&"d"), None);
    }

    #[test]
    fn what_scrolled_away_is_still_selected() {
        let mut held = Stretch::new(lines(&[A, B]), ("a", 0), ("b", 6));
        held.learn(lines(&[B, C]));
        held.reach(("c", 5));
        held.learn(lines(&[C, D]));
        assert_eq!(held.text(), "First one\n• second\n• third");
        held.learn(lines(&[A, B]));
        assert_eq!(held.text(), "First one\n• second\n• third");
        held.learn(lines(&[("x", "", "elsewhere")]));
        assert_eq!(held.text(), "");
    }

    #[test]
    fn a_piece_that_changes_keeps_the_selection_inside_it() {
        let mut held = Stretch::new(lines(&[A]), ("a", 2), ("a", 9));
        held.learn(lines(&[("a", "", "Fir")]));
        assert_eq!(held.text(), "r");
        held.learn(lines(&[("a", "", "F")]));
        assert_eq!(held.text(), "");
    }
}
