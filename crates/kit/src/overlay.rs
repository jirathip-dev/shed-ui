use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Anchor, Animation, AnimationExt as _, AnyElement, App, Div, ElementId, FontWeight, SharedString, Stateful, Window,
    anchored, deferred, div, ease_out_quint, px,
};

use crate::icon::{Icon, icon};
use crate::theme::{Relief, Theme, alpha};

/// Where a [`popover`] opens from its trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    BelowLeft,
    BelowRight,
    AboveLeft,
    AboveRight,
}

fn appear(id: impl Into<ElementId>, body: Div, cx: &App) -> AnyElement {
    if cx.reduce_motion() {
        return body.into_any_element();
    }
    let motion = Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint());
    body.with_animation(id, motion, |body, at| body.opacity(at).mt(px(4. * (1. - at))))
        .into_any_element()
}

const EDGE: f32 = 8.;
const APART: f32 = 6.;

type Close = Box<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
struct Popover {
    id: ElementId,
    side: Side,
    body: Div,
    close: Close,
}

impl RenderOnce for Popover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (anchor, spot) = match self.side {
            Side::BelowLeft => (Anchor::TopLeft, div().top_full().left_0()),
            Side::BelowRight => (Anchor::TopRight, div().top_full().right_0()),
            Side::AboveLeft => (Anchor::BottomLeft, div().top_0().left_0()),
            Side::AboveRight => (Anchor::BottomRight, div().top_0().right_0()),
        };
        let close = self.close;
        let room = window.viewport_size().height - px((EDGE + APART) * 2.);
        let body = self
            .body
            .occlude()
            .on_mouse_down_out(move |_, window, cx| close(window, cx));
        let body = body.id("popover").max_h(room).overflow_y_scroll();
        #[cfg(test)]
        let body = body.debug_selector(|| "popover".into());
        let body = div().child(body);
        let floating = anchored()
            .anchor(anchor)
            .snap_to_window_with_margin(px(EDGE))
            .child(div().py(px(APART)).child(appear(self.id, body, cx)));
        spot.absolute().child(deferred(floating).with_priority(2))
    }
}

/// Float `body` next to its relative parent, never higher than the window; a press anywhere else calls `close`.
pub fn popover(
    id: impl Into<ElementId>,
    side: Side,
    body: Div,
    close: impl Fn(&mut Window, &mut App) + 'static,
    _: &App,
) -> AnyElement {
    let popover = Popover {
        id: id.into(),
        side,
        body,
        close: Box::new(close),
    };
    popover.into_any_element()
}

/// Float `body` to the right of the relative parent it is a child of. The pointer passes through to what is below.
#[must_use]
pub fn beside(body: Div) -> AnyElement {
    let floating = anchored()
        .anchor(Anchor::TopLeft)
        .snap_to_window_with_margin(px(8.))
        .child(div().pl(px(14.)).child(body));
    div()
        .absolute()
        .top_0()
        .left_full()
        .child(deferred(floating).with_priority(2))
        .into_any_element()
}

/// The panel a [`popover`] shows; fill it with [`item`]s.
pub fn menu(width: f32, cx: &App) -> Div {
    let t = Theme::of(cx);
    div()
        .flex()
        .flex_col()
        .w(px(width))
        .p(px(5.))
        .rounded(px(13.))
        .raised(cx)
        .text_color(t.fg)
        .text_size(px(13.))
        .shadow(t.drop(50.))
}

/// A quiet heading inside a [`menu`].
pub fn menu_label(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .px(px(8.))
        .pt(px(6.))
        .pb(px(3.))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(Theme::of(cx).faint)
        .child(text.into())
}

/// One row of a [`menu`]. `on` marks the current choice or the row the keyboard is at.
pub fn item(
    id: impl Into<ElementId>,
    glyph: Option<Icon>,
    label: impl Into<SharedString>,
    on: bool,
    cx: &App,
) -> Stateful<Div> {
    let t = Theme::of(cx);
    let label = Some(label.into()).filter(|l| !l.is_empty());
    div()
        .id(id)
        .role(gpui::accesskit::Role::MenuItem)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .min_h(px(28.))
        .px(px(8.))
        .rounded(px(8.))
        .cursor_pointer()
        .when(on, move |s| s.bg(t.active))
        .hover(move |s| s.bg(t.hover))
        .children(glyph.map(|g| icon(g, 14., t.muted)))
        .children(label.map(|l| div().flex_1().min_w_0().truncate().child(l)))
}

/// A dialog over the whole window; a press outside it calls `close`.
pub fn dialog(
    id: impl Into<ElementId>,
    width: f32,
    body: Div,
    close: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let t = Theme::of(cx);
    let panel = div()
        .flex()
        .flex_col()
        .w(px(width))
        .max_w_full()
        .max_h_full()
        .overflow_hidden()
        .rounded(px(18.))
        .raised(cx)
        .text_color(t.fg)
        .shadow(t.drop(70.))
        .occlude()
        .on_mouse_down_out(move |_, window, cx| close(window, cx))
        .child(body);
    let back = div()
        .absolute()
        .inset_0()
        .flex()
        .justify_center()
        .items_start()
        .pt(px(96.))
        .pb(px(48.))
        .px(px(24.))
        .bg(t.scrim)
        .occlude()
        .child(appear(id, panel, cx));
    deferred(back).with_priority(3).into_any_element()
}

/// A short notice for the window's corner. Add `.on_click` to dismiss it.
pub fn toast(id: impl Into<ElementId>, text: impl Into<SharedString>, bad: bool, cx: &App) -> Stateful<Div> {
    let t = Theme::of(cx);
    let (glyph, color) = if bad { (Icon::Alert, t.bad) } else { (Icon::Check, t.ok) };
    div()
        .id(id)
        .role(gpui::accesskit::Role::Alert)
        .flex()
        .items_start()
        .gap(px(9.))
        .w(px(340.))
        .p(px(12.))
        .rounded(px(13.))
        .raised(cx)
        .when(bad, |s| s.border_color(alpha(t.bad, 0.35)))
        .text_color(t.fg)
        .text_size(px(13.))
        .shadow(t.drop(50.))
        .cursor_pointer()
        .occlude()
        .child(icon(glyph, 16., color))
        .child(div().flex_1().min_w_0().child(text.into()))
}

#[cfg(test)]
mod tests {
    use gpui::{Context, TestAppContext, size};

    use super::*;

    struct Tall(usize);

    impl Render for Tall {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let rows = (0..self.0).map(|i| {
                let row = item(("row", i), None, format!("Row {i}"), false, cx);
                row.debug_selector(move || format!("row-{i}"))
            });
            let body = menu(200., cx).children(rows);
            let trigger = div().relative().size(px(20.));
            let menu = popover("menu", Side::BelowLeft, body, |_, _| (), cx);
            div().size_full().child(trigger.child(menu))
        }
    }

    #[gpui::test]
    fn a_menu_is_never_higher_than_the_window_and_its_end_can_be_reached(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, cx| {
            crate::init(cx);
            cx.set_reduce_motion(true);
            Tall(40)
        });
        cx.simulate_resize(size(px(640.), px(480.)));
        cx.run_until_parked();
        let shown = cx.debug_bounds("popover").unwrap();
        assert!(shown.top() >= px(0.) && shown.bottom() <= px(480.), "{shown:?}");
        assert!(cx.debug_bounds("row-39").unwrap().top() > px(480.));
        cx.simulate_event(gpui::ScrollEvent {
            position: shown.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-5_000.))),
            ..gpui::ScrollEvent::default()
        });
        cx.run_until_parked();
        let last = cx.debug_bounds("row-39").unwrap();
        assert!(last.bottom() <= shown.bottom() && last.top() >= shown.top(), "{last:?}");
    }
}
