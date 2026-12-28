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

/// A stretch of the text that is shown as one small box with a name, and moves and goes as one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    pub range: Range<usize>,
    pub name: String,
}

const LONGEST: usize = 32;
const CROSS: &str = "×\u{a0}";

impl Chip {
    fn label(&self) -> String {
        let mut name: String = self.name.chars().take(LONGEST).collect();
        if name.len() < self.name.len() {
            name.push('…');
        }
        format!("\u{a0}{}\u{a0}{CROSS}", name.replace(char::is_whitespace, "\u{a0}"))
    }
}

pub(super) fn outside(chips: &[Chip], at: usize, forward: bool) -> usize {
    let within = |c: &&Chip| c.range.start < at && at < c.range.end;
    let chip = chips.iter().find(within);
    chip.map_or(at, |c| if forward { c.range.end } else { c.range.start })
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct Swap {
    range: Range<usize>,
    label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Hidden(Vec<Swap>);

impl Hidden {
    pub(super) fn of(touches: &[Touch], chips: &[Chip], select: Option<&Range<usize>>) -> Self {
        let held = |place: &Range<usize>| select.is_some_and(|s| s.start <= place.end && place.start <= s.end);
        let meets = |r: &Range<usize>| chips.iter().any(|c| r.start < c.range.end && c.range.start < r.end);
        let away = touches
            .iter()
            .filter(|t| t.within.as_ref().is_some_and(|place| !held(place)) && !meets(&t.range));
        let mut away: Vec<Range<usize>> = away.map(|t| t.range.clone()).collect();
        away.sort_by_key(|r| r.start);
        let mut out: Vec<Range<usize>> = Vec::new();
        for range in away {
            match out.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => out.push(range),
            }
        }
        let plain = out.into_iter().map(|range| Swap {
            range,
            label: String::new(),
        });
        let named = chips.iter().map(|c| Swap {
            range: c.range.clone(),
            label: c.label(),
        });
        let mut all: Vec<Swap> = plain.chain(named).collect();
        all.sort_by_key(|s| s.range.start);
        Self(all)
    }

    pub(super) fn shown(&self, at: usize) -> usize {
        let before = self.0.iter().take_while(|s| s.range.start < at);
        before.fold(at, |out, s| {
            let whole = if at < s.range.end { 0 } else { s.label.len() };
            out + whole - (s.range.end.min(at) - s.range.start)
        })
    }

    pub(super) fn source(&self, shown: usize) -> usize {
        let mut at = shown;
        for Swap { range, label } in &self.0 {
            if at < range.start {
                break;
            }
            let into = at - range.start;
            if into < label.len() {
                return if into * 2 < label.len() { range.start } else { range.end };
            }
            at = at + (range.end - range.start) - label.len();
        }
        at
    }

    pub(super) fn crossed(&self, shown: usize) -> Option<Range<usize>> {
        let of = |s: &&Swap| {
            let end = self.shown(s.range.end);
            !s.label.is_empty() && (end - CROSS.len()..end).contains(&shown)
        };
        self.0.iter().find(of).map(|s| s.range.clone())
    }

    pub(super) fn boxes(&self) -> impl Iterator<Item = Range<usize>> {
        let named = self.0.iter().filter(|s| !s.label.is_empty());
        named.map(|s| self.shown(s.range.start)..self.shown(s.range.end))
    }

    fn swap(&self, at: usize) -> Option<&Swap> {
        self.0.iter().find(|s| s.range.contains(&at))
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
        Ink::Link => run.color = theme.info,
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
        let named = |at: usize| self.hidden.swap(at).filter(|s| !s.label.is_empty());
        let near = |t: &&Touch| near(&t.range) && named(t.range.start).is_none_or(|s| s.range.end < t.range.end);
        let near: Vec<&Touch> = self.touches.iter().filter(near).collect();
        let boxes = self.hidden.0.iter().map(|s| &s.range);
        let edges = near.iter().map(|t| &t.range).chain(self.marked).chain(boxes);
        let mut cuts: Vec<usize> = edges.flat_map(|r| [r.start, r.end]).collect();
        cuts.retain(|at| line.start < *at && *at < line.end && named(*at).is_none_or(|s| s.range.start == *at));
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
            let part = match self.hidden.swap(from) {
                Some(swap) => swap.label.as_str(),
                None => text.get(from..to).unwrap_or_default(),
            };
            let mut run = self.plain(part.len());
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
            out.text.push_str(part);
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
        let away = Hidden::of(&bold, &[], Some(&(0..0)));
        let ranges: Vec<Range<usize>> = away.0.iter().map(|s| s.range.clone()).collect();
        assert_eq!(ranges, [2..4, 7..9]);
        assert_eq!([0, 2, 3, 4, 7, 9, 10].map(|i| away.shown(i)), [0, 2, 2, 2, 5, 5, 6]);
        assert_eq!([0, 1, 2, 4, 5, 6].map(|i| away.source(i)), [0, 1, 4, 6, 9, 10]);
        assert_eq!(Hidden::of(&bold, &[], Some(&(9..9))), Hidden::default());
        assert_eq!(Hidden::of(&bold, &[], None), away);
    }

    fn chip(range: Range<usize>, name: &str) -> Chip {
        let name = name.into();
        Chip { range, name }
    }

    #[test]
    fn a_chip_shows_its_name_and_every_place_in_it_is_one_of_its_ends() {
        let chips = [chip(3..40, "Fix it"), chip(41..80, "ab")];
        let away = Hidden::of(&[sign(5..7, 3..40), sign(81..83, 81..90)], &chips, None);
        let label = chips[0].label();
        assert_eq!(label, "\u{a0}Fix\u{a0}it\u{a0}×\u{a0}");
        let end = 3 + label.len();
        let next = end + 1 + chips[1].label().len();
        assert_eq!(
            [3, 40, 41, 80, 81, 83].map(|i| away.shown(i)),
            [3, end, end + 1, next, next + 1, next + 1]
        );
        assert_eq!(
            [2, 3, 4, end - 1, end, end + 1, next].map(|i| away.source(i)),
            [2, 3, 3, 40, 40, 41, 80]
        );
        assert_eq!(away.boxes().collect::<Vec<_>>(), [3..end, end + 1..next]);
        assert_eq!(
            (away.crossed(4), away.crossed(end - 1), away.crossed(end)),
            (None, Some(3..40), None)
        );
        assert_eq!(
            [(20, true), (20, false), (3, true), (40, false)].map(|(at, on)| outside(&chips, at, on)),
            [40, 3, 3, 40]
        );
    }

    #[test]
    fn a_long_name_is_cut_and_a_name_longer_than_its_link_still_has_its_places() {
        assert!(
            chip(0..99, &"a".repeat(40))
                .label()
                .contains(&format!("{}…", "a".repeat(32)))
        );
        let away = Hidden::of(&[], &[chip(1..4, "a b c d e")], None);
        assert_eq!((away.source(away.shown(4)), away.source(away.shown(9))), (4, 9));
    }
}
