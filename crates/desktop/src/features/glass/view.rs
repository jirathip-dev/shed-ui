use gpui::prelude::*;
use gpui::{
    AnyElement, Context, ImageSource, MouseButton, MouseDownEvent, MouseUpEvent, ObjectFit, RenderImage, canvas, div,
    img, px,
};
use shed_ui_core::{Glass, Touch};
use shed_ui_kit::{Icon, Kind, Theme, alpha, button, icon, icon_button};

use super::{Glasses, ID};
use crate::base::here::Wish;
use crate::base::part::Asks;

fn face(name: &str) -> (Icon, String) {
    let icon = match name {
        "back" => Icon::Back,
        "reload" => Icon::Refresh,
        "home" => Icon::Home,
        "recents" => Icon::Window,
        "power" => Icon::Power,
        "turn left" => Icon::Undo,
        "turn right" => Icon::Redo,
        "upright" => Icon::Phone,
        _ => Icon::Target,
    };
    let mut letters = name.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string());
    (icon, first.unwrap_or_default() + letters.as_str())
}

impl Glasses {
    pub(super) fn banner(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let name = self.here.read(cx).open.as_ref()?.thread.glass.clone()?;
        if self.watched(cx) {
            return None;
        }
        let t = Theme::of(cx);
        let show = button("glass-show", "Watch", Kind::Outline, cx)
            .on_click(cx.listener(|this, _, _, cx| this.wish(Wish::Panel(ID), cx)));
        let row = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(12.))
            .pr(px(6.))
            .py(px(5.))
            .rounded(px(10.))
            .bg(alpha(t.primary, 0.09))
            .child(icon(Icon::Eye, 15., t.primary))
            .child(div().child("Live"))
            .child(div().flex_1().truncate().text_color(t.muted).child(name))
            .child(show);
        Some(row.into_any_element())
    }

    pub(super) fn pane(&self, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let Some(glass) = self.all.iter().find(|g| self.at.as_ref() == Some(&g.id)) else {
            let words = "Nothing is open. Open a device, or have an agent open one. A page an agent opens while no app \
                         shows it appears here too.";
            let open = button("glass-open", "Open a device", Kind::Outline, cx)
                .on_click(cx.listener(|this, _, _, cx| this.devices(cx)));
            let all = div().flex().flex_col().items_start().gap(px(12.)).p(px(16.));
            return all.text_color(t.muted).child(words).child(open).into_any_element();
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(self.bar(glass, cx))
            .child(self.screen(cx))
            .into_any_element()
    }

    fn bar(&self, glass: &Glass, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let others = self.all.iter().filter(|g| self.all.len() > 1 && g.id != glass.id);
        let others = others.map(|g| {
            let id = g.id.clone();
            button(g.id.clone(), g.name.clone(), Kind::Ghost, cx)
                .on_click(cx.listener(move |this, _, window, cx| this.pick(id.clone(), window, cx)))
        });
        let buttons = glass.buttons.iter().map(|name| {
            let (glyph, words) = face(name);
            let key = name.clone();
            icon_button(name.clone(), glyph, words, cx).on_click(
                cx.listener(move |this, _, window, cx| this.touch(Touch::Press { key: key.clone() }, window, cx)),
            )
        });
        let set = glass.place.clone().map(|place| {
            icon_button("glass-set", Icon::Gear, "Settings of the device", cx)
                .on_click(cx.listener(move |this, _, _, cx| this.go(place.clone(), cx)))
        });
        let id = glass.id.clone();
        let shut = icon_button("glass-shut", Icon::Close, "Close", cx)
            .on_click(cx.listener(move |this, _, window, cx| this.shut(id.clone(), window, cx)));
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(8.))
            .py(px(6.))
            .border_b_1()
            .border_color(t.border)
            .children(buttons)
            .child(div().flex_1().truncate().text_color(t.muted).child(glass.about.clone()))
            .children(others)
            .children(set)
            .child(shut)
    }

    fn screen(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let picture = self.picture.clone().map(|p| self.touched(p, cx));
        div()
            .id("glass-screen")
            .track_focus(&self.focus)
            .flex()
            .flex_1()
            .min_h_0()
            .justify_center()
            .p(px(10.))
            .bg(t.hover)
            .on_key_down(cx.listener(Self::key))
            .children(picture)
    }

    fn touched(&self, picture: std::sync::Arc<RenderImage>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let area = self.area.clone();
        let measure = canvas(move |bounds, _, _| area.set(bounds), |_, (), _, _| ());
        div()
            .id("glass-picture")
            .relative()
            .size_full()
            .on_scroll(cx.listener(|this, event, window, cx| this.wheel(event, window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.held = Some(this.spot(event.position));
                    let focus = this.focus.clone();
                    window.focus(&focus, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| this.lift(event.position, window, cx)),
            )
            .child(
                img(ImageSource::Render(picture))
                    .object_fit(ObjectFit::Contain)
                    .size_full(),
            )
            .child(measure.absolute().inset_0())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_says_its_name() {
        assert_eq!(face("back").1, "Back");
        assert_eq!(face("rotate").1, "Rotate");
        assert_eq!(face("").1, "");
    }
}
