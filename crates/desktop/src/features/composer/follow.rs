use gpui::prelude::*;
use gpui::{App, Context, Div, Focusable as _, SharedString, Stateful, Window, div, px};
use serde::{Deserialize, Serialize};
use shed_ui_core::{Reply, ThreadCall, fmt};
use shed_ui_kit::{Icon, Kind, ROUND, Relief, Theme, button, icon, icon_button};

use super::Composer;
use super::attach::Attached;
use super::desk::came_back;
use crate::base::feature::slashes;
use crate::base::here::{News, View, fresh};
use crate::base::look::letter_row;
use crate::base::part::Asks;
use crate::base::posts::letters;

/// What a message does while the agent works.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Follow {
    #[default]
    Steer,
    Queue,
}

fn command(text: &str, known: impl Iterator<Item = &'static str>) -> Option<(&'static str, &str)> {
    let rest = text.strip_prefix('/')?;
    let (word, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let mut known = known;
    known.find(|name| *name == word).map(|name| (name, rest.trim()))
}

impl Composer {
    pub(super) fn busy(&self, cx: &App) -> bool {
        let open = self.here.read(cx).open.as_ref();
        open.is_some_and(|o| o.thread.status.busy())
    }

    pub(super) fn paused(&self, cx: &App) -> bool {
        let open = self.here.read(cx).open.as_ref();
        open.is_some_and(|o| !o.queued.is_empty() && !o.thread.status.busy())
    }

    pub(super) fn steers(&self, other: bool) -> bool {
        (self.own.follow == Follow::Steer) != other
    }

    pub(super) fn command(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let here = self.here.read(cx);
        if !matches!(here.view(), View::Thread(_)) || !self.attached.is_empty() {
            return false;
        }
        let known = slashes(here.features).map(|s| s.name);
        let Some((name, rest)) = command(text, known) else {
            return false;
        };
        let news = News::Slash(name, rest.to_owned());
        self.field.update(cx, |c, cx| c.set("", cx));
        self.tell_all(news, cx);
        true
    }

    pub(super) fn send_other(&mut self, other: bool, window: &Window, cx: &mut Context<Self>) {
        if self.field.focus_handle(cx).is_focused(window) {
            self.send(other, window, cx);
        } else {
            cx.propagate();
        }
    }

    fn named(&self, index: usize, cx: &App) -> Option<(u32, Option<u64>)> {
        let open = self.here.read(cx).open.as_ref()?;
        let place = u32::try_from(index).ok().filter(|_| index < open.queued.len())?;
        Some((place, open.keys.get(index).copied()))
    }

    pub(super) fn hurry_first(&self, window: &Window, cx: &Context<Self>) {
        if let Some(first) = self.named(0, cx) {
            self.hurry(first, window, cx);
        }
    }

    fn hurry(&self, (index, key): (u32, Option<u64>), window: &Window, cx: &Context<Self>) {
        if let Some(thread) = self.thread_id(cx) {
            self.tell(ThreadCall::Hurry { thread, index, key }, window, cx);
        }
    }

    pub(super) fn resume(&self, window: &Window, cx: &Context<Self>) {
        if let Some(thread) = self.thread_id(cx) {
            self.tell(ThreadCall::Resume { thread }, window, cx);
        }
    }

    pub(super) fn edit_last(&mut self, window: &Window, cx: &mut Context<Self>) {
        let count = self.here.read(cx).open.as_ref().map_or(0, |o| o.queued.len());
        let field = self.field.read(cx);
        let start = field.cursor() == 0 && self.field.focus_handle(cx).is_focused(window);
        let last = count.checked_sub(1).and_then(|last| self.named(last, cx));
        if let Some(last) = last.filter(|_| start) {
            self.take_back(last, true, window, cx);
        } else {
            cx.propagate();
        }
    }

    fn take_back(&mut self, named: (u32, Option<u64>), edit: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(thread) = self.thread_id(cx) else { return };
        if let Some(why) = self.unready().filter(|_| edit) {
            self.notice(why, true, cx);
            return;
        }
        let (index, key) = named;
        let from = thread.clone();
        let taken = move |result: Result<Reply, String>, cx: &mut App| match result {
            Ok(Reply::Prompt { text, files }) if edit => {
                let known = |f: String| Attached::known(fresh(), fmt::upload_name(&f).to_owned(), f);
                let files = files.into_iter().map(known).collect();
                came_back(&from, (text, files), None, cx);
                None
            }
            Ok(_) => None,
            Err(why) => Some(why),
        };
        let (gone, shown) = (taken.clone(), thread.clone());
        let then = move |this: &mut Self, result, window: &mut Window, cx: &mut Context<Self>| {
            if let Some(why) = taken(result, cx) {
                this.notice(why, true, cx);
            } else if edit && this.held.as_ref() == Some(&shown) {
                this.focus(window, cx);
            }
        };
        let call = ThreadCall::Unqueue { thread, index, key };
        self.ask_safely(call, window, cx, then, move |result, cx| drop(gone(result, cx)));
    }

    fn waiting(index: usize, text: &str, named: (u32, Option<u64>), cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let small =
            |id: &'static str, glyph, name: &'static str| icon_button((id, index), glyph, name, cx).size(px(22.));
        let label = if text.trim().is_empty() { "Attachments" } else { text };
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .min_h(px(26.))
            .child(icon(Icon::Clock, 13., t.faint))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(4.))
                    .truncate()
                    .child(SharedString::from(label.lines().collect::<Vec<_>>().join(" "))),
            )
            .child(
                small("hurry", Icon::Up, "Send now")
                    .on_click(cx.listener(move |this, _, window, cx| this.hurry(named, window, cx))),
            )
            .child(
                small("edit-queued", Icon::Edit, "Edit")
                    .on_click(cx.listener(move |this, _, window, cx| this.take_back(named, true, window, cx))),
            )
            .child(
                small("unqueue", Icon::Close, "Remove")
                    .on_click(cx.listener(move |this, _, window, cx| this.take_back(named, false, window, cx))),
            )
    }

    pub(super) fn waiting_letters(&self, cx: &Context<Self>) -> Option<Div> {
        let rows = letters(cx, self.held.as_deref()).into_iter().map(|letter| {
            let click = |edit: bool, button: Stateful<Div>| {
                let once = letter.id.clone();
                button.on_click(cx.listener(move |this, _, window, cx| this.take_letter(&once, edit, window, cx)))
            };
            letter_row(&letter, click, cx)
        });
        let rows: Vec<Div> = rows.collect();
        let whole = div().px(px(12.)).py(px(4.)).rounded(px(ROUND)).raised(cx);
        (!rows.is_empty()).then(|| whole.children(rows))
    }

    pub(super) fn queue(&self, cx: &Context<Self>) -> Option<Div> {
        let t = Theme::of(cx);
        let open = self.here.read(cx).open.as_ref().filter(|o| !o.queued.is_empty())?;
        let rows = open
            .queued
            .iter()
            .enumerate()
            .filter_map(|(i, text)| Some(Self::waiting(i, text, self.named(i, cx)?, cx)));
        let paused = self.paused(cx).then(|| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .min_h(px(30.))
                .child("Paused. These wait until you go on.")
                .child(
                    button("resume", "Resume", Kind::Outline, cx)
                        .on_click(cx.listener(|this, _, window, cx| this.resume(window, cx))),
                )
        });
        Some(
            div()
                .flex()
                .flex_col()
                .px(px(12.))
                .py(px(6.))
                .rounded(px(ROUND))
                .raised(cx)
                .text_color(t.muted)
                .children(paused)
                .children(rows),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::command;

    #[test]
    fn only_a_whole_first_word_is_a_command() {
        let known = || ["side", "fork"].into_iter();
        assert_eq!(command("/side what is  this", known()), Some(("side", "what is  this")));
        assert_eq!(command("/fork", known()), Some(("fork", "")));
        for not in ["/forks", "side", " /fork", "/", "/src/fork"] {
            assert_eq!(command(not, known()), None, "{not}");
        }
    }
}
