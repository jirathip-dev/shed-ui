use gpui::prelude::*;
use gpui::{AnyElement, FontWeight, div, px};
use shed_ui_core::page::Bar;
use shed_ui_kit::{Theme, alpha, tip};

fn bar_columns(bars: &[Bar], top: u64, cx: &gpui::App) -> Vec<AnyElement> {
    let t = Theme::of(cx);
    let short = |v: u64| f32::from(u16::try_from(v.saturating_mul(1_000) / top).unwrap_or_default()) / 1_000.;
    bars.iter()
        .enumerate()
        .map(|(i, bar)| {
            div()
                .id(("bar", i))
                .flex()
                .flex_1()
                .h_full()
                .items_end()
                .tooltip(tip(format!("{}: {}", bar.name, bar.label)))
                .hover(move |s| s.bg(t.hover))
                .child(
                    div()
                        .w_full()
                        .h(gpui::relative(short(bar.value)))
                        .min_h(px(if bar.value > 0 { 2. } else { 0. }))
                        .rounded_t(px(3.))
                        .bg(alpha(t.primary, 0.85)),
                )
                .into_any_element()
        })
        .collect()
}

pub(crate) fn bars_card(title: &str, bars: &[Bar], cx: &gpui::App) -> AnyElement {
    let t = Theme::of(cx);
    let top = bars.iter().map(|b| b.value).max().unwrap_or_default().max(1);
    let high = bars.iter().find(|b| b.value == top).map(|b| b.label.clone());
    let columns = bar_columns(bars, top, cx);
    let ends = bars.first().zip(bars.last()).map(|(a, b)| {
        div()
            .flex()
            .justify_between()
            .text_size(px(11.))
            .text_color(t.faint)
            .child(a.name.clone())
            .child(b.name.clone())
    });
    let high = high.map(|h| {
        div()
            .text_size(px(12.))
            .text_color(t.faint)
            .child(format!("Highest {h}"))
    });
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .my(px(6.))
        .p(px(14.))
        .rounded(px(12.))
        .border_1()
        .border_color(t.border)
        .bg(t.card)
        .child(
            div()
                .flex()
                .justify_between()
                .child(div().font_weight(FontWeight::MEDIUM).child(title.to_owned()))
                .children(high),
        )
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(2.))
                .h(px(132.))
                .border_b_1()
                .border_color(t.border)
                .children(columns),
        )
        .children(ends)
        .into_any_element()
}
