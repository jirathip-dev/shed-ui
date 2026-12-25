use gpui::prelude::*;
use gpui::{Context, Entity, Focusable as _, Subscription, Window, div, px};
use shed_ui_core::ThreadCall;
use shed_ui_kit::{Field, FieldEvent, Kind, Theme, button};

use crate::base::here::{Here, Wish};
use crate::base::look::{boxed, cancel, feet, field, titled};
use crate::base::part::{Asks, cover};

/// Saying until when threads are snoozed.
pub struct Nap {
    here: Entity<Here>,
    threads: Vec<String>,
    when: Entity<Field>,
    _held: Subscription,
}

impl Asks for Nap {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Nap {
    pub(crate) fn cover(here: &Entity<Here>, threads: Vec<String>, window: &Window, cx: &mut gpui::App) {
        let when = field("tomorrow 9:00", "", false, cx);
        let focus = when.focus_handle(cx);
        let view = cx.new(|cx| Self {
            here: here.clone(),
            threads,
            _held: cx.subscribe_in(&when, window, |this: &mut Self, _, event, window, cx| match event {
                FieldEvent::Submit => this.typed(window, cx),
                FieldEvent::Escape => this.wish(Wish::Dismiss, cx),
                _ => {}
            }),
            when,
        });
        cover(here, 420., &view, Some(focus), cx);
    }

    fn typed(&self, window: &Window, cx: &mut Context<Self>) {
        let when = self.when.read(cx).text().trim().to_owned();
        if !when.is_empty() {
            self.snooze(&when, window, cx);
        }
    }

    fn snooze(&self, when: &str, window: &Window, cx: &mut Context<Self>) {
        for thread in &self.threads {
            let (thread, when) = (thread.clone(), when.to_owned());
            self.tell(ThreadCall::SnoozeTill { thread, when }, window, cx);
        }
        self.wish(Wish::Dismiss, cx);
    }
}

impl Render for Nap {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let hint = div()
            .px(px(18.))
            .pb(px(8.))
            .text_color(t.muted)
            .child("Such as 3 hours, 17:30, friday or 2030-01-31 14:00. It also wakes when it needs you.");
        titled("Snooze until", &self.here, cx)
            .child(hint)
            .child(div().px(px(18.)).child(boxed(&self.when, cx)))
            .child(
                feet()
                    .child(cancel(&self.here, cx))
                    .child(
                        button("nap-long", "Until I wake it", Kind::Ghost, cx)
                            .on_click(cx.listener(|this, _, window, cx| this.snooze("", window, cx))),
                    )
                    .child(
                        button("nap-ok", "Snooze", Kind::Primary, cx)
                            .on_click(cx.listener(|this, _, window, cx| this.typed(window, cx))),
                    ),
            )
    }
}
