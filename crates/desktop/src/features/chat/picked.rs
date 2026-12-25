use std::time::Duration;

use gpui::prelude::*;
use gpui::{Anchor, AnyElement, Context, ElementId, ListOffset, Pixels, Point, anchored, deferred, div, point, px};
use shed_ui_core::timeline::Row;
use shed_ui_kit::{Icon, Kind, Theme, button, icon, pointed};

use super::Chat;
use crate::base::here::{News, View};
use crate::base::part::Asks;
use crate::base::text::answer;

const DRAWN: Duration = Duration::from_millis(50);

/// Text that was selected in the conversation, and where the selection ended.
pub struct Picked {
    text: String,
    at: Point<Pixels>,
    from: Option<(String, usize)>,
}

impl Chat {
    pub(super) fn picked(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let text = shed_ui_kit::selected(cx).filter(|t| !t.trim().is_empty());
        let from = match shed_ui_kit::selected_from(cx) {
            Some((ElementId::Name(name), place)) if answer(&name).is_some() => Some((name.to_string(), place)),
            _ => None,
        };
        self.picked = text.map(|text| Picked { text, at, from });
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
            .child(act("cite-aside", "Ask in side chat", Icon::Panel, News::Aside))
            .children(picked.from.clone().map(|(name, place)| {
                button("read-from", "Read from here", Kind::Ghost, cx)
                    .child(icon(Icon::Speaker, 13., t.muted))
                    .flex_row_reverse()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.unpick(cx);
                        this.tell_all(News::ReadFrom(name.clone(), place), cx);
                    }))
            }));
        let above = picked.at - point(px(0.), px(12.));
        let floating = anchored()
            .anchor(Anchor::BottomCenter)
            .position(above)
            .snap_to_window_with_margin(px(8.))
            .child(bar);
        Some(deferred(floating).with_priority(1).into_any_element())
    }

    pub(super) fn go_along(item: u64, cx: &Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DRAWN).await;
            this.update(cx, |this, cx| this.reveal_word(item, cx)).ok();
        })
        .detach();
    }

    fn reveal_word(&self, item: u64, cx: &mut Context<Self>) {
        let row = |row: &Row| matches!(row, Row::Assistant { id, .. } if *id == item);
        let Some(row) = self.rows.iter().position(row) else {
            return;
        };
        let view = self.list.viewport_bounds();
        let in_view = self.list.bounds_for_item(row).is_some_and(|b| b.intersects(&view));
        match pointed(self.window, cx) {
            Some(Some(word)) if word.top() < view.top() || word.bottom() > view.bottom() => {
                let third = view.top() + view.size.height / 3.;
                self.list.pause_following_tail();
                self.list.scroll_by(word.top() - third);
            }
            Some(None) if !in_view => self.list.scroll_to(ListOffset {
                item_ix: row,
                offset_in_item: px(0.),
            }),
            _ => return,
        }
        cx.notify();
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
