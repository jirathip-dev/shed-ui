use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, App, Div, ElementId, FontWeight, Hsla, SharedString, Stateful, Window, div, px,
};

use crate::icon::{Icon, icon};
use crate::theme::{Relief, Theme, alpha};

/// How strongly a [`button`] asks to be pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Outline,
    Ghost,
    Danger,
}

/// A button. Add `.on_click`; use `.opacity(0.5)` and no handler for one that is off.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, kind: Kind, cx: &App) -> Stateful<Div> {
    let t = Theme::of(cx);
    let (bg, fg, border) = match kind {
        Kind::Primary => (t.primary, t.on_primary, t.primary),
        Kind::Outline => (t.card, t.fg, t.input),
        Kind::Ghost => (gpui::transparent_black(), t.fg, gpui::transparent_black()),
        Kind::Danger => (alpha(t.bad, 0.10), t.bad, alpha(t.bad, 0.30)),
    };
    let label = label.into();
    let hover = match kind {
        Kind::Primary => alpha(t.primary, 0.88),
        Kind::Danger => alpha(t.bad, 0.18),
        Kind::Outline => t.card.blend(t.active),
        Kind::Ghost => t.hover,
    };
    div()
        .id(id)
        .role(gpui::accesskit::Role::Button)
        .aria_label(label.clone())
        .tab_index(0)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(30.))
        .px(px(12.))
        .rounded(px(9.))
        .border_1()
        .border_color(border)
        .bg(bg)
        .when(kind == Kind::Outline, |s| s.raised(cx).shadow(t.drop(8.)))
        .text_color(fg)
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .active(|s| s.opacity(0.8))
        .focus_visible(move |s| s.border_color(t.info))
        .child(div().min_w_0().child(label))
}

/// A square button that shows only an icon; `name` is its tooltip and its accessible name.
pub fn icon_button(id: impl Into<ElementId>, glyph: Icon, name: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let t = Theme::of(cx);
    let name = name.into();
    div()
        .id(id)
        .role(gpui::accesskit::Role::Button)
        .aria_label(name.clone())
        .tab_index(0)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded(px(8.))
        .cursor_pointer()
        .hover(move |s| s.bg(t.hover))
        .active(move |s| s.bg(t.active))
        .focus_visible(move |s| s.bg(t.active))
        .tooltip(tip(name))
        .child(icon(glyph, 16., t.muted))
}

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(t.fg)
            .text_color(t.bg)
            .text_size(px(12.))
            .child(self.0.clone())
    }
}

/// A tooltip builder for `.tooltip(..)`.
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

/// A project's two letters on its own colour. `hue` runs from 0 to 1.
pub fn badge(letters: impl Into<SharedString>, hue: f32, size: f32, cx: &App) -> Div {
    let dark = Theme::of(cx).dark;
    let tone = |s, l, a| Hsla { h: hue, s, l, a };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(size * 0.28))
        .bg(if dark {
            tone(0.55, 0.60, 0.20)
        } else {
            tone(0.60, 0.50, 0.16)
        })
        .text_color(if dark {
            tone(0.75, 0.78, 1.)
        } else {
            tone(0.70, 0.34, 1.)
        })
        .text_size(px(size * 0.48))
        .font_weight(FontWeight::BOLD)
        .child(letters.into())
}

/// Three dots that breathe while an agent works; still when the system asks for less motion.
pub fn dots(id: impl Into<SharedString>, color: Hsla, cx: &App) -> Div {
    let id = id.into();
    let row = div().flex().flex_none().items_center().gap(px(3.));
    let still = cx.reduce_motion();
    (0_u8..3).fold(row, |row, i| {
        let dot = div().size(px(4.)).rounded_full().bg(color);
        if still {
            return row.child(dot);
        }
        let phase = f32::from(i) * 0.18;
        let beat = Animation::new(Duration::from_millis(1_200))
            .repeat_synced()
            .with_max_fps(20.);
        row.child(
            dot.with_animation(SharedString::from(format!("{id}-{i}")), beat, move |dot, at| {
                let wave = ((at - phase) * std::f32::consts::TAU).sin();
                dot.opacity(0.35f32.mul_add(wave, 0.65))
            }),
        )
    })
}

/// A small breathing dot for one line of status.
pub fn spinner(id: impl Into<SharedString>, color: Hsla, cx: &App) -> gpui::AnyElement {
    let dot = div().flex_none().size(px(7.)).rounded_full().bg(color);
    if cx.reduce_motion() {
        return dot.into_any_element();
    }
    let beat = Animation::new(Duration::from_millis(1_400))
        .repeat_synced()
        .with_max_fps(20.);
    dot.with_animation(id.into(), beat, |dot, at| {
        dot.opacity(0.35f32.mul_add((at * std::f32::consts::TAU).sin(), 0.65))
    })
    .into_any_element()
}

/// A thin line between groups.
pub fn rule(cx: &App) -> Div {
    div().flex_none().w_full().h(px(1.)).bg(Theme::of(cx).border)
}

/// An on/off switch. Add `.on_click`.
pub fn switch(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool, cx: &App) -> Stateful<Div> {
    let t = Theme::of(cx);
    let knob = div().size(px(14.)).rounded_full().bg(gpui::white());
    div()
        .id(id)
        .role(gpui::accesskit::Role::Switch)
        .aria_label(name)
        .aria_toggled(if on {
            gpui::accesskit::Toggled::True
        } else {
            gpui::accesskit::Toggled::False
        })
        .tab_index(0)
        .flex()
        .flex_none()
        .items_center()
        .w(px(32.))
        .h(px(18.))
        .p(px(2.))
        .rounded_full()
        .cursor_pointer()
        .bg(if on { t.ok } else { alpha(t.fg, 0.22) })
        .when(on, gpui::Styled::justify_end)
        .child(knob)
}

/// One choice of a segmented control; put several in a row. Add `.on_click`.
pub fn segment(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool, cx: &App) -> Stateful<Div> {
    let t = Theme::of(cx);
    div()
        .id(id)
        .role(gpui::accesskit::Role::Tab)
        .aria_selected(on)
        .tab_index(0)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(26.))
        .px(px(10.))
        .rounded(px(7.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .text_color(if on { t.fg } else { t.muted })
        .border_1()
        .border_color(gpui::transparent_black())
        .when(on, |s| s.raised(cx).shadow(t.drop(8.)))
        .hover(move |s| s.text_color(t.fg))
        .child(label.into())
}

/// A small label in one colour.
pub fn tag(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(19.))
        .px(px(7.))
        .rounded(px(6.))
        .bg(alpha(color, 0.12))
        .text_color(color)
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}

/// How full something is, from 0 to 1.
pub fn meter(full: f32, color: Hsla, cx: &App) -> Div {
    div()
        .w_full()
        .h(px(5.))
        .rounded_full()
        .overflow_hidden()
        .bg(alpha(Theme::of(cx).fg, 0.10))
        .child(
            div()
                .h_full()
                .w(gpui::relative(full.clamp(0., 1.)))
                .rounded_full()
                .bg(color),
        )
}
