use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Anchor, Animation, AnimationExt as _, AnyElement, App, Div, ElementId, FontWeight, SharedString, Stateful, Window,
    anchored, deferred, div, ease_out_quint, px,
};

use crate::icon::{Icon, icon};
use crate::theme::{Theme, alpha};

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

/// Float `body` next to the relative parent it is a child of; a press anywhere else calls `close`.
pub fn popover(
    id: impl Into<ElementId>,
    side: Side,
    body: Div,
    close: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let (anchor, spot) = match side {
        Side::BelowLeft => (Anchor::TopLeft, div().top_full().left_0()),
        Side::BelowRight => (Anchor::TopRight, div().top_full().right_0()),
        Side::AboveLeft => (Anchor::BottomLeft, div().top_0().left_0()),
        Side::AboveRight => (Anchor::BottomRight, div().top_0().right_0()),
    };
    let body = body.occlude().on_mouse_down_out(move |_, window, cx| close(window, cx));
    let floating = anchored()
        .anchor(anchor)
        .snap_to_window_with_margin(px(8.))
        .child(div().py(px(6.)).child(appear(id, body, cx)));
    spot.absolute()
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
        .p(px(4.))
        .rounded(px(10.))
        .border_1()
        .border_color(t.border)
        .bg(t.popover)
        .text_color(t.fg)
        .text_size(px(13.))
        .shadow_lg()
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
        .rounded(px(6.))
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
        .rounded(px(14.))
        .border_1()
        .border_color(t.border)
        .bg(t.popover)
        .text_color(t.fg)
        .shadow_xl()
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
        .rounded(px(10.))
        .border_1()
        .border_color(if bad { alpha(t.bad, 0.35) } else { t.border })
        .bg(t.popover)
        .text_color(t.fg)
        .text_size(px(13.))
        .shadow_lg()
        .cursor_pointer()
        .occlude()
        .child(icon(glyph, 16., color))
        .child(div().flex_1().min_w_0().child(text.into()))
}
