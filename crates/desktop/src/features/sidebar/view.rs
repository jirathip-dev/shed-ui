use gpui::prelude::*;
use gpui::{Context, FontWeight, MouseButton, div, px};
use shed_ui_kit::{Icon, Theme, icon_button, logo};

use super::Sidebar;
use crate::base::part::Asks;

impl Sidebar {
    pub(super) fn body(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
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
            .on_key_down(|event, window, cx| {
                if event.keystroke.key == "tab" {
                    if event.keystroke.modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                    cx.stop_propagation();
                }
            })
            .child(Self::brand(cx))
            .children(self.stations(cx))
            .child(self.top(cx))
            .children(self.only_there(cx))
            .children(self.only(cx))
            .child(self.list(cx))
            .children(self.picked_bar(cx))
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
