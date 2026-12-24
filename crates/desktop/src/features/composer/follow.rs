use gpui::prelude::*;
use gpui::{App, Context, Div, Focusable as _, SharedString, Window, div, px};
use serde::{Deserialize, Serialize};
use shed_ui_core::{Reply, ThreadCall, fmt};
use shed_ui_kit::{Icon, Kind, Theme, button, icon, icon_button, segment};

use super::attach::Attached;
use super::{Composer, ID};
use crate::base::feature::slashes;
use crate::base::here::{News, View, fresh};
use crate::base::look::{card, line};
use crate::base::part::Asks;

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
        if !matches!(here.view, View::Thread(_)) || !self.attached.is_empty() {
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

    pub(super) fn send_other(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.field.focus_handle(cx).is_focused(window) {
            self.send(true, window, cx);
        } else {
            cx.propagate();
        }
    }

    pub(super) fn hurry(&self, index: usize, window: &Window, cx: &Context<Self>) {
        let open = self.here.read(cx).open.as_ref();
        if let Some(open) = open.filter(|o| index < o.queued.len()) {
            let thread = open.thread.id.clone();
            let index = u32::try_from(index).unwrap_or(u32::MAX);
            self.tell(ThreadCall::Hurry { thread, index }, window, cx);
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
        if let Some(last) = count.checked_sub(1).filter(|_| start) {
            self.take_back(last, true, window, cx);
        } else {
            cx.propagate();
        }
    }

    fn take_back(&mut self, index: usize, edit: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(thread) = self.thread_id(cx) else { return };
        if edit && self.attached.iter().any(|a| a.upload.is_none()) {
            self.notice("Wait until the attachments are ready", true, cx);
            return;
        }
        let index = u32::try_from(index).unwrap_or(u32::MAX);
        let from = thread.clone();
        self.ask(
            ThreadCall::Unqueue { thread, index },
            window,
            cx,
            move |this, reply, window, cx| {
                if let Reply::Prompt { text, files } = reply
                    && edit
                {
                    this.put_back(&from, text, files, window, cx);
                }
            },
        );
    }

    fn put_back(&mut self, from: &str, text: String, files: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let known = |f: String| Attached::known(fresh(), fmt::upload_name(&f).to_owned(), f);
        let files: Vec<Attached> = files.into_iter().map(known).collect();
        if self.thread_id(cx).as_deref() != Some(from) {
            self.drafts.insert(from.to_owned(), (text, files));
            return;
        }
        if !self.field.read(cx).text().trim().is_empty() || !self.attached.is_empty() {
            self.stash(window, cx);
        }
        self.attached.extend(files);
        self.field.update(cx, |c, cx| c.set(text, cx));
        self.focus(window, cx);
    }

    fn waiting(index: usize, text: &str, cx: &Context<Self>) -> Div {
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
                    .on_click(cx.listener(move |this, _, window, cx| this.hurry(index, window, cx))),
            )
            .child(
                small("edit-queued", Icon::Edit, "Edit")
                    .on_click(cx.listener(move |this, _, window, cx| this.take_back(index, true, window, cx))),
            )
            .child(
                small("unqueue", Icon::Close, "Remove")
                    .on_click(cx.listener(move |this, _, window, cx| this.take_back(index, false, window, cx))),
            )
    }

    pub(super) fn queue(&self, cx: &Context<Self>) -> Option<Div> {
        let t = Theme::of(cx);
        let open = self.here.read(cx).open.as_ref().filter(|o| !o.queued.is_empty())?;
        let rows = open
            .queued
            .iter()
            .enumerate()
            .map(|(i, text)| Self::waiting(i, text, cx));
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
                .rounded(px(12.))
                .border_1()
                .border_color(t.border)
                .bg(t.card)
                .text_color(t.muted)
                .children(paused)
                .children(rows),
        )
    }

    pub(super) fn settings(&self, cx: &Context<Self>) -> Div {
        let choice = |id: &'static str, label: &'static str, follow| {
            segment(id, label, self.own.follow == follow, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.own.follow = follow;
                this.remember(ID, &this.own, cx);
            }))
        };
        let choices = div()
            .flex()
            .gap(px(2.))
            .child(choice("follow-steer", "Steer", Follow::Steer))
            .child(choice("follow-queue", "Queue", Follow::Queue));
        card(cx).child(
            line(
                "Messages while the agent works",
                "Steer adds them to the running turn, if the agent takes them. Queue holds them for the next turn. ⌘↩ does the opposite.",
                choices,
                cx,
            )
            .border_b_0(),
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
