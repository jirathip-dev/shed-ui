use std::ops::Range;

use gpui::{Font, FontStyle, FontWeight, Hsla, StrikethroughStyle, TextRun, TextStyle, UnderlineStyle, px};

use crate::theme::{MONO, Theme, alpha};

/// How a stretch of the text in a [`Field`](super::Field) looks.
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

/// A stretch of the text, in bytes, and its look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Touch {
    pub range: Range<usize>,
    pub ink: Ink,
    /// The stretch is only shown while the cursor is in here.
    pub within: Option<Range<usize>>,
}

/// A key that may do more than usual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Enter,
    Line,
    In,
    Out,
    Type(char),
}

/// What a key does to the text: a stretch replaced, and what is selected afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub range: Range<usize>,
    pub text: String,
    pub select: Range<usize>,
}

/// The kind of text a [`Field`](super::Field) holds: how it looks and what keys do in it.
#[derive(Debug, Clone, Copy)]
pub struct Manner {
    pub dress: fn(&str) -> Vec<Touch>,
    pub press: fn(&str, &Range<usize>, Press) -> Option<Change>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Hidden(Vec<Range<usize>>);

impl Hidden {
    pub(super) fn of(touches: &[Touch], select: Option<&Range<usize>>) -> Self {
        let held = |place: &Range<usize>| select.is_some_and(|s| s.start <= place.end && place.start <= s.end);
        let away = touches
            .iter()
            .filter(|t| t.within.as_ref().is_some_and(|place| !held(place)));
        let mut away: Vec<Range<usize>> = away.map(|t| t.range.clone()).collect();
        away.sort_by_key(|r| r.start);
        let mut out: Vec<Range<usize>> = Vec::new();
        for range in away {
            match out.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => out.push(range),
            }
        }
        Self(out)
    }

    pub(super) fn shown(&self, at: usize) -> usize {
        let before = self.0.iter().take_while(|r| r.start < at);
        at - before.map(|r| r.end.min(at) - r.start).sum::<usize>()
    }

    pub(super) fn source(&self, shown: usize) -> usize {
        self.0
            .iter()
            .fold(shown, |at, r| if r.start <= at { at + r.end - r.start } else { at })
    }

    fn holds(&self, at: usize) -> bool {
        self.0.iter().any(|r| r.contains(&at))
    }
}

pub(super) struct Line {
    pub(super) text: String,
    pub(super) runs: Vec<TextRun>,
    pub(super) scale: f32,
}

fn worn(mut run: TextRun, ink: Ink, theme: &Theme) -> TextRun {
    let font = |font: Font, weight| Font { weight, ..font };
    match ink {
        Ink::Heading(_) => run.font = font(run.font, FontWeight::SEMIBOLD),
        Ink::Strong => run.font = font(run.font, FontWeight::BOLD),
        Ink::Slant => run.font.style = FontStyle::Italic,
        Ink::Struck => {
            run.strikethrough = Some(StrikethroughStyle {
                thickness: px(1.),
                color: None,
            });
        }
        Ink::Code => {
            run.font.family = MONO.into();
            run.background_color = Some(alpha(theme.fg, 0.08));
        }
        Ink::Quote => run.color = theme.muted,
        Ink::Link => run.color = theme.primary,
        Ink::Sign => run.color = theme.faint,
    }
    run
}

pub(super) struct Wardrobe<'a> {
    pub(super) touches: &'a [Touch],
    pub(super) hidden: &'a Hidden,
    pub(super) marked: Option<&'a Range<usize>>,
    pub(super) style: &'a TextStyle,
    pub(super) color: Hsla,
    pub(super) theme: Theme,
}

impl Wardrobe<'_> {
    pub(super) fn line(&self, text: &str, line: &Range<usize>) -> Line {
        let near = |r: &Range<usize>| r.start < line.end && line.start < r.end;
        let near: Vec<&Touch> = self.touches.iter().filter(|t| near(&t.range)).collect();
        let edges = near.iter().map(|t| &t.range).chain(self.marked);
        let mut cuts: Vec<usize> = edges.flat_map(|r| [r.start, r.end]).collect();
        cuts.retain(|at| line.start < *at && *at < line.end);
        cuts.extend([line.start, line.end]);
        cuts.sort_unstable();
        cuts.dedup();
        let mut out = Line {
            text: String::new(),
            runs: Vec::new(),
            scale: 1.,
        };
        for (from, to) in cuts.iter().copied().zip(cuts.iter().copied().skip(1)) {
            let inks = near.iter().filter(|t| t.range.contains(&from)).map(|t| t.ink);
            let part = text.get(from..to).filter(|_| !self.hidden.holds(from));
            let mut run = self.plain(part.unwrap_or_default().len());
            for ink in inks {
                match ink {
                    Ink::Heading(1) => out.scale = 1.3,
                    Ink::Heading(2) => out.scale = 1.15,
                    _ => {}
                }
                run = worn(run, ink, &self.theme);
            }
            if self.marked.is_some_and(|m| m.contains(&from)) {
                run.underline = Some(UnderlineStyle {
                    color: Some(run.color),
                    thickness: px(1.),
                    wavy: false,
                });
            }
            out.text.push_str(part.unwrap_or_default());
            out.runs.push(run);
        }
        out
    }

    fn plain(&self, len: usize) -> TextRun {
        TextRun {
            len,
            font: self.style.font(),
            color: self.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(range: Range<usize>, within: Range<usize>) -> Touch {
        Touch {
            range,
            ink: Ink::Sign,
            within: Some(within),
        }
    }

    #[test]
    fn signs_are_put_away_until_the_cursor_is_with_them() {
        let bold = [sign(2..4, 2..9), sign(7..9, 2..9)];
        let away = Hidden::of(&bold, Some(&(0..0)));
        assert_eq!(away, Hidden(vec![2..4, 7..9]));
        assert_eq!([0, 2, 3, 4, 7, 9, 10].map(|i| away.shown(i)), [0, 2, 2, 2, 5, 5, 6]);
        assert_eq!([0, 1, 2, 4, 5, 6].map(|i| away.source(i)), [0, 1, 4, 6, 9, 10]);
        assert_eq!(Hidden::of(&bold, Some(&(9..9))), Hidden::default());
        assert_eq!(Hidden::of(&bold, None), away);
    }
}
