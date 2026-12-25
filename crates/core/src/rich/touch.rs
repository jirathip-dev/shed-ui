use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag};

use super::lead::Lead;

/// How a stretch of half-written Markdown looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Heading(u8),
    Strong,
    Slant,
    Struck,
    Code,
    Quote,
    Link,
    Sign,
}

/// A stretch of Markdown source and its look, in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Touch {
    pub range: Range<usize>,
    pub ink: Ink,
    /// The stretch is only shown while the cursor is in here.
    pub within: Option<Range<usize>>,
}

struct Open {
    whole: Range<usize>,
    ink: Ink,
    inner: Range<usize>,
}

struct Reader<'a> {
    text: &'a str,
    out: Vec<Touch>,
    open: Vec<Open>,
}

impl Reader<'_> {
    fn part(&self, range: Range<usize>) -> &str {
        self.text.get(range).unwrap_or_default()
    }

    fn trimmed(&self, range: Range<usize>) -> Range<usize> {
        range.start..range.start + self.part(range.clone()).trim_end().len()
    }

    fn look(&mut self, range: Range<usize>, ink: Ink, within: Option<Range<usize>>) {
        if !range.is_empty() {
            self.out.push(Touch { range, ink, within });
        }
    }

    fn sign(&mut self, range: Range<usize>, whole: &Range<usize>) {
        self.look(range, Ink::Sign, Some(whole.clone()));
    }

    fn stretch(&mut self, range: &Range<usize>) {
        if let Some(open) = self.open.last_mut() {
            open.inner = open.inner.start.min(range.start)..open.inner.end.max(range.end);
        }
    }

    fn close(&mut self) {
        let Some(Open { whole, ink, inner }) = self.open.pop() else {
            return;
        };
        self.look(whole.clone(), ink, None);
        if !inner.is_empty() {
            self.sign(whole.start..inner.start, &whole);
            self.sign(inner.end..whole.end, &whole);
        }
    }

    fn heading(&mut self, level: HeadingLevel, range: Range<usize>) {
        let range = self.trimmed(range);
        let line = self.part(range.clone());
        let words = line.trim_start_matches('#').trim_start();
        if words.len() == line.len() {
            let last = line.rfind('\n').map_or(range.start, |i| range.start + i + 1);
            self.look(last..range.end, Ink::Sign, None);
        } else if !words.is_empty() {
            let mark = range.start..range.end - words.len();
            let level = [HeadingLevel::H1, HeadingLevel::H2].iter().position(|l| *l == level);
            let level = level.map_or(3, |i| if i == 0 { 1 } else { 2 });
            self.look(range.clone(), Ink::Heading(level), None);
            self.sign(mark, &range);
        }
    }

    fn code(&mut self, range: &Range<usize>) {
        let ticks = self.part(range.clone()).bytes().take_while(|b| *b == b'`').count();
        self.look(range.clone(), Ink::Code, None);
        self.sign(range.start..range.start + ticks, range);
        self.sign(range.end - ticks..range.end, range);
    }

    fn fenced(&mut self, range: Range<usize>) {
        let range = self.trimmed(range);
        let block = self.part(range.clone());
        let first = block.find('\n').map_or(range.end, |i| range.start + i);
        let last = block.rfind('\n').map_or(range.end, |i| range.start + i + 1);
        let closed = self.part(last..range.end).trim_start().starts_with(['`', '~']);
        self.look(range.clone(), Ink::Code, None);
        self.look(range.start..first, Ink::Sign, None);
        if closed && last > first {
            self.look(last..range.end, Ink::Sign, None);
        }
    }

    fn quote(&mut self, range: Range<usize>) {
        let range = self.trimmed(range);
        let mut at = range.start;
        let mut signs = Vec::new();
        for line in self.part(range.clone()).split_inclusive('\n') {
            signs.push(at..at + Lead::of(line).quote.trim_end().len());
            at += line.len();
        }
        self.look(range, Ink::Quote, None);
        for sign in signs {
            self.look(sign, Ink::Sign, None);
        }
    }

    fn event(&mut self, event: &Event, range: Range<usize>) {
        if matches!(event, Event::End(_)) {
            if self.open.last().is_some_and(|o| o.whole == range) {
                self.close();
            }
            return;
        }
        self.stretch(&range);
        let ink = match event {
            Event::Start(Tag::Strong) => Ink::Strong,
            Event::Start(Tag::Emphasis) => Ink::Slant,
            Event::Start(Tag::Strikethrough) => Ink::Struck,
            Event::Start(Tag::Heading { level, .. }) => return self.heading(*level, range),
            Event::Start(Tag::BlockQuote(_)) => return self.quote(range),
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) => return self.fenced(range),
            Event::Start(Tag::Link { .. }) => return self.look(range, Ink::Link, None),
            Event::Start(Tag::Item) => {
                let mark = self.part(range.clone()).find(char::is_whitespace);
                let end = mark.map_or(range.end, |i| range.start + i);
                return self.look(range.start..end, Ink::Sign, None);
            }
            Event::TaskListMarker(_) => return self.look(range, Ink::Sign, None),
            Event::Rule => {
                let range = self.trimmed(range);
                return self.look(range, Ink::Sign, None);
            }
            Event::Code(_) => return self.code(&range),
            _ => return,
        };
        let inner = range.end..range.start;
        self.open.push(Open {
            whole: range,
            ink,
            inner,
        });
    }
}

/// How each part of `text` looks while it is being written. Later ones go over earlier ones.
#[must_use]
pub fn touches(text: &str) -> Vec<Touch> {
    let mut reader = Reader {
        text,
        out: Vec::new(),
        open: Vec::new(),
    };
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        reader.event(&event, range);
    }
    reader.out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(text: &str) -> Vec<(&str, Ink, bool)> {
        let all = touches(text).into_iter();
        all.map(|t| (&text[t.range], t.ink, t.within.is_some())).collect()
    }

    #[test]
    fn the_signs_of_styled_words_can_be_put_away() {
        assert_eq!(
            seen("so **very *much* so** `x`"),
            [
                ("*much*", Ink::Slant, false),
                ("*", Ink::Sign, true),
                ("*", Ink::Sign, true),
                ("**very *much* so**", Ink::Strong, false),
                ("**", Ink::Sign, true),
                ("**", Ink::Sign, true),
                ("`x`", Ink::Code, false),
                ("`", Ink::Sign, true),
                ("`", Ink::Sign, true),
            ]
        );
        assert_eq!(seen("**half"), []);
    }

    #[test]
    fn blocks_keep_their_signs_except_headings() {
        assert_eq!(
            seen("## Plan\n- [ ] one\n\n> said\n\n```rust\nlet a;\n```\n"),
            [
                ("## Plan", Ink::Heading(2), false),
                ("## ", Ink::Sign, true),
                ("-", Ink::Sign, false),
                ("[ ]", Ink::Sign, false),
                ("> said", Ink::Quote, false),
                (">", Ink::Sign, false),
                ("```rust\nlet a;\n```", Ink::Code, false),
                ("```rust", Ink::Sign, false),
                ("```", Ink::Sign, false),
            ]
        );
    }

    #[test]
    fn a_line_above_dashes_does_not_become_a_heading() {
        assert_eq!(seen("Things:\n-"), [("-", Ink::Sign, false)]);
        assert_eq!(seen("#12 is open"), []);
    }
}
