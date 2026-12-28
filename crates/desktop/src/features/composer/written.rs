use gpui::{App, Context, Window};
use shed_ui_core::{Reply, WriteCall};

use super::{Composer, HINT};
use crate::base::here::View;
use crate::base::part::Asks;

impl Composer {
    pub(super) fn next(&self, cx: &App) -> Option<String> {
        let open = self.here.read(cx).open.as_ref()?;
        let waits = !open.thread.status.busy() && self.field.read(cx).text().is_empty();
        open.thread.next.clone().filter(|_| waits)
    }

    pub(super) fn show_next(&self, cx: &mut Context<Self>) {
        let next = self.here.read(cx).open.as_ref().and_then(|o| o.thread.next.clone());
        let hint = if matches!(self.here.read(cx).view(), View::Thread(_)) {
            "Message"
        } else {
            HINT
        };
        self.field.update(cx, |c, cx| {
            c.offering = next.is_some();
            c.set_placeholder(next.map_or_else(|| hint.to_owned(), |next| format!("{next}  ⇥")));
            cx.notify();
        });
    }

    pub(super) fn take_next(&self, cx: &mut Context<Self>) {
        if let Some(next) = self.next(cx) {
            self.field.update(cx, |c, cx| c.set(next, cx));
        }
    }

    pub(super) fn drop_next(&self, window: &Window, cx: &Context<Self>) {
        if let Some(thread) = self.thread_id(cx) {
            self.tell(WriteCall::Dismiss { thread }, window, cx);
        }
    }

    pub(super) fn keep_heard(&self, cx: &mut Context<Self>) -> Option<(String, String)> {
        let heard = self.here.update(cx, |here, _| here.heard.take());
        let heard = heard.filter(|h| !h.is_empty())?;
        let front = self.field.update(cx, |c, cx| {
            let at = c.cursor();
            let blank = |c: Option<char>| c.is_none_or(char::is_whitespace);
            let (front, back) = c.text().split_at_checked(at).unwrap_or((c.text(), ""));
            let before = if blank(front.chars().next_back()) { "" } else { " " };
            let after = if blank(back.chars().next()) { "" } else { " " };
            let front = front.to_owned();
            c.replace(at..at, &format!("{before}{heard}{after}"), cx);
            front
        });
        Some((front, heard))
    }

    pub(super) fn tidy(&self, before: String, heard: String, window: &Window, cx: &Context<Self>) {
        let (at, key) = (before.len(), self.held.clone());
        let text = heard.clone();
        self.ask(
            WriteCall::Tidy { text, before },
            window,
            cx,
            move |this, reply, _, cx| {
                let Reply::Text { text } = reply else { return };
                if text == heard || this.held != key {
                    return;
                }
                this.field.update(cx, |c, cx| {
                    let found = c.text().get(at..).and_then(|rest| rest.find(&heard));
                    if let Some(from) = found.map(|n| at + n) {
                        c.replace(from..from + heard.len(), &text, cx);
                    }
                });
            },
        );
    }
}
