use gpui::prelude::*;
use gpui::{AnyElement, App, Div, FontWeight, Hsla, SharedString, Stateful, div, px};
use shed_ui_core::diff::{File, Kind, Line};
use shed_ui_core::highlight::language;
use shed_ui_kit::{Icon, MONO, Theme, icon};

use crate::base::text::code_words;

pub(crate) const fn shade(kind: Kind, t: &Theme) -> Hsla {
    match kind {
        Kind::Added => t.added,
        Kind::Removed => t.removed,
        Kind::Same | Kind::Hunk => gpui::transparent_black(),
    }
}

pub(crate) fn file_line(file: &File, open: bool, cx: &App) -> Stateful<Div> {
    let t = Theme::of(cx);
    let row = div().flex().items_center().w_full().h(px(22.)).text_size(px(12.));
    row.id(SharedString::from(format!("file-{}", file.path)))
        .gap(px(7.))
        .px(px(10.))
        .bg(t.sidebar)
        .border_y_1()
        .border_color(t.border)
        .cursor_pointer()
        .child(icon(if open { Icon::Down } else { Icon::Right }, 12., t.faint))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(file.path.clone()),
        )
        .children(file.note.clone().map(|n| div().text_color(t.faint).child(n)))
        .when(!file.left, |s| {
            s.child(div().text_color(t.plus).child(format!("+{}", file.additions)))
                .child(div().text_color(t.minus).child(format!("-{}", file.deletions)))
        })
}

pub(crate) fn code_line(file: &File, line: &Line, cx: &App) -> AnyElement {
    let t = Theme::of(cx);
    let row = div()
        .flex()
        .items_center()
        .w_full()
        .h(px(22.))
        .font_family(MONO)
        .text_size(px(11.5));
    if line.kind == Kind::Hunk {
        return row
            .px(px(12.))
            .bg(t.hover)
            .text_color(t.faint)
            .child(line.text.clone())
            .into_any_element();
    }
    let number = |n: Option<u32>| {
        div()
            .flex_none()
            .w(px(38.))
            .text_right()
            .text_color(t.faint)
            .child(n.map_or_default(|n| n.to_string()))
    };
    let place = [line.old, line.new].map(|n| n.map_or_default(|n| n.to_string()));
    let id = format!("{}:{}", file.path, place.join(":"));
    let text = code_words(id, language(&file.path), &line.text, cx);
    row.bg(shade(line.kind, &t))
        .child(number(line.old))
        .child(number(line.new))
        .child(
            div()
                .pl(px(12.))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(text),
        )
        .into_any_element()
}
