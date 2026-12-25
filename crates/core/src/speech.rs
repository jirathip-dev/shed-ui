use crate::markdown::{Block, Span, parse};
use crate::tex;

/// Where a stretch of what is read out is shown, counted in UTF-16.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Uttered {
    /// The number of the block, and of the row and cell when it is a table: `3` or `3-1-0`.
    pub place: String,
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Piece {
    at: u32,
    long: u32,
    skipped: u32,
    place: String,
}

/// A message as someone would read it out; code blocks are left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Speech {
    pub text: String,
    long: u32,
    pieces: Vec<Piece>,
}

fn units(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX)
}

impl Speech {
    fn add(&mut self, text: &str) {
        self.text.push_str(text);
        self.long += units(text);
    }

    fn say(&mut self, place: String, spans: &[Span]) {
        let shown: String = spans.iter().map(|s| s.text.as_str()).collect();
        let said = shown.trim();
        self.pieces.push(Piece {
            at: self.long,
            long: units(said),
            skipped: units(&shown) - units(shown.trim_start()),
            place,
        });
        self.add(said);
    }

    fn end_line(&mut self) {
        if !self.text.ends_with(['.', '!', '?', ':', ';', ',', '\n']) && !self.text.is_empty() {
            self.add(".");
        }
        if !self.text.ends_with('\n') && !self.text.is_empty() {
            self.add("\n");
        }
    }

    #[must_use]
    pub fn new(message: &str) -> Self {
        let mut out = Self::default();
        for (i, block) in parse(message).iter().enumerate() {
            match block {
                Block::Heading { spans, .. } | Block::Text { spans, .. } | Block::Item { spans, .. } => {
                    out.say(i.to_string(), spans);
                }
                Block::Table { head, rows } => {
                    for (r, row) in std::iter::once(head).chain(rows).enumerate() {
                        for (c, cell) in row.iter().enumerate() {
                            if c > 0 {
                                out.add(", ");
                            }
                            out.say(format!("{i}-{r}-{c}"), cell);
                        }
                        out.end_line();
                    }
                }
                Block::Formula { tex } => tex::line(&tex::read(tex)).iter().for_each(|(text, _)| out.add(text)),
                Block::Picture { name, .. } => out.add(name),
                Block::Code { .. } | Block::Rule => {}
            }
            out.end_line();
        }
        out.text.truncate(out.text.trim_end().len());
        out
    }

    /// Where the words at `at` are shown.
    #[must_use]
    pub fn spot(&self, at: u32, long: u32) -> Option<Uttered> {
        let piece = self.pieces.iter().rfind(|p| p.at <= at)?;
        let from = at - piece.at;
        let end = (from + long).min(piece.long);
        (from < end).then(|| Uttered {
            place: piece.place.clone(),
            start: from + piece.skipped,
            end: end + piece.skipped,
        })
    }

    /// Where reading goes on when someone presses the shown text at `at`: the start of that word.
    #[must_use]
    pub fn word_at(&self, place: &str, at: u32) -> Option<u32> {
        let piece = self.pieces.iter().find(|p| p.place == place && p.long > 0)?;
        let near = at.saturating_sub(piece.skipped).min(piece.long - 1);
        let mut start = piece.at;
        let mut now = 0;
        for c in self.text.chars() {
            if now > piece.at + near {
                break;
            }
            now += units(c.encode_utf8(&mut [0; 4]));
            if c.is_whitespace() && now > piece.at && now <= piece.at + near {
                start = now;
            }
        }
        Some(start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "# Done\n\nThe **greeting** 👋 is in `main.rs`\n\n```rust\nfn main() {}\n```\n\n- It builds!\n\n|File|Lines|\n|-|-|\n|a|2|";

    #[test]
    fn reading_aloud_skips_code_and_marks() {
        let said = Speech::new(TEXT).text;
        assert_eq!(
            said,
            "Done.\nThe greeting 👋 is in main.rs.\nIt builds!\nFile, Lines.\na, 2."
        );
        assert_eq!(Speech::new("```\nx\n```").text, "");
    }

    fn at(speech: &Speech, word: &str) -> (u32, u32) {
        let (before, _) = speech.text.split_once(word).unwrap();
        (units(before), units(word))
    }

    #[test]
    fn a_word_being_read_is_found_where_it_is_shown() {
        let speech = Speech::new(TEXT);
        let spot = |word| {
            let (at, long) = at(&speech, word);
            speech.spot(at, long).map(|s| (s.place, s.start, s.end))
        };
        assert_eq!(spot("Done"), Some(("0".into(), 0, 4)));
        assert_eq!(spot("main.rs"), Some(("1".into(), 22, 29)));
        assert_eq!(spot("builds!"), Some(("3".into(), 3, 10)));
        assert_eq!(spot("Lines"), Some(("4-0-1".into(), 0, 5)));
        assert_eq!(spot("2"), Some(("4-1-1".into(), 0, 1)));
        assert_eq!(speech.spot(4, 1), None);
    }

    #[test]
    fn reading_goes_on_at_the_word_that_was_pressed() {
        let speech = Speech::new(TEXT);
        assert_eq!(speech.word_at("1", 7), Some(at(&speech, "greeting").0));
        assert_eq!(speech.word_at("1", 25), Some(at(&speech, "main.rs").0));
        assert_eq!(speech.word_at("4-1-0", 0), Some(at(&speech, "a, 2").0));
        assert_eq!(speech.word_at("0", 90), Some(0));
        assert_eq!(speech.word_at("2", 0), None);
    }
}
