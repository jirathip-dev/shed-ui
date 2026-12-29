use gpui::prelude::*;
use gpui::{Context, Div, SharedString, Stateful, Window, div, px};
use shed_ui_core::page::Action;
use shed_ui_core::{PageCall, Reply, Team, Thread, Worker, fmt};
use shed_ui_kit::{Icon, Kind, Theme, button, icon};

use super::{Aside, ID};
use crate::base::here::Wish;
use crate::base::look::stand_look;
use crate::base::part::Asks;
use crate::base::text::now;

const SHOWN: usize = 5;

impl Aside {
    fn team(&self, cx: &Context<Self>) -> Team {
        let here = self.here.read(cx);
        let parts = here.thread_id().zip(here.session.as_ref());
        parts.map_or_default(|(id, session)| session.store().team(id))
    }

    pub(super) fn listed(&self, cx: &Context<Self>) -> Option<Div> {
        let (mut chats, team) = (self.all(cx), self.team(cx));
        chats.retain(|t| !t.task);
        let none = team.running.is_empty() && team.previous.is_empty();
        (!chats.is_empty() || !none).then(|| {
            div()
                .flex()
                .flex_col()
                .children((!none).then(|| self.agents(&team, cx)))
                .children((!chats.is_empty()).then(|| Self::chats(chats, cx)))
        })
    }

    fn part(name: impl Into<SharedString>, side: String, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        div()
            .flex()
            .flex_col()
            .child(div().py(px(4.)).child(shed_ui_kit::rule(cx)))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_color(t.faint)
                    .child(name.into())
                    .child(side),
            )
    }

    fn line(id: String, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        div()
            .id(SharedString::from(id))
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(28.))
            .px(px(6.))
            .mx(px(-6.))
            .rounded(px(7.))
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover))
    }

    fn chats(chats: Vec<Thread>, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let rows = chats.into_iter().take(SHOWN).map(|thread| {
            let id = thread.id.clone();
            Self::line(format!("listed-{id}"), cx)
                .child(icon(Icon::Chat, 14., t.faint))
                .child(div().flex_1().min_w_0().truncate().child(thread.title.clone()))
                .children(super::view::mark(&thread, cx))
                .on_click(cx.listener(move |this, _, window, cx| this.open_beside(id.clone(), window, cx)))
        });
        Self::part("Side chats", String::new(), cx).children(rows)
    }

    fn open_beside(&mut self, thread: String, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(Some(thread), window, cx);
        self.wish(Wish::Panel(ID), cx);
    }

    fn agents(&self, team: &Team, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let open = self.earlier;
        let earlier = (!team.previous.is_empty()).then(|| {
            Self::line("agents-earlier".into(), cx)
                .text_color(t.muted)
                .child(icon(if open { Icon::Down } else { Icon::Right }, 12., t.faint))
                .child(format!("Previous agents ({})", team.previous.len()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.earlier = !this.earlier;
                    cx.notify();
                }))
        });
        let previous = team.previous.iter().filter(|_| open);
        let offers = team.offers.iter().enumerate().map(|(i, action)| {
            let act = action.clone();
            button(("agents-offer", i), action.name.clone(), Kind::Outline, cx)
                .on_click(cx.listener(move |this, _, window, cx| this.act(&act, window, cx)))
        });
        Self::part("Agents", team.count.clone(), cx)
            .children(team.running.iter().map(|w| Self::worker(w, cx)))
            .children(offers)
            .children(earlier)
            .children(previous.map(|w| Self::worker(w, cx)))
    }

    fn worker(worker: &Worker, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let (mark, color) = stand_look(worker.stand, &t);
        let color = if worker.lost { t.faint } else { color };
        let (thread, place) = (worker.thread.clone(), worker.place.clone());
        let state = format!("{} · {}", worker.word, fmt::ago(now(), worker.since));
        let words = div()
            .flex_1()
            .min_w_0()
            .child(div().truncate().child(worker.title.clone()))
            .child(
                div()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(t.muted)
                    .child(worker.who.clone()),
            )
            .children(worker.note.clone().map(|note| {
                div()
                    .text_size(px(12.))
                    .text_color(if worker.lost { t.muted } else { color })
                    .child(note)
            }));
        Self::line(format!("agent-{}", worker.id), cx)
            .py(px(4.))
            .child(icon(mark, 14., color))
            .child(words)
            .child(div().flex_none().text_size(px(12.)).text_color(t.muted).child(state))
            .on_click(cx.listener(move |this, _, window, cx| match (&thread, &place) {
                (Some(thread), _) => this.open_beside(thread.clone(), window, cx),
                (None, Some(place)) => this.go(place.clone(), cx),
                (None, None) => this.notice("That agent cannot be opened from here now", true, cx),
            }))
    }

    fn act(&self, action: &Action, window: &Window, cx: &mut Context<Self>) {
        let (act, args) = (action.act.clone(), action.args.clone());
        self.ask(PageCall::Act { act, args }, window, cx, |this, reply, _, cx| {
            if let Reply::Outcome { outcome } = reply
                && let Some(text) = outcome.text
            {
                this.notice(text, false, cx);
            }
        });
    }
}
