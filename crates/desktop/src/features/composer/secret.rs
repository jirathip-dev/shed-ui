use gpui::prelude::*;
use gpui::{Context, Div, Window, div, px};
use shed_ui_core::{Reply, WriteCall, keys};
use shed_ui_kit::{Icon, Kind, Theme, button, icon};

use super::Composer;
use crate::base::part::Asks;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Secret {
    #[default]
    None,
    Seen,
    Left,
}

impl Composer {
    pub(super) fn check_secret(&mut self, cx: &mut Context<Self>) {
        let holds = !keys::within(self.field.read(cx).text()).is_empty();
        let next = match (holds, self.secret) {
            (false, _) => Secret::None,
            (true, Secret::Left) => Secret::Left,
            (true, _) => Secret::Seen,
        };
        if next != self.secret {
            self.secret = next;
            cx.notify();
        }
    }

    fn hide_secret(&self, window: &Window, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().to_owned();
        let thread = self.thread_id(cx);
        let call = WriteCall::Hide {
            thread,
            text: text.clone(),
        };
        self.ask(call, window, cx, move |this, reply, window, cx| {
            if let Reply::Text { text: hidden } = reply
                && this.field.read(cx).text() == text
            {
                this.field.update(cx, |c, cx| c.set(hidden, cx));
                this.check_secret(cx);
                this.focus(window, cx);
            }
        });
    }

    pub(super) fn secret_bar(&self, cx: &Context<Self>) -> Option<Div> {
        let t = Theme::of(cx);
        let about = "This looks like a key. The conversation would keep it.";
        (self.secret == Secret::Seen).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(6.))
                .rounded(px(12.))
                .border_1()
                .border_color(t.border)
                .bg(t.card)
                .text_color(t.muted)
                .child(icon(Icon::Lock, 14., t.warn))
                .child(div().flex_1().min_w_0().child(about))
                .child(
                    button("leave-key", "Leave it", Kind::Ghost, cx).on_click(cx.listener(|this, _, _, cx| {
                        this.secret = Secret::Left;
                        cx.notify();
                    })),
                )
                .child(
                    button("hide-key", "Put it in a private file", Kind::Outline, cx)
                        .on_click(cx.listener(|this, _, window, cx| this.hide_secret(window, cx))),
                )
        })
    }
}
