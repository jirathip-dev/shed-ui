use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, ClickEvent, Context, Div, SharedString, div, uniform_list};
use shed_ui_core::diff::{File, Kind, Line};
use shed_ui_kit::{Passage, Theme, dots, tip};

use super::rows::{Spot, half, spots};
use super::{Review, Source};
use crate::base::diffs::{code_line, file_line};
use crate::base::noting::place_of;

fn numbers(lines: &[Line]) -> Option<(u32, u32)> {
    let ends = |side: fn(&Line) -> Option<u32>| {
        let all = lines.iter().filter_map(side);
        Some((all.clone().min()?, all.max()?))
    };
    ends(|l| l.new).or_else(|| ends(|l| l.old))
}

impl Review {
    pub(super) fn is_open(&self, file: &File) -> bool {
        self.sought.contains(&file.path) || self.own.shut == self.turned.contains(&file.path)
    }

    pub(super) fn rows(&self) -> Vec<Spot> {
        let files = self.files.as_ref().map_or(&[][..], |f| f);
        spots(files, |f| self.is_open(f), self.own.split)
    }

    pub(super) fn pane(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let centre = || {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.faint)
        };
        let body = match self.files.clone() {
            None => centre().child(dots("diff", t.faint, cx)).into_any_element(),
            Some(files) if files.is_empty() => centre().child("No changes").into_any_element(),
            Some(files) => {
                let all = Rc::new(self.rows());
                let lines = cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    let shown = all.get(range).unwrap_or_default();
                    let line = |spot: &Spot| this.diff_line(&files, *spot, cx);
                    shown.iter().filter_map(line).collect()
                });
                uniform_list("diff-lines", self.rows().len(), lines)
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .into_any_element()
            }
        };
        let seeking = self.seeking.as_ref().map(|(seeking, _)| seeking.clone());
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(self.review_bar(cx))
            .children(self.unshown(cx))
            .children(seeking)
            .child(Passage::new("diff-text", body))
            .child(self.note.clone())
    }

    fn take(&mut self, file: usize, at: usize, more: bool, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let from = match self.picked {
            Some((f, from, _)) if more && f == file => from,
            _ => at,
        };
        self.picked = Some((file, from, at));
        let files = self.files.clone().unwrap_or_default();
        let Some(chosen) = files.get(file) else { return };
        let lines = chosen.lines.get(from.min(at)..=from.max(at)).unwrap_or_default();
        let Some((first, last)) = numbers(lines) else { return };
        let git = self.here.read(cx).git.as_ref();
        let repo = git.filter(|_| !matches!(self.source, Source::Turn(_)));
        let repo = repo.and_then(|g| g.at.as_ref());
        let repo = repo.map_or_else(String::new, |n| format!("{n}/"));
        let mut place = place_of(&format!("{repo}{}", chosen.path), first, last);
        if let Source::Commit(commit) = &self.source {
            place = format!("{place} in {}", commit.id.get(..7).unwrap_or(&commit.id));
        }
        self.note.update(cx, |note, cx| note.point(place, window, cx));
        cx.notify();
    }

    fn quotable(&self, file: usize, at: usize, line: &Line, body: AnyElement, cx: &Context<Self>) -> AnyElement {
        if line.kind == Kind::Hunk {
            return body;
        }
        let t = Theme::of(cx);
        let range = |(f, a, b): (usize, usize, usize)| f == file && (a.min(b)..=a.max(b)).contains(&at);
        let chosen = self.picked.is_some_and(range);
        let mark = div().absolute().inset_0().bg(t.selection).opacity(0.6);
        div()
            .id(SharedString::from(format!("quote-{file}-{at}")))
            .relative()
            .w_full()
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover))
            .tooltip(tip("Write about this line"))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.take(file, at, event.modifiers().shift, window, cx);
            }))
            .child(body)
            .when(chosen, |s| s.child(mark))
            .into_any_element()
    }

    fn diff_line(&self, files: &[File], spot: Spot, cx: &Context<Self>) -> Option<AnyElement> {
        match spot {
            Spot::File(i) => {
                let file = files.get(i)?;
                let line = file_line(file, self.is_open(file), cx);
                if file.left {
                    let file = file.clone();
                    let load = cx.listener(move |this, _, window, cx| this.show_left(&file, window, cx));
                    return Some(line.tooltip(tip("Load this file")).on_click(load).into_any_element());
                }
                let path = file.path.clone();
                let line = line.on_click(cx.listener(move |this, _, _, cx| {
                    this.sought.remove(&path);
                    if !this.turned.remove(&path) {
                        this.turned.insert(path.clone());
                    }
                    cx.notify();
                }));
                Some(line.into_any_element())
            }
            Spot::Line(i, l) => {
                let file = files.get(i)?;
                let line = file.lines.get(l)?;
                Some(self.quotable(i, l, line, code_line(file, line, cx), cx))
            }
            Spot::Pair(i, old, new) => {
                let file = files.get(i)?;
                let half = |at: Option<usize>, left: bool| half(file, at.and_then(|l| file.lines.get(l)), left, cx);
                let row = div().flex().w_full().child(half(old, true)).child(half(new, false));
                let at = new.or(old)?;
                Some(self.quotable(i, at, file.lines.get(at)?, row.into_any_element(), cx))
            }
        }
    }
}
