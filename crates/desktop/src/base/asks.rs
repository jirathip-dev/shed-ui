use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, ScrollHandle, SharedString, Stateful, Subscription,
    Window, canvas, div, px,
};
use shed_ui_core::question::{CARD, filled, written};
use shed_ui_core::timeline::Row;
use shed_ui_core::{Approval, Arg, Command, Pick, Query, Questions, Reply, ThreadCall};
use shed_ui_kit::{Field, FieldEvent, Icon, Kind, MONO, ROUND, Relief, Theme, alpha, button, icon, icon_button};

use crate::base::here::{Here, News};
use crate::base::look::boxed;
use crate::base::part::Asks;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    Open,
    Going,
    Taken,
}

/// What an agent waits for: a permission or an answer. It keeps what was filled in while another thread is open.
pub struct Card {
    here: Entity<Here>,
    thread: String,
    approval: Approval,
    given: Vec<Arg>,
    fields: Vec<(String, Entity<Field>)>,
    stops: HashMap<(String, usize), FocusHandle>,
    scroll: ScrollHandle,
    revealed: Rc<RefCell<Option<FocusHandle>>>,
    hidden: bool,
    refusing: bool,
    answer: Answer,
    turn: FocusHandle,
    held: Vec<Subscription>,
}

impl Asks for Card {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

/// The card of a thread, the same one for as long as it asks the same.
pub fn approval(
    here: &Entity<Here>,
    thread: &str,
    approval: &Approval,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Card> {
    let key = (thread.to_owned(), approval.id.clone());
    let kept = here.read(cx).cards.iter();
    let done = kept.filter(|(of, card)| of.0 == thread && **of != key && card.read(cx).answer == Answer::Taken);
    let done: Vec<_> = done.map(|(key, _)| key.clone()).collect();
    if !done.is_empty() {
        here.update(cx, |here, _| here.cards.retain(|key, _| !done.contains(key)));
    }
    let kept = here.read(cx).cards.get(&key).cloned();
    if let Some(card) = kept.filter(|card| card.read(cx).approval == *approval) {
        return card;
    }
    let card = cx.new(|cx| Card::new(here, thread, approval, window, cx));
    here.update(cx, |here, _| here.cards.insert(key, card.clone()));
    card
}

/// While the card of a question is open, the line above it does not say the same again.
pub fn shorten(here: &Here, thread: &str, asked: &Approval, rows: &mut [Row], cx: &App) {
    let card = here.cards.get(&(thread.to_owned(), asked.id.clone()));
    let hidden = card
        .map(|card| card.read(cx))
        .is_some_and(|card| card.hidden && card.approval == *asked);
    if !hidden {
        asked.shorten(rows);
    }
}

impl Card {
    fn new(here: &Entity<Here>, thread: &str, approval: &Approval, window: &Window, cx: &mut Context<Self>) -> Self {
        let mut card = Self {
            here: here.clone(),
            thread: thread.to_owned(),
            approval: approval.clone(),
            given: Vec::new(),
            fields: Vec::new(),
            stops: HashMap::new(),
            scroll: ScrollHandle::new(),
            revealed: Rc::default(),
            hidden: false,
            refusing: false,
            answer: Answer::Open,
            turn: cx.focus_handle().tab_stop(true),
            held: Vec::new(),
        };
        if let Some(questions) = &approval.questions {
            card.given = questions.begin();
            for query in &questions.all {
                for at in 0..query.picks.len() {
                    card.stops
                        .insert((query.key.clone(), at), cx.focus_handle().tab_stop(true));
                }
                card.add_field(query, window, cx);
            }
        }
        card
    }

    fn add_field(&mut self, query: &Query, window: &Window, cx: &mut Context<Self>) {
        let Some(key) = query.words().map(str::to_owned) else {
            return;
        };
        let field = cx.new(|cx| Field::new(query.hint(), cx).many(px(120.)));
        if query.picks.is_empty() {
            field.update(cx, |f, cx| f.set(query.chosen.clone(), cx));
        }
        let name = key.clone();
        let hear = move |this: &mut Self,
                         field: &Entity<Field>,
                         event: &FieldEvent,
                         window: &mut Window,
                         cx: &mut Context<Self>| {
            match event {
                FieldEvent::Changed if this.answer != Answer::Open => {
                    let kept = filled(&this.given, &name).to_owned();
                    if field.read(cx).text() != kept {
                        field.update(cx, |field, cx| field.set(kept, cx));
                    }
                }
                FieldEvent::Changed => {
                    this.given = written(&this.given, &name, field.read(cx).text());
                    cx.notify();
                }
                FieldEvent::Submit => this.enter(field, window, cx),
                _ => {}
            }
        };
        self.held.push(cx.subscribe_in(&field, window, hear));
        self.fields.push((key, field));
    }

    fn hide(&mut self, hidden: bool, cx: &mut Context<Self>) {
        (self.hidden, self.refusing) = (hidden, false);
        self.tell_all(News::Card, cx);
        cx.notify();
    }

    fn refuse(&mut self, refusing: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.refusing = refusing;
        window.focus(&self.turn, cx);
        cx.notify();
    }

    fn enter(&mut self, field: &Entity<Field>, window: &Window, cx: &mut Context<Self>) {
        if self.approval.questions.as_ref().is_some_and(|q| q.all.len() > 1) {
            field.update(cx, Field::break_line);
        } else {
            self.send(window, cx);
        }
    }

    fn send(&mut self, window: &Window, cx: &mut Context<Self>) {
        let ready = self.approval.questions.as_ref().is_some_and(|q| q.ready(&self.given));
        if ready && !self.refusing {
            self.reply(self.approval.reply(&self.thread, &self.given), window, cx);
        }
    }

    fn answer(&mut self, choice: String, window: &Window, cx: &mut Context<Self>) {
        let call = ThreadCall::Answer {
            thread: self.thread.clone(),
            approval: self.approval.id.clone(),
            asking: Some(self.approval.asking),
            choice,
        };
        self.reply(call, window, cx);
    }

    fn reply(&mut self, call: impl Into<Command>, window: &Window, cx: &mut Context<Self>) {
        if self.answer != Answer::Open {
            return;
        }
        self.answer = Answer::Going;
        cx.notify();
        let done = |this: &mut Self, reply, _: &mut Window, cx: &mut Context<Self>| {
            this.answer = if this.approval.asking == 0 {
                Answer::Open
            } else {
                Answer::Taken
            };
            this.refusing = false;
            let Reply::Outcome { outcome } = reply else {
                return;
            };
            if outcome.place.is_some() || outcome.ask.is_some() {
                this.answer = Answer::Open;
            }
            if let Some(place) = outcome.place {
                this.go(place, cx);
            }
            if let Some(form) = outcome.ask {
                this.tell_all(News::Fill(form, outcome.text), cx);
            }
        };
        self.ask_or(call, window, cx, done, |this, why, _, cx| {
            (this.answer, this.refusing) = (Answer::Open, false);
            this.notice(why, true, cx);
        });
    }

    fn reveal(&self, focus: FocusHandle) -> impl IntoElement + use<> {
        let (scroll, revealed) = (self.scroll.clone(), self.revealed.clone());
        let look = move |at: gpui::Bounds<gpui::Pixels>, window: &mut Window, _: &mut App| {
            let known = revealed.borrow().as_ref() == Some(&focus);
            if focus.is_focused(window) == known {
                return;
            }
            *revealed.borrow_mut() = (!known).then(|| focus.clone());
            let view = scroll.bounds();
            let by = (view.top() - at.top()).max(px(0.)) + (view.bottom() - at.bottom()).min(px(0.));
            if !known && by != px(0.) {
                let offset = scroll.offset();
                scroll.set_offset(gpui::point(offset.x, offset.y + by));
                window.on_next_frame(|window, _| window.refresh());
            }
        };
        canvas(look, |_, (), _, _| {}).absolute().inset_0()
    }

    fn row(&self, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let text = self.approval.waits();
        div()
            .id("card-hidden")
            .role(gpui::accesskit::Role::Button)
            .aria_label(text)
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .h(px(34.))
            .rounded(px(ROUND))
            .raised(cx)
            .border_color(alpha(t.need, 0.45))
            .cursor_pointer()
            .focus_visible(move |s| s.border_color(t.info))
            .on_click(cx.listener(|this, _, _, cx| this.hide(false, cx)))
            .child(icon(Icon::Ask, 15., t.need))
            .child(div().flex_1().min_w_0().truncate().child(text))
            .child(icon(Icon::Up, 13., t.muted))
    }

    fn pick(&self, query: &Query, at: usize, pick: &Pick, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let on = query.picked(&self.given, &pick.id);
        let (asked, id) = (query.clone(), pick.id.clone());
        let mark = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(16.))
            .mt(px(2.))
            .rounded(px(if query.several { 4. } else { 8. }))
            .border_1()
            .border_color(if on { t.primary } else { t.input })
            .when(on, |s| s.bg(t.primary).child(icon(Icon::Check, 11., t.on_primary)));
        let words = div()
            .flex_1()
            .min_w_0()
            .child(div().font_weight(FontWeight::MEDIUM).child(pick.name.clone()))
            .when(!pick.about.is_empty(), |s| {
                s.child(div().text_size(px(12.)).text_color(t.muted).child(pick.about.clone()))
            });
        let role = if query.several {
            gpui::accesskit::Role::CheckBox
        } else {
            gpui::accesskit::Role::RadioButton
        };
        div()
            .id((SharedString::from(query.key.clone()), at))
            .role(role)
            .aria_label(pick.name.clone())
            .aria_description(format!("{} {}", pick.about, query.text).trim().to_owned())
            .aria_toggled(if on {
                gpui::accesskit::Toggled::True
            } else {
                gpui::accesskit::Toggled::False
            })
            .tab_index(0)
            .when_some(self.stops.get(&(query.key.clone(), at)), |s, stop| {
                s.track_focus(stop).relative().child(self.reveal(stop.clone()))
            })
            .flex()
            .gap(px(9.))
            .px(px(8.))
            .py(px(6.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover))
            .focus_visible(move |s| s.bg(t.active))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.answer == Answer::Open {
                    this.given = asked.tap(&this.given, &id);
                    cx.notify();
                }
            }))
            .child(mark)
            .child(words)
    }

    fn query(&self, questions: &Questions, query: &Query, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let note = Some(questions.note(query)).filter(|n| !n.is_empty());
        let field = query.words().and_then(|key| self.fields.iter().find(|(k, _)| k == key));
        let picks = query.picks.iter().enumerate();
        div()
            .id(SharedString::from(format!("query-{}", query.key)))
            .role(gpui::accesskit::Role::Group)
            .aria_label(query.text.clone())
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(query.text.clone())
            .children(note.map(|note| div().text_size(px(12.)).text_color(t.muted).child(note)))
            .children(picks.map(|(at, pick)| self.pick(query, at, pick, cx)))
            .children(field.map(|(_, field)| {
                let stop = field.read(cx).focus_handle(cx);
                boxed(field, cx).mt(px(4.)).relative().child(self.reveal(stop))
            }))
    }

    fn questions(&self, questions: &Questions, window: &Window, cx: &Context<Self>) -> Div {
        let ready = self.answer == Answer::Open && questions.ready(&self.given);
        let intro = Some(questions.intro.clone()).filter(|i| !i.is_empty());
        let body = div()
            .id("question-body")
            .flex()
            .flex_col()
            .gap(px(14.))
            .max_h(window.viewport_size().height * 0.45)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(intro.map(|intro| div().child(intro)))
            .children(questions.all.iter().map(|query| self.query(questions, query, cx)));
        let foot = if self.refusing {
            self.sure(cx)
        } else {
            self.foot(ready, cx)
        };
        div().flex().flex_col().gap(px(12.)).child(body).child(foot)
    }

    fn foot(&self, ready: bool, cx: &Context<Self>) -> Div {
        let send = button("question-send", CARD.send, Kind::Primary, cx).flex_1();
        let send = if ready {
            send.on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
        } else {
            let why = "Off until every question that needs it has an answer";
            let send = send.opacity(0.5).tab_stop(false).role(gpui::accesskit::Role::Label);
            send.when(self.answer == Answer::Open, |s| s.aria_description(why))
        };
        let refuse = icon_button("question-refuse", Icon::Close, CARD.refuse, cx)
            .track_focus(&self.turn)
            .on_click(cx.listener(|this, _, window, cx| this.refuse(true, window, cx)));
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(Self::hider(CARD.hide, cx))
            .child(send)
            .child(refuse)
    }

    fn sure(&self, cx: &Context<Self>) -> Div {
        let back = button("refuse-back", CARD.back, Kind::Outline, cx)
            .track_focus(&self.turn)
            .on_click(cx.listener(|this, _, window, cx| this.refuse(false, window, cx)));
        let refuse = button("refuse-sure", CARD.refuse, Kind::Danger, cx)
            .on_click(cx.listener(|this, _, window, cx| this.answer("decline".into(), window, cx)));
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().font_weight(FontWeight::MEDIUM).child(CARD.sure))
            .child(back)
            .child(refuse)
    }

    fn hider(name: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        icon_button("card-hide", Icon::Down, name, cx).on_click(cx.listener(|this, _, _, cx| this.hide(true, cx)))
    }

    fn choices(&self, cx: &Context<Self>) -> Div {
        let (options, long) = self.approval.answers();
        let only = !options.iter().any(|o| o.kind == "allow_once");
        let choices = options.into_iter().enumerate().map(|(i, option)| {
            let kind = match option.kind.as_str() {
                k if k.starts_with("reject") => Kind::Danger,
                "allow_once" => Kind::Primary,
                _ if only => Kind::Primary,
                _ => Kind::Outline,
            };
            button(("choice", i), option.name, kind, cx)
                .when(self.approval.refuses(&option.id), |s| s.track_focus(&self.turn))
                .when(long, |s| s.h_auto().py(px(6.)).whitespace_normal())
                .on_click(cx.listener(move |this, _, window, cx| {
                    if this.approval.refuses(&option.id) {
                        this.refuse(true, window, cx);
                    } else {
                        this.answer(option.id.clone(), window, cx);
                    }
                }))
        });
        div()
            .flex()
            .gap(px(8.))
            .map(|s| {
                if long {
                    s.flex_col()
                } else {
                    s.flex_wrap().justify_end()
                }
            })
            .children(choices)
    }

    fn permission(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let heading = div()
            .flex_1()
            .min_w_0()
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.approval.heading().to_owned());
        let detail = div()
            .id("approval-detail")
            .max_h(px(180.))
            .overflow_y_scroll()
            .px(px(10.))
            .py(px(8.))
            .rounded(px(8.))
            .bg(t.code)
            .font_family(MONO)
            .text_size(px(12.))
            .child(self.approval.detail.clone());
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(icon(Icon::Lock, 15., t.need))
                    .child(heading)
                    .child(Self::hider(CARD.hide_request, cx)),
            )
            .when(!self.approval.detail.is_empty(), |s| s.child(detail))
            .child(if self.refusing { self.sure(cx) } else { self.choices(cx) })
    }
}

impl Render for Card {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let card = if self.hidden {
            div().child(self.row(cx))
        } else {
            let inside = match &self.approval.questions {
                Some(questions) => self.questions(questions, window, cx),
                None => self.permission(cx),
            };
            let card = inside.p(px(14.)).rounded(px(ROUND)).raised(cx);
            card.border_color(alpha(Theme::of(cx).need, 0.45))
        };
        card.on_key_down(|event, window, cx| {
            if event.keystroke.key == "tab" {
                if event.keystroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                cx.stop_propagation();
            }
        })
    }
}
