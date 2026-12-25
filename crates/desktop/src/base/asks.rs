use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, div, px};
use shed_ui_core::{Approval, Reply, ThreadCall};
use shed_ui_kit::{Icon, Kind, MONO, Theme, alpha, button, icon};

use crate::base::here::News;
use crate::base::part::Asks;

fn choices<T: Asks>(thread: &str, approval: &Approval, cx: &Context<T>) -> Div {
    let (options, long) = approval.answers();
    let only = !options.iter().any(|o| o.kind == "allow_once");
    let choices = options.into_iter().enumerate().map(|(i, option)| {
        let kind = match option.kind.as_str() {
            k if k.starts_with("reject") => Kind::Danger,
            "allow_once" => Kind::Primary,
            _ if only => Kind::Primary,
            _ => Kind::Outline,
        };
        let answer = ThreadCall::Answer {
            thread: thread.to_owned(),
            approval: approval.id.clone(),
            choice: option.id,
        };
        button(("choice", i), option.name, kind, cx)
            .when(long, |s| s.h_auto().py(px(6.)).whitespace_normal())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.ask(answer.clone(), window, cx, |this, reply, _, cx| {
                    let Reply::Outcome { outcome } = reply else { return };
                    if let Some(place) = outcome.place {
                        this.go(place, cx);
                    }
                    if let Some(form) = outcome.ask {
                        this.tell_all(News::Fill(form, outcome.text), cx);
                    }
                });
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

/// The card that asks whether an agent may do something.
pub fn approval<T: Asks>(thread: &str, approval: &Approval, cx: &Context<T>) -> Div {
    let t = Theme::of(cx);
    let choices = choices(thread, approval, cx);
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(14.))
        .rounded(px(14.))
        .border_1()
        .border_color(alpha(t.warn, 0.45))
        .bg(t.card)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon(Icon::Lock, 15., t.warn))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(approval.heading().to_owned()),
                ),
        )
        .when(!approval.detail.is_empty(), |s| {
            s.child(
                div()
                    .id("approval-detail")
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(t.code)
                    .font_family(MONO)
                    .text_size(px(12.))
                    .child(approval.detail.clone()),
            )
        })
        .child(choices)
}
