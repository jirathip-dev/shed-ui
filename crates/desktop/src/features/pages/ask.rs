use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable as _, FontWeight, KeyDownEvent, Subscription, Window,
    div, px,
};
use shed_ui_core::page::{Arg, Input, InputKind, toggled};
use shed_ui_core::{Action, Tone};
use shed_ui_kit::{Field, FieldEvent, Icon, Kind, Theme, button, icon, item, segment, switch};

use super::Pages;
use crate::base::here::{Here, Wish};
use crate::base::look::{boxed, cancel, feet, spoken, titled};
use crate::base::part::{Asks, cover};
use crate::base::text::plain;

/// An action's question and form, while a person fills it in.
pub struct Ask {
    here: Entity<Here>,
    pages: Entity<Pages>,
    action: Action,
    fills: Vec<Fill>,
    note: Option<String>,
    trouble: Option<String>,
    focus: FocusHandle,
    _held: Vec<Subscription>,
}

enum Fill {
    Text(Entity<Field>),
    Choice(String),
    Many(String),
    Switch(bool),
}

impl Asks for Ask {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Ask {
    pub(super) fn cover(
        here: &Entity<Here>,
        pages: Entity<Pages>,
        action: Action,
        note: Option<String>,
        window: &Window,
        cx: &mut App,
    ) {
        let mut first = None;
        let view =
            cx.new(|cx| {
                let mut held = Vec::new();
                let mut fills = Vec::new();
                for input in &action.inputs {
                    fills.push(match input.kind {
                        InputKind::Switch => Fill::Switch(input.value == "true"),
                        InputKind::Choice => Fill::Choice(input.value.clone()),
                        InputKind::Many => Fill::Many(input.value.clone()),
                        InputKind::Line | InputKind::Text | InputKind::Secret => {
                            let field = cx.new(|cx| {
                                let field = Field::new(input.hint.clone(), cx);
                                let mut field = if input.kind == InputKind::Text {
                                    field.many(px(180.))
                                } else {
                                    field
                                };
                                field.secret = input.kind == InputKind::Secret;
                                field.set(input.value.clone(), cx);
                                field
                            });
                            held.push(
                                cx.subscribe_in(&field, window, |this: &mut Self, _, event, window, cx| match event {
                                    FieldEvent::Submit => this.submit(window, cx),
                                    FieldEvent::Escape => this.wish(Wish::Dismiss, cx),
                                    _ => {}
                                }),
                            );
                            first.get_or_insert_with(|| field.focus_handle(cx));
                            Fill::Text(field)
                        }
                    });
                }
                Self {
                    here: here.clone(),
                    pages,
                    action,
                    fills,
                    note,
                    trouble: None,
                    focus: cx.focus_handle(),
                    _held: held,
                }
            });
        let focus = first.unwrap_or_else(|| view.read(cx).focus.clone());
        cover(here, 500., &view, Some(focus), cx);
    }

    pub(super) fn fail(&mut self, why: String, cx: &mut Context<Self>) {
        self.trouble = Some(why);
        cx.notify();
    }

    fn submit(&self, window: &Window, cx: &mut Context<Self>) {
        let (act, args, from) = (self.action.act.clone(), self.answers(cx), cx.weak_entity());
        self.pages
            .update(cx, |pages, cx| pages.send(act, args, Some(from), window, cx));
    }

    fn answers(&self, cx: &gpui::App) -> Vec<Arg> {
        let filled = self.action.inputs.iter().zip(&self.fills).map(|(input, fill)| Arg {
            key: input.key.clone(),
            value: match fill {
                Fill::Text(field) => field.read(cx).text().to_owned(),
                Fill::Choice(id) | Fill::Many(id) => id.clone(),
                Fill::Switch(on) => on.to_string(),
            },
        });
        self.action.args.iter().cloned().chain(filled).collect()
    }

    fn set_fill(&mut self, at: usize, fill: Fill, cx: &mut Context<Self>) {
        if let Some(slot) = self.fills.get_mut(at) {
            *slot = fill;
        }
        cx.notify();
    }

    fn choice_view(at: usize, input: &Input, now: &str, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let letters: usize = input.options.iter().map(|o| o.name.chars().count() + 4).sum();
        let small = input.options.len() <= 5 && letters <= 56;
        let pick = |id: String| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                this.set_fill(at, Fill::Choice(id.clone()), cx);
            })
        };
        if small {
            let options = input.options.iter().enumerate().map(|(i, o)| {
                segment(("option", at * 100 + i), o.name.clone(), o.id == now, cx).on_click(pick(o.id.clone()))
            });
            return div()
                .flex()
                .flex_wrap()
                .gap(px(2.))
                .children(options)
                .into_any_element();
        }
        let options = input.options.iter().enumerate().map(|(i, o)| {
            let on = o.id == now;
            item(("option", at * 100 + i), None, o.name.clone(), on, cx)
                .when(on, |s| s.child(icon(Icon::Check, 13., t.primary)))
                .on_click(pick(o.id.clone()))
        });
        div()
            .id(("options", at))
            .flex()
            .flex_col()
            .max_h(px(180.))
            .overflow_y_scroll()
            .p(px(4.))
            .rounded(px(8.))
            .border_1()
            .border_color(t.input)
            .children(options)
            .into_any_element()
    }

    fn many_view(at: usize, input: &Input, now: &str, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let options = input.options.iter().enumerate().map(|(i, o)| {
            let on = now.split(',').any(|v| v == o.id);
            let next = toggled(now, &o.id);
            item(("option", at * 100 + i), None, o.name.clone(), on, cx)
                .when(on, |s| s.child(icon(Icon::Check, 13., t.primary)))
                .on_click(cx.listener(move |this, _, _, cx| this.set_fill(at, Fill::Many(next.clone()), cx)))
        });
        div()
            .flex()
            .flex_col()
            .p(px(4.))
            .rounded(px(8.))
            .border_1()
            .border_color(t.input)
            .children(options)
    }

    fn fill_view(&self, at: usize, input: &Input, fill: &Fill, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let hint = Some(input.hint.clone()).filter(|h| !h.is_empty());
        let label = div().font_weight(FontWeight::MEDIUM).child(input.label.clone());
        match fill {
            Fill::Switch(on) => {
                let on = *on;
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(label)
                            .children(hint.map(|h| div().text_size(px(12.)).text_color(t.muted).child(h))),
                    )
                    .child(
                        switch(("fill", at), input.label.clone(), on, cx)
                            .on_click(cx.listener(move |this, _, _, cx| this.set_fill(at, Fill::Switch(!on), cx))),
                    )
            }
            Fill::Text(field) => {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(label)
                    .child(if input.kind == InputKind::Text {
                        spoken(field, &self.here, cx).min_h(px(84.))
                    } else {
                        boxed(field, cx)
                    })
            }
            Fill::Choice(now) | Fill::Many(now) => div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .child(label)
                .child(if input.kind == InputKind::Many {
                    Self::many_view(at, input, now, cx).into_any_element()
                } else {
                    Self::choice_view(at, input, now, cx)
                })
                .children(hint.map(|h| div().text_size(px(12.)).text_color(t.muted).child(h))),
        }
    }
}

impl Render for Ask {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let busy = self.pages.read(cx).busy;
        let kind = if self.action.tone == Tone::Bad {
            Kind::Danger
        } else {
            Kind::Primary
        };
        let fills = self.action.inputs.iter().zip(&self.fills).enumerate();
        let filled = self.answers(cx);
        let fills: Vec<Div> = fills
            .filter(|(_, (input, _))| input.asked(&filled))
            .map(|(i, (input, fill))| self.fill_view(i, input, fill, cx))
            .collect();
        let body = div()
            .id("ask")
            .flex()
            .flex_col()
            .flex_shrink(1.)
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(14.))
            .px(px(18.))
            .children(self.note.clone().map(|n| div().child(plain("ask-note", n))))
            .children(self.action.confirm.clone().map(|q| div().text_color(t.muted).child(q)))
            .children(fills)
            .children(self.trouble.clone().map(|why| div().text_color(t.bad).child(why)));
        let ready = self.action.inputs.is_empty() && self.action.tone != Tone::Bad;
        let pressed = cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            if ready && event.keystroke.key == "enter" && !event.is_held && this.focus.is_focused(window) {
                cx.stop_propagation();
                this.submit(window, cx);
            }
        });
        let whole = titled(self.action.name.clone(), &self.here, cx)
            .track_focus(&self.focus)
            .on_key_down(pressed);
        whole.child(body).child(
            feet().child(cancel(&self.here, cx)).child(
                button(
                    "ask-ok",
                    if busy {
                        "Working…".to_owned()
                    } else {
                        self.action.name.clone()
                    },
                    kind,
                    cx,
                )
                .when(busy, |s| s.opacity(0.5))
                .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            ),
        )
    }
}
