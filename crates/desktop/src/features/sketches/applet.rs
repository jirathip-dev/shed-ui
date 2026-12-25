use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{Context, Div, Entity, Render, Window, div, px};
use shed_ui_core::applet::{TAKE, Told, Wanted, fill, give, refusal, sized, taken};
use shed_ui_core::{AppletCall, Reply};
use shed_ui_kit::{Icon, Kind, Theme, button, icon_button};

use super::{Paper, Sketches};
use crate::base::here::Wish;
use crate::base::part::{Asks as _, Drawn, cover};

const DECLINED: &str = "The person declined";
const UNREAD: Duration = Duration::from_millis(600);

pub(super) struct Question {
    wanted: Wanted,
    text: String,
    since: Option<Instant>,
}

pub(super) struct Whole {
    sketches: Entity<Sketches>,
    id: u64,
}

impl Render for Whole {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let room = window.viewport_size().height - px(230.);
        let id = self.id;
        self.sketches.update(cx, |sketches, cx| {
            let asking = sketches.question(id, cx);
            let high = if asking.is_some() { room - px(220.) } else { room };
            let title = sketches.pages.get(&id).map(|p| p.drawn.title().to_owned());
            let sheet = sketches.sheet(id).map(shed_ui_web::Sheet::element);
            let shut = icon_button("view-small", Icon::Close, "Back to the thread", cx);
            let shut = shut.on_click(cx.listener(|this, _, _, cx| this.wish(Wish::Dismiss, cx)));
            let head = div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(14.))
                .py(px(8.))
                .children(title)
                .child(shut);
            div()
                .flex()
                .flex_col()
                .child(head)
                .child(div().relative().w_full().h(high).children(sheet))
                .children(asking)
        })
    }
}

impl Sketches {
    pub(super) fn enlarge(&mut self, id: u64, window: &Window, cx: &mut Context<Self>) {
        if self.whole.is_some() || self.sheet(id).is_none() {
            return;
        }
        self.whole = Some(id);
        let sketches = cx.entity();
        let view = cx.new(|_| Whole { sketches, id });
        cx.observe_release(&view, move |this, _, cx| {
            this.whole = None;
            if let Some(sheet) = this.sheet(id) {
                sheet.run(&fill(false), |_| ());
            }
            cx.notify();
        })
        .detach();
        if let Some(sheet) = self.sheet(id) {
            sheet.run(&fill(true), |_| ());
        }
        let wide = f32::from(window.viewport_size().width) - 96.;
        cover(&self.here, wide, &view, None, cx);
        cx.notify();
    }

    pub(super) fn larger(id: u64, cx: &Context<Self>) -> gpui::Stateful<Div> {
        icon_button(("view-large", id), Icon::Out, "Full size", cx)
            .size(px(24.))
            .on_click(cx.listener(move |this, _, window, cx| this.enlarge(id, window, cx)))
    }

    pub(super) fn listen(&self, id: u64, window: &Window, cx: &Context<Self>) {
        let Some(sheet) = self.sheet(id) else { return };
        let (this, mut cx) = (cx.weak_entity(), window.to_async(cx));
        sheet.run(TAKE, move |text| {
            let Some(taken) = text.ok().and_then(|t| taken(&t)) else {
                return;
            };
            this.update_in(&mut cx, |this, window, cx| {
                this.grow(id, f32::from(u16::try_from(taken.high).unwrap_or(u16::MAX)), window);
                for wanted in taken.asks {
                    this.wanted(id, wanted, window, cx);
                }
            })
            .ok();
        });
    }

    fn answer(&self, id: u64, wanted: u64, answer: &str) {
        if let Some(sheet) = self.sheet(id) {
            sheet.run(&give(wanted, answer), |_| ());
        }
    }

    fn wanted(&mut self, id: u64, wanted: Wanted, window: &Window, cx: &mut Context<Self>) {
        let Some(mode) = &wanted.mode else {
            return self.pass(id, wanted, false, window, cx);
        };
        if mode == "fullscreen" && self.live == Some(id) {
            self.enlarge(id, window, cx);
        } else if mode == "inline" && self.whole == Some(id) {
            self.wish(Wish::Dismiss, cx);
        }
        let whole = mode == "fullscreen" && self.whole == Some(id);
        self.answer(id, wanted.id, &sized(whole));
    }

    fn pass(&self, id: u64, wanted: Wanted, sure: bool, window: &Window, cx: &Context<Self>) {
        let Some(Drawn::Applet(applet)) = self.pages.get(&id).map(|p| &p.drawn) else {
            return;
        };
        let Some(thread) = self.thread_id(cx) else { return };
        let ask = AppletCall::Ask {
            thread,
            file: applet.file.clone(),
            body: wanted.body.clone(),
            sure,
        };
        let number = wanted.id;
        let heard = move |this: &mut Self, reply, window: &mut Window, cx: &mut Context<Self>| {
            if let Reply::Applet { told } = reply {
                this.told(id, wanted, told, window, cx);
            }
        };
        self.ask_or(ask, window, cx, heard, move |this, why, _, _| {
            this.answer(id, number, &refusal(&why));
        });
    }

    fn told(&mut self, id: u64, wanted: Wanted, told: Told, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = told.question {
            if let Some(page) = self.pages.get_mut(&id) {
                page.asks.push(Question {
                    wanted,
                    text,
                    since: None,
                });
            }
            window.refresh();
            return;
        }
        if let Some(link) = told.link {
            if self.live != Some(id) && self.whole != Some(id) {
                return self.answer(id, wanted.id, &refusal("Links open only from a click in the view"));
            }
            cx.open_url(&link);
        }
        self.answer(id, wanted.id, &told.answer.unwrap_or_default());
    }

    fn decide(&mut self, id: u64, yes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let read = |q: &Question| q.since.is_some_and(|since| since.elapsed() > UNREAD);
        let Some(page) = self.pages.get_mut(&id).filter(|p| p.asks.first().is_some_and(read)) else {
            return;
        };
        let Question { wanted, .. } = page.asks.remove(0);
        if yes {
            self.pass(id, wanted, true, window, cx);
        } else {
            self.answer(id, wanted.id, &refusal(DECLINED));
        }
        window.refresh();
    }

    pub(super) fn question(&mut self, id: u64, cx: &Context<Self>) -> Option<Div> {
        let t = Theme::of(cx);
        let question = self.pages.get_mut(&id)?.asks.first_mut()?;
        question.since.get_or_insert_with(Instant::now);
        let choice = |name, label, kind, yes| {
            button((name, id), label, kind, cx)
                .on_click(cx.listener(move |this, _, window, cx| this.decide(id, yes, window, cx)))
        };
        let text = div()
            .id(("view-asks", id))
            .max_h(px(160.))
            .overflow_y_scroll()
            .child(question.text.clone());
        let choices = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .child(choice("view-no", "Don't allow", Kind::Outline, false))
            .child(choice("view-yes", "Allow", Kind::Primary, true));
        let asks = div().flex().flex_col().gap(px(10.)).px(px(12.)).py(px(10.));
        let asks = asks.border_t_1().border_color(t.border).bg(t.card);
        Some(asks.child(text).child(choices))
    }

    pub(super) fn sheet(&self, id: u64) -> Option<&shed_ui_web::Sheet> {
        match &self.pages.get(&id)?.paper {
            Paper::Here(sheet, _) => Some(sheet),
            Paper::Coming | Paper::Gone => None,
        }
    }
}
