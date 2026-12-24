use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Entity, SharedString, Window, actions, div, px, uniform_list};
use serde::{Deserialize, Serialize};
use shed_ui_core::call::DiffScope;
use shed_ui_core::diff::{self, File, Kind, Line};
use shed_ui_core::highlight::language;
use shed_ui_core::{GitCall, Reply};
use shed_ui_kit::{Icon, MONO, Theme, dots, icon_button, segment, tip};

use crate::base::diffs::{code_line, file_line, shade};
use crate::base::feature::{Feature, Key, Panel};
use crate::base::here::{Here, News, Wish};
use crate::base::part::{Asks, Part, on, open};
use crate::base::text::code;

const ID: &str = "diff";

actions!(review, [ToggleDiff]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[Key::new::<ToggleDiff>("diff", "Changes", "cmd-d", 9)
        .item("View", 21, "Changes")
        .everywhere::<ToggleDiff>()],
    panel: Some(Panel {
        id: ID,
        name: "Changes",
        tip: "Changes (⌘D)",
        icon: Icon::Diff,
        rank: 1,
        needs_thread: true,
    }),
    ..Feature::new(open::<Review>)
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    split: bool,
}

/// The changes panel.
pub struct Review {
    here: Entity<Here>,
    own: Own,
    scope: DiffScope,
    files: Option<Rc<Vec<File>>>,
    shut: BTreeSet<String>,
    turn: Option<u64>,
}

impl Asks for Review {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Review {
    const PANEL: &'static str = ID;

    fn new(here: Entity<Here>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let own = here.read(cx).prefs.own("review");
        Self {
            here,
            own,
            scope: DiffScope::default(),
            files: None,
            shut: BTreeSet::new(),
            turn: None,
        }
    }

    fn panel(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.pane(cx).into_any_element()
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Leaving => {
                (self.scope, self.files, self.turn) = (DiffScope::default(), None, None);
                self.shut.clear();
            }
            News::Shown(ID) | News::Stale(ID) => self.load(window, cx),
            News::Changes(item) => self.show_turn(*item, window, cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        on::<_, ToggleDiff>(root, this, |this, _, cx| this.wish(Wish::Panel(ID), cx))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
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

fn spots(files: &[File], shut: &BTreeSet<String>, split: bool) -> Vec<Spot> {
    let mut out = Vec::new();
    for (i, file) in files.iter().enumerate() {
        out.push(Spot::File(i));
        if shut.contains(&file.path) {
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

fn half(file: &File, line: Option<&Line>, left: bool, cx: &App) -> gpui::Div {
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
    row.bg(shade(line.kind, &t))
        .child(
            div()
                .flex_none()
                .w(px(38.))
                .text_right()
                .text_color(t.faint)
                .child(number.map_or_default(|n| n.to_string())),
        )
        .child(
            div()
                .pl(px(10.))
                .whitespace_nowrap()
                .child(code(language(&file.path), &line.text, cx)),
        )
}

impl Review {
    fn load(&self, window: &Window, cx: &Context<Self>) {
        let Some(thread) = self.thread_id(cx) else {
            return;
        };
        let (asked, scope, turn) = (thread.clone(), self.scope, self.turn);
        let command = match turn {
            Some(item) => GitCall::TurnDiff { thread, item },
            None => GitCall::Diff { thread, scope },
        };
        self.ask(command, window, cx, move |this, reply, _, cx| {
            if let Reply::Text { text } = reply
                && this.thread_id(cx).as_ref() == Some(&asked)
                && (this.scope, this.turn) == (scope, turn)
            {
                this.files = Some(Rc::new(diff::parse(&text)));
            }
        });
    }

    fn show_turn(&mut self, item: u64, window: &Window, cx: &mut Context<Self>) {
        (self.turn, self.files) = (Some(item), None);
        if self.here.read(cx).tab == Some(ID) {
            self.load(window, cx);
        } else {
            self.wish(Wish::Panel(ID), cx);
        }
        cx.notify();
    }

    fn review_bar(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let scope = |id, label: &'static str, to: DiffScope| {
            let on = self.turn.is_none() && self.scope == to;
            segment(id, label, on, cx).on_click(cx.listener(move |this, _, window, cx| {
                (this.scope, this.files, this.turn) = (to, None, None);
                this.load(window, cx);
                cx.notify();
            }))
        };
        let (added, removed) = self
            .files
            .iter()
            .flat_map(|f| f.iter())
            .fold((0, 0), |(a, d), f| (a + f.additions, d + f.deletions));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .px(px(10.))
            .py(px(6.))
            .child(scope("scope-working", "Uncommitted", DiffScope::Working))
            .child(scope("scope-branch", "Whole branch", DiffScope::Branch))
            .when(self.turn.is_some(), |s| {
                s.child(segment("scope-turn", "One message", true, cx))
            })
            .child(div().flex_1())
            .child(div().text_size(px(12.)).text_color(t.ok).child(format!("+{added}")))
            .child(div().text_size(px(12.)).text_color(t.bad).child(format!("-{removed}")))
            .child(
                icon_button("split-diff", Icon::Panel, "Side by side", cx)
                    .when(self.own.split, move |s| s.bg(t.active))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.own.split = !this.own.split;
                        this.remember("review", &this.own, cx);
                    })),
            )
            .child(
                icon_button("reload-diff", Icon::Refresh, "Reload", cx)
                    .on_click(cx.listener(|this, _, window, cx| this.load(window, cx))),
            )
    }

    fn pane(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let bar = self.review_bar(cx);
        let files = self.files.clone();
        let note = |text: &'static str| {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.faint)
                .child(text)
                .into_any_element()
        };
        let body = match files {
            None => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(dots("diff", t.faint, cx))
                .into_any_element(),
            Some(files) if files.is_empty() => note("No changes"),
            Some(files) => {
                let all = Rc::new(spots(&files, &self.shut, self.own.split));
                uniform_list(
                    "diff-lines",
                    all.len(),
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        let shown = all.get(range).unwrap_or_default();
                        shown
                            .iter()
                            .filter_map(|spot| this.diff_line(&files, *spot, cx))
                            .collect()
                    }),
                )
                .flex_1()
                .min_h_0()
                .into_any_element()
            }
        };
        div().flex().flex_col().size_full().child(bar).child(body)
    }

    fn quotable(
        file_at: usize,
        at: usize,
        file: &File,
        line: &Line,
        body: gpui::AnyElement,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let Some(number) = line.new.or(line.old) else {
            return body;
        };
        let t = Theme::of(cx);
        let text = format!("`{}:{number}` ", file.path);
        div()
            .id(SharedString::from(format!("quote-{file_at}-{at}")))
            .w_full()
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover))
            .tooltip(tip("Ask about this line"))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.tell_all(News::Words(text.clone()), cx);
            }))
            .child(body)
            .into_any_element()
    }

    fn diff_line(&self, files: &[File], spot: Spot, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        match spot {
            Spot::File(i) => {
                let file = files.get(i)?;
                let (path, open) = (file.path.clone(), !self.shut.contains(&file.path));
                let line = file_line(file, open, cx).on_click(cx.listener(move |this, _, _, cx| {
                    if !this.shut.remove(&path) {
                        this.shut.insert(path.clone());
                    }
                    cx.notify();
                }));
                Some(line.into_any_element())
            }
            Spot::Line(i, l) => {
                let file = files.get(i)?;
                let line = file.lines.get(l)?;
                Some(Self::quotable(i, l, file, line, code_line(file, line, cx), cx))
            }
            Spot::Pair(i, old, new) => {
                let file = files.get(i)?;
                let half = |at: Option<usize>, left: bool| half(file, at.and_then(|l| file.lines.get(l)), left, cx);
                let row = div().flex().w_full().child(half(old, true)).child(half(new, false));
                let at = new.or(old)?;
                Some(Self::quotable(
                    i,
                    at,
                    file,
                    file.lines.get(at)?,
                    row.into_any_element(),
                    cx,
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_by_side_puts_a_change_on_one_row() {
        let text = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,3 +1,4 @@\n s\n-a\n+b\n+c\n t\n";
        let files = diff::parse(text);
        let all = spots(&files, &BTreeSet::new(), true);
        let pairs = all.iter().filter(|s| matches!(s, Spot::Pair(..))).count();
        assert_eq!(pairs, 4);
        assert!(all.contains(&Spot::Pair(0, Some(2), Some(3))), "{all:?}");
        assert!(all.contains(&Spot::Pair(0, None, Some(4))), "{all:?}");
    }

    #[test]
    fn a_closed_file_keeps_only_its_header() {
        let text = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/y b/y\n--- a/y\n+++ b/y\n@@ -1 +1 @@\n-a\n+b\n";
        let files = diff::parse(text);
        let shut = BTreeSet::from(["x".to_owned()]);
        let all = spots(&files, &shut, false);
        assert_eq!(all.first(), Some(&Spot::File(0)));
        assert_eq!(all.get(1), Some(&Spot::File(1)));
        assert_eq!(all.len(), 5);
    }
}
