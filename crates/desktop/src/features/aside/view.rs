use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, SharedString, Stateful, Window, div, px};
use shed_ui_core::timeline::Row;
use shed_ui_core::{Status, Thread, ThreadCall};
use shed_ui_kit::{Icon, Kind, Passage, Theme, button, icon, icon_button, segment, spinner};

use super::{Aside, ID};
use crate::base::asks::approval;
use crate::base::charts::chart_card;
use crate::base::here::{News, Wish};
use crate::base::look::boxed;
use crate::base::part::{Asks, Drawn, Slot, fill};
use crate::base::text::{copy_button, message, prompt};

fn mark(thread: &Thread, cx: &App) -> Option<AnyElement> {
    let t = Theme::of(cx);
    let dot = |color| {
        div()
            .flex_none()
            .size(px(7.))
            .rounded_full()
            .bg(color)
            .into_any_element()
    };
    match thread.status {
        Status::Approval => Some(dot(t.need)),
        Status::Failed => Some(dot(t.bad)),
        _ if thread.status.busy() => Some(spinner(format!("aside-{}", thread.id), t.info, cx)),
        _ if thread.unread => Some(dot(t.ok)),
        _ => None,
    }
}

fn hint(cx: &App) -> Div {
    let t = Theme::of(cx);
    div()
        .flex()
        .flex_col()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .px(px(32.))
        .text_center()
        .text_color(t.muted)
        .child(icon(Icon::Chat, 22., t.faint))
        .child("Ask about this thread without adding to it.")
        .child("It knows the conversation and works in the same folder.")
}

impl Aside {
    fn drawn(&self, id: u64, drawn: Drawn, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let slot = Slot::Drawn(id, drawn, None);
        div().children(fill(&self.here, &slot, window, cx)).into_any_element()
    }

    pub(super) fn listed(&self, cx: &Context<Self>) -> Option<Div> {
        let t = Theme::of(cx);
        let all = self.all(cx);
        if all.is_empty() {
            return None;
        }
        let tasks = all.iter().any(|t| t.task);
        let rows = all.into_iter().take(5).map(|thread| {
            let id = thread.id.clone();
            div()
                .id(SharedString::from(format!("listed-{id}")))
                .flex()
                .items_center()
                .gap(px(8.))
                .min_h(px(28.))
                .px(px(6.))
                .mx(px(-6.))
                .rounded(px(7.))
                .cursor_pointer()
                .hover(move |s| s.bg(t.hover))
                .child(icon(if thread.task { Icon::Person } else { Icon::Chat }, 14., t.faint))
                .child(div().flex_1().min_w_0().truncate().child(thread.title.clone()))
                .children(mark(&thread, cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.pick(Some(id.clone()), window, cx);
                    this.wish(Wish::Panel(ID), cx);
                }))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .child(div().py(px(4.)).child(shed_ui_kit::rule(cx)))
                .child(
                    div()
                        .text_color(t.faint)
                        .child(if tasks { "Side chats and agents" } else { "Side chats" }),
                )
                .children(rows),
        )
    }

    fn tab(&self, thread: &Thread, cx: &Context<Self>) -> Stateful<Div> {
        let id = thread.id.clone();
        let on = self.shown.as_ref() == Some(&id);
        segment(SharedString::from(format!("aside-tab-{id}")), "", on, cx)
            .flex_none()
            .max_w(px(180.))
            .children(mark(thread, cx))
            .child(div().min_w_0().truncate().child(thread.title.clone()))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(Some(id.clone()), window, cx)))
    }

    fn bar(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let all = self.all(cx);
        let tabs: Vec<_> = all.iter().map(|thread| self.tab(thread, cx)).collect();
        let small = |id: &'static str, glyph, name: &'static str| icon_button(id, glyph, name, cx).size(px(26.));
        let own = self.shown.clone().map(|id| {
            let gone = id.clone();
            [
                small("aside-promote", Icon::Out, "Open in the main view")
                    .on_click(cx.listener(move |this, _, _, cx| this.promote(id.clone(), cx))),
                small("aside-away", Icon::Archive, "Archive this side chat")
                    .on_click(cx.listener(move |this, _, window, cx| this.put_away(gone.clone(), window, cx))),
            ]
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .h(px(40.))
            .px(px(10.))
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .id("aside-tabs")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .overflow_x_scroll()
                    .children(tabs),
            )
            .child(
                small("aside-new", Icon::Plus, "New side chat")
                    .on_click(cx.listener(|this, _, window, cx| this.open_with("", window, cx))),
            )
            .children(own.into_iter().flatten())
    }

    fn reply(&mut self, id: u64, text: String, cx: &Context<Self>) -> AnyElement {
        let blocks = self.parsed.blocks(id, &text);
        let quote = text.clone();
        let add = button(("aside-add", id), "Add to chat", Kind::Ghost, cx)
            .h(px(24.))
            .on_click(cx.listener(move |this, _, _, cx| this.tell_all(News::Quote(quote.clone()), cx)));
        div()
            .flex()
            .flex_col()
            .child(message(&format!("aside-{id}"), &blocks, cx))
            .child(
                div()
                    .flex()
                    .ml(px(-4.))
                    .child(copy_button(format!("aside-copy-{id}"), text, cx))
                    .child(add),
            )
            .into_any_element()
    }

    fn quiet(id: u64, text: String, cx: &App) -> AnyElement {
        let t = Theme::of(cx);
        div()
            .id(("aside-row", id))
            .truncate()
            .text_size(px(12.))
            .text_color(t.muted)
            .child(text)
            .into_any_element()
    }

    fn row(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        match row {
            Row::User { id, text, .. } => div()
                .flex()
                .justify_end()
                .child(
                    div()
                        .max_w(gpui::relative(0.88))
                        .min_w_0()
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(14.))
                        .bg(t.message)
                        .text_size(px(13.5))
                        .line_height(px(20.))
                        .child(prompt(&format!("aside-said-{id}"), &text, cx)),
                )
                .into_any_element(),
            Row::Assistant { id, text } => self.reply(id, text, cx),
            Row::Worked { id, label, open } => div()
                .id(("aside-worked", id))
                .flex()
                .items_center()
                .gap(px(5.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(t.muted)
                .child(label)
                .child(icon(if open { Icon::Down } else { Icon::Right }, 12., t.faint))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.folds.remove(&id) {
                        this.folds.insert(id);
                    }
                    cx.notify();
                }))
                .into_any_element(),
            Row::Tools { id, label, .. } | Row::Note { id, text: label } => Self::quiet(id, label, cx),
            Row::Sketch { id, sketch } => self.drawn(id, Drawn::Sketch(sketch), window, cx),
            Row::Applet { id, applet } => self.drawn(id, Drawn::Applet(applet), window, cx),
            Row::Chart { id, chart } => chart_card(&format!("aside-{id}"), &chart, cx),
            Row::Board { id, board } => div()
                .children(fill(
                    &self.here,
                    &Slot::Board(format!("aside-{id}"), board, String::new()),
                    window,
                    cx,
                ))
                .into_any_element(),
            Row::Plan { id, steps } => {
                let done = steps.iter().filter(|s| s.status == "completed").count();
                Self::quiet(id, format!("Plan: {done} of {} done", steps.len()), cx)
            }
        }
    }

    fn state(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let t = Theme::of(cx);
        let (status, waiting, error) =
            self.detail(cx, |d| (d.thread.status, d.queued.len(), d.thread.error.clone()))?;
        let text = match (status, waiting) {
            (Status::Starting, _) => "Starting the agent".to_owned(),
            (Status::Working, 0) => "Working".to_owned(),
            (Status::Working, n) => format!("Working, {n} waiting"),
            _ => {
                let why = error?;
                return Some(div().text_color(t.bad).child(why).into_any_element());
            }
        };
        let line = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(12.))
            .text_color(t.muted);
        Some(
            line.child(spinner("aside-working", t.info, cx))
                .child(div().flex_1().child(text))
                .child(
                    icon_button("aside-stop", Icon::Stop, "Stop", cx)
                        .size(px(24.))
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(thread) = this.shown.clone() {
                                this.tell(ThreadCall::Stop { thread }, window, cx);
                            }
                        })),
                )
                .into_any_element(),
        )
    }

    pub(super) fn pane(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = Theme::of(cx);
        let rows = self.rows(cx).into_iter();
        let rows: Vec<AnyElement> = rows.map(|row| self.row(row, window, cx)).collect();
        let body = if self.shown.is_none() && !self.starting {
            hint(cx).into_any_element()
        } else {
            div()
                .id("aside-rows")
                .track_scroll(&self.scroll)
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap(px(12.))
                .p(px(16.))
                .children(rows)
                .when(self.starting, |s| s.child(shed_ui_kit::dots("aside-load", t.faint, cx)))
                .into_any_element()
        };
        let asked = self
            .shown
            .clone()
            .zip(self.detail(cx, |d| d.approval.clone()).flatten());
        let asked = asked.map(|(id, asked)| approval(&id, &asked, cx));
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(self.bar(cx))
            .child(Passage::new("aside-text", body))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(8.))
                    .p(px(12.))
                    .children(self.state(cx))
                    .children(asked)
                    .child(boxed(&self.field, cx)),
            )
    }
}
