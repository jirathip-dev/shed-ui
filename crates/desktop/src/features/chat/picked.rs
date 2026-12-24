use gpui::prelude::*;
use gpui::{Anchor, AnyElement, Context, Pixels, Point, anchored, deferred, div, point, px};
use shed_ui_kit::{Icon, Kind, Theme, button, icon};

use super::Chat;
use crate::base::here::{News, View};
use crate::base::part::Asks;

/// Text that was selected in the conversation, and where the selection ended.
pub struct Picked {
    text: String,
    at: Point<Pixels>,
}

impl Chat {
    pub(super) fn picked(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let text = shed_ui_kit::selected(cx).filter(|t| !t.trim().is_empty());
        self.picked = text.map(|text| Picked { text, at });
        cx.notify();
    }

    pub(super) fn unpick(&mut self, cx: &mut Context<Self>) {
        if self.picked.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn picked_bar(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let t = Theme::of(cx);
        let picked = self.picked.as_ref()?;
        let act = |id: &'static str, name: &'static str, glyph, news: fn(String) -> News| {
            let text = picked.text.clone();
            button(id, name, Kind::Ghost, cx)
                .child(icon(glyph, 13., t.muted))
                .flex_row_reverse()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.unpick(cx);
                    this.tell_all(news(text.clone()), cx);
                }))
        };
        let bar = div()
            .flex()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(10.))
            .border_1()
            .border_color(t.border)
            .bg(t.popover)
            .shadow_md()
            .occlude()
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .child(act("cite", "Cite", Icon::Chat, News::Quote))
            .child(act("cite-aside", "Ask in side chat", Icon::Panel, News::Aside));
        let above = picked.at - point(px(0.), px(12.));
        let floating = anchored()
            .anchor(Anchor::BottomCenter)
            .position(above)
            .snap_to_window_with_margin(px(8.))
            .child(bar);
        Some(deferred(floating).with_priority(1).into_any_element())
    }

    pub(super) fn beside(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let t = Theme::of(cx);
        let here = self.here.read(cx);
        let open = &here.open.as_ref()?.thread;
        let parent = open.parent.clone()?;
        let what = if open.task { "Works for" } else { "Side chat of" };
        let title = here.snap.threads.iter().find(|x| x.id == parent)?.title.clone();
        let bar = div()
            .id("beside")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .mx(px(24.))
            .py(px(4.))
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(t.muted)
            .hover(move |s| s.text_color(t.fg))
            .child(icon(Icon::Back, 13., t.faint))
            .child(div().min_w_0().truncate().child(format!("{what} {title}")))
            .on_click(cx.listener(move |this, _, _, cx| this.show(View::Thread(parent.clone()), cx)));
        Some(bar.into_any_element())
    }
}
