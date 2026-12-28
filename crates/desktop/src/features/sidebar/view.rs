use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, MouseButton, div, px};
use shed_ui_kit::{Icon, Theme, icon_button, logo};

use super::Sidebar;
use crate::base::part::Asks;

impl Sidebar {
    pub(super) fn body(&self, above_foot: Vec<AnyElement>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(self.here.read(cx).prefs.sidebar))
            .h_full()
            .bg(t.sidebar)
            .border_r_1()
            .border_color(t.border)
            .child(Self::brand(cx))
            .child(self.top(cx))
            .child(self.label(cx))
            .child(self.list(cx))
            .children(self.picked_bar(cx))
            .children(above_foot)
            .child(self.foot(cx))
    }

    fn brand(cx: &Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("brand")
            .flex()
            .flex_none()
            .items_center()
            .h(px(52.))
            .pl(px(92.))
            .pr(px(10.))
            .gap(px(7.))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            .child(logo(20., cx))
            .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child("shed-ui"))
            .child(
                icon_button("hide-sidebar", Icon::Sidebar, "Hide sidebar (⌘B)", cx)
                    .on_click(cx.listener(|this, _, _, cx| this.set_prefs(|p| p.sidebar_open = false, cx))),
            )
    }
}
