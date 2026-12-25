use gpui::prelude::*;
use gpui::{App, div, px};
use shed_ui_core::diff::{File, Kind, Line};
use shed_ui_core::highlight::language;
use shed_ui_kit::{MONO, Theme};

use crate::base::diffs::shade;
use crate::base::text::{code, code_words};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Spot {
    File(usize),
    Line(usize, usize),
    Pair(usize, Option<usize>, Option<usize>),
}

fn pairs(file: usize, lines: &[Line]) -> Vec<Spot> {
    let mut out = Vec::new();
    let (mut old, mut new): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    let flush = |old: &mut Vec<usize>, new: &mut Vec<usize>, out: &mut Vec<Spot>| {
        for i in 0..old.len().max(new.len()) {
            out.push(Spot::Pair(file, old.get(i).copied(), new.get(i).copied()));
        }
        old.clear();
        new.clear();
    };
    for (i, line) in lines.iter().enumerate() {
        match line.kind {
            Kind::Removed => {
                if !new.is_empty() {
                    flush(&mut old, &mut new, &mut out);
                }
                old.push(i);
            }
            Kind::Added => new.push(i),
            Kind::Same => {
                flush(&mut old, &mut new, &mut out);
                out.push(Spot::Pair(file, Some(i), Some(i)));
            }
            Kind::Hunk => {
                flush(&mut old, &mut new, &mut out);
                out.push(Spot::Line(file, i));
            }
        }
    }
    flush(&mut old, &mut new, &mut out);
    out
}

pub(super) fn spots(files: &[File], open: impl Fn(&File) -> bool, split: bool) -> Vec<Spot> {
    let mut out = Vec::new();
    for (i, file) in files.iter().enumerate() {
        out.push(Spot::File(i));
        if !open(file) {
            continue;
        }
        if split {
            out.extend(pairs(i, &file.lines));
        } else {
            out.extend((0..file.lines.len()).map(|l| Spot::Line(i, l)));
        }
    }
    out
}

pub(super) fn half(file: &File, line: Option<&Line>, left: bool, cx: &App) -> gpui::Div {
    let t = Theme::of(cx);
    let row = div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .h(px(22.))
        .overflow_hidden()
        .font_family(MONO)
        .text_size(px(11.5))
        .when(!left, |s| s.border_l_1().border_color(t.border));
    let Some(line) = line else { return row.bg(t.hover) };
    let number = if left { line.old } else { line.new };
    let kind = language(&file.path);
    let code = if left {
        code(kind, &line.text, cx).into_any_element()
    } else {
        let id = format!("{}:{}", file.path, number.unwrap_or_default());
        code_words(id, kind, &line.text, cx).into_any_element()
    };
    row.bg(shade(line.kind, &t))
        .child(
            div()
                .flex_none()
                .w(px(38.))
                .text_right()
                .text_color(t.faint)
                .child(number.map_or_default(|n| n.to_string())),
        )
        .child(div().pl(px(10.)).whitespace_nowrap().child(code))
}

#[cfg(test)]
mod tests {
    use shed_ui_core::diff;

    use super::*;

    #[test]
    fn side_by_side_puts_a_change_on_one_row() {
        let text = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,3 +1,4 @@\n s\n-a\n+b\n+c\n t\n";
        let files = diff::parse(text);
        let all = spots(&files, |_| true, true);
        let pairs = all.iter().filter(|s| matches!(s, Spot::Pair(..))).count();
        assert_eq!(pairs, 4);
        assert!(all.contains(&Spot::Pair(0, Some(2), Some(3))), "{all:?}");
        assert!(all.contains(&Spot::Pair(0, None, Some(4))), "{all:?}");
    }

    #[test]
    fn a_closed_file_keeps_only_its_header() {
        let text = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/y b/y\n--- a/y\n+++ b/y\n@@ -1 +1 @@\n-a\n+b\n";
        let files = diff::parse(text);
        let all = spots(&files, |f| f.path != "x", false);
        assert_eq!(all.first(), Some(&Spot::File(0)));
        assert_eq!(all.get(1), Some(&Spot::File(1)));
        assert_eq!(all.len(), 5);
    }
}
