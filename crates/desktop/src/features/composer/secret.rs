use gpui::prelude::*;
use gpui::{Context, Div, Window, div, px};
use shed_ui_core::{Reply, WriteCall, keys};
use shed_ui_kit::{Icon, Kind, ROUND, Relief, Theme, button, icon};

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
    pub(super) fn holds_key(&mut self, text: &str) -> bool {
        if self.checked.0 != text {
            self.checked = (text.to_owned(), !keys::within(text).is_empty());
        }
        self.checked.1
    }

    pub(super) fn check_secret(&mut self, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().to_owned();
        let holds = self.holds_key(&text);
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
        let about =
            "This looks like a key. The conversation would keep it. Until it is out, this draft is lost when you quit.";
        (self.secret == Secret::Seen).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(6.))
                .rounded(px(ROUND))
                .raised(cx)
                .text_color(t.muted)
                .child(icon(Icon::Lock, 14., t.need))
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
