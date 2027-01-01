use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Div, Entity, Focusable as _, FontWeight, Hsla, SharedString, Stateful, Window, div, img, px,
};
use shed_ui_client::Letter;
use shed_ui_core::control::NAME;
use shed_ui_core::{Hand, Stand, Tone, fmt};
use shed_ui_kit::{Field, Hold, Icon, Kind, ROUND, Relief, Theme, badge, button, icon, icon_button, tip};

use crate::base::faces::face;
use crate::base::here::{Here, News, Wish};

pub(crate) const COLUMN: f32 = 752.;
pub(crate) const WIDE: f32 = 860.;

pub(crate) const fn color(tone: Tone, t: &Theme) -> Hsla {
    match tone {
        Tone::Plain => t.muted,
        Tone::Good => t.ok,
        Tone::Warn => t.need,
        Tone::Bad => t.bad,
        Tone::Info => t.info,
    }
}

pub(crate) fn dismiss(here: &Entity<Here>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> + 'static {
    let here = here.clone();
    move |_, _, cx| here.update(cx, |_, cx| cx.emit(Wish::Dismiss))
}

pub(crate) fn titled(title: impl Into<SharedString>, here: &Entity<Here>, cx: &App) -> Div {
    let bar = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .pl(px(18.))
        .pr(px(12.))
        .h(px(50.))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(icon_button("close-dialog", Icon::Close, "Close (esc)", cx).on_click(dismiss(here)));
    div().flex().flex_col().min_h_0().child(bar)
}

pub(crate) fn boxed(field: &Entity<Field>, cx: &App) -> Div {
    let t = Theme::of(cx);
    div()
        .flex_none()
        .px(px(11.))
        .py(px(7.))
        .rounded(px(10.))
        .border_1()
        .border_color(t.input)
        .sunk(cx)
        .child(field.clone())
}

pub(crate) fn spoken(field: &Entity<Field>, here: &Entity<Here>, cx: &App) -> Div {
    let mic = here.read(cx).dictates.then(|| {
        let (here, field) = (here.clone(), field.clone());
        let held = field.read(cx).hold != Hold::Free;
        let (glyph, name) = if held {
            (Icon::Stop, "Stop and write it down (⇧⌘D)")
        } else {
            (Icon::Mic, "Dictate (⇧⌘D)")
        };
        icon_button(("mic", field.entity_id()), glyph, name, cx)
            .absolute()
            .right(px(4.))
            .bottom(px(4.))
            .on_click(move |_, window, cx| {
                window.focus(&field.focus_handle(cx), cx);
                here.update(cx, |_, cx| cx.emit(Wish::Tell(News::Dictate(field.downgrade()))));
            })
    });
    boxed(field, cx).relative().pr(px(34.)).children(mic)
}

/// A form's field with its text selected.
pub fn field(hint: &'static str, text: impl Into<String>, many: bool, cx: &mut App) -> Entity<Field> {
    cx.new(|cx| {
        let field = Field::new(hint, cx);
        let mut field = if many { field.many(px(160.)) } else { field };
        field.set(text, cx);
        field.select_all(cx);
        field
    })
}

pub(crate) fn feet() -> Div {
    div()
        .flex()
        .flex_none()
        .justify_end()
        .gap(px(8.))
        .px(px(18.))
        .pt(px(14.))
        .pb(px(16.))
}

pub fn cancel(here: &Entity<Here>, cx: &App) -> Stateful<Div> {
    button("cancel", "Cancel", Kind::Outline, cx).on_click(dismiss(here))
}

pub(crate) fn search_bar(field: &Entity<Field>, note: String, buttons: [Stateful<Div>; 3], cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .px(px(12.))
        .pb(px(8.))
        .child(icon(Icon::Search, 13., Theme::of(cx).faint))
        .child(div().flex_1().min_w_0().child(field.clone()))
        .child(
            div()
                .flex_none()
                .text_size(px(12.))
                .text_color(Theme::of(cx).faint)
                .child(note),
        )
        .children(buttons)
}

/// One setting: its name, what it does and its control.
pub fn line(title: &'static str, about: impl Into<SharedString>, control: impl IntoElement, cx: &App) -> Div {
    let t = Theme::of(cx);
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .px(px(14.))
        .py(px(11.))
        .border_b_1()
        .border_color(t.border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(div().text_size(px(12.)).text_color(t.muted).child(about.into())),
        )
        .child(control)
}

/// A card of settings.
pub fn card(cx: &App) -> Div {
    div().flex().flex_col().rounded(px(ROUND)).raised(cx).overflow_hidden()
}

pub(crate) fn project_badge(name: &str, size: f32, cx: &App) -> Div {
    if name.is_empty() || name == fmt::NO_PROJECT {
        let t = Theme::of(cx);
        return div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(size))
            .rounded(px(size * 0.28))
            .bg(t.message)
            .child(icon(Icon::Chat, size * 0.55, t.muted));
    }
    let hue = u16::try_from(fmt::tint(name, 12)).map_or(0., f32::from) / 12.;
    badge(fmt::monogram(name), hue, size, cx)
}

pub(crate) fn control_mark(id: &str, size: f32, cx: &App) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("control-{id}")))
        .role(gpui::accesskit::Role::Image)
        .aria_label(NAME)
        .tooltip(tip(NAME))
        .flex_none()
        .child(icon(Icon::Binoculars, size, Theme::of(cx).info))
}

pub(crate) fn letter_row(letter: &Letter, click: impl Fn(bool, Stateful<Div>) -> Stateful<Div>, cx: &App) -> Div {
    let t = Theme::of(cx);
    let act = |edit: bool, glyph, name: &'static str| {
        let id = SharedString::from(format!("{name}-{}", letter.id));
        click(edit, icon_button(id, glyph, name, cx).size(px(22.)))
    };
    let acts = || [act(true, Icon::Edit, "Edit"), act(false, Icon::Close, "Remove")];
    let acts = letter.can_come_back().then(acts).into_iter().flatten();
    let text = letter.text().unwrap_or_default();
    let label = if text.trim().is_empty() { "Attachments" } else { text };
    let words = div()
        .flex_1()
        .min_w_0()
        .child(div().text_color(t.fg).line_clamp(3).child(label.to_owned()))
        .child(
            div()
                .text_size(px(12.))
                .text_color(t.muted)
                .child(letter.says().to_owned()),
        );
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .py(px(4.))
        .child(icon(Icon::Clock, 14., t.faint))
        .child(words)
        .children(acts)
}

pub(crate) fn pull_color(state: &str, t: &Theme) -> Hsla {
    match state.to_lowercase().as_str() {
        "open" => t.ok,
        "merged" => t.review,
        "closed" => t.bad,
        _ => t.faint,
    }
}

pub(crate) const fn stand_look(stand: Stand, t: &Theme) -> (Icon, Hsla) {
    match stand {
        Stand::NeedsYou => (Icon::Ask, t.need),
        Stand::Failed => (Icon::Fail, t.bad),
        Stand::Starting => (Icon::Clock, t.info),
        Stand::Working => (Icon::Gear, t.info),
        Stand::Reading => (Icon::Book, t.info),
        Stand::Writing => (Icon::Code, t.info),
        Stand::Testing => (Icon::Tested, t.check),
        Stand::Reviewing => (Icon::Eye, t.review),
        Stand::Done => (Icon::Done, t.ok),
        Stand::Stopped => (Icon::Stop, t.muted),
    }
}

const MARK: f32 = 19.;
const LAP: f32 = 7.;
const MARKS: usize = 3;

pub(crate) fn marks_width(count: usize) -> f32 {
    let more = u16::try_from(count.clamp(1, MARKS) - 1).unwrap_or_default();
    f32::from(more).mul_add(MARK - LAP, MARK)
}

pub(crate) fn agent_mark(agent: &str, size: f32, cx: &App) -> Div {
    let spot = div().flex().flex_none().items_center().justify_center().size(px(size));
    if let Some(own) = face(agent, cx) {
        return spot.child(img(own).size_full());
    }
    let name = fmt::agent_name(agent);
    let color = Theme::of(cx).fg;
    match name.as_str() {
        "Claude" => spot.child(icon(Icon::Star, size, color)),
        "Codex" => spot.child(icon(Icon::Hexagon, size, color)),
        _ => spot
            .text_size(px(size * 0.73))
            .line_height(px(size))
            .font_weight(FontWeight::BOLD)
            .text_color(color)
            .child(name.chars().take(1).collect::<String>()),
    }
}

pub(crate) fn agent_marks(crew: &[Hand], cx: &App) -> Div {
    let t = Theme::of(cx);
    let from = crew.len().saturating_sub(MARKS);
    let shown = crew.get(from..).unwrap_or_default();
    let mark = |(i, hand): (usize, &Hand)| {
        let last = i + 1 == shown.len();
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(MARK))
            .when(i > 0, |s| s.ml(px(-LAP)))
            .rounded_full()
            .border_1()
            .border_color(t.border)
            .bg(t.sidebar)
            .child(agent_mark(&hand.agent, 13., cx).when(!last, |s| s.opacity(0.6)))
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .children(shown.iter().enumerate().map(mark))
}
