use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Div, FontWeight, Hsla, PathBuilder, Pixels, Window, canvas, div, point, px, relative,
};
use shed_ui_core::graph::{Graph, GraphKind, TOP};
use shed_ui_kit::{Theme, tip};

use super::text::copy_button;

const HIGH: f32 = 176.;
const SIDE: f32 = 52.;
const THICK: f32 = 24.;
const HAIR: f32 = 1.;

fn share(at: u32) -> f32 {
    f32::from(u16::try_from(at.min(TOP)).unwrap_or_default()) / 10_000.
}

fn count(n: usize) -> f32 {
    f32::from(u16::try_from(n).unwrap_or(u16::MAX))
}

fn colour(t: &Theme, at: usize) -> Hsla {
    t.series.get(at).copied().unwrap_or(t.faint)
}

fn key(name: &str, color: Hsla, line: bool) -> Div {
    let mark = div()
        .rounded(px(2.))
        .bg(color)
        .w(px(10.))
        .h(px(if line { 2. } else { 10. }));
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(mark)
        .child(name.to_owned())
}

fn bar(at: u32, zero: u32, color: Hsla) -> Div {
    let (low, high) = (share(at.min(zero)), share(at.max(zero)));
    let mark = div()
        .absolute()
        .bottom(relative(low))
        .h(relative(high - low))
        .w_full()
        .bg(color);
    let mark = if at < zero {
        mark.rounded_b(px(4.))
    } else {
        mark.rounded_t(px(4.))
    };
    div().relative().flex_1().max_w(px(THICK)).h_full().child(mark)
}

fn stroke(chart: &Graph, colors: &[Hsla], back: Hsla, bounds: Bounds<Pixels>, window: &mut Window) {
    let wide = bounds.size.width / count(chart.names.len()).max(1.);
    for (series, color) in chart.series.iter().zip(colors) {
        let place = |(at, mark): (usize, &shed_ui_core::graph::Spot)| {
            let x = bounds.left() + wide * (count(at) + 0.5);
            point(x, bounds.bottom() - bounds.size.height * share(mark.at))
        };
        let points: Vec<_> = series.points.iter().enumerate().map(place).collect();
        let mut path = PathBuilder::stroke(px(2.));
        for (at, spot) in points.iter().enumerate() {
            if at == 0 {
                path.move_to(*spot);
            } else {
                path.line_to(*spot);
            }
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, *color);
        }
        for (radius, color) in [(6., back), (4., *color)] {
            if let Some(end) = points.last() {
                let size = px(radius);
                let dot = Bounds::from_corners(point(end.x - size, end.y - size), point(end.x + size, end.y + size));
                window.paint_quad(gpui::fill(dot, color).corner_radii(size));
            }
        }
    }
}

fn plot(id: &str, chart: &Graph, colors: &[Hsla], cx: &App) -> Div {
    let t = Theme::of(cx);
    let marks = chart.marks.iter().map(|mark| {
        let line = if mark.at == chart.zero { t.input } else { t.border };
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(relative(share(mark.at)))
            .h(px(HAIR))
            .bg(line)
    });
    let slots = (0..chart.names.len()).map(|at| {
        let bars = chart
            .series
            .iter()
            .zip(colors)
            .filter(|_| chart.shape == GraphKind::Bars)
            .filter_map(|(s, color)| Some(bar(s.points.get(at)?.at, chart.zero, *color)));
        div()
            .id((gpui::SharedString::from(format!("chart-{id}")), at))
            .flex()
            .flex_1()
            .h_full()
            .justify_center()
            .gap(px(2.))
            .px(px(1.))
            .hover(move |s| s.bg(t.hover))
            .tooltip(tip(chart.said(at)))
            .children(bars)
    });
    let slots = div().absolute().inset_0().flex().children(slots);
    let lines = (chart.shape == GraphKind::Lines).then(|| {
        let (chart, colors) = (chart.clone(), colors.to_vec());
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| stroke(&chart, &colors, t.card, bounds, window),
        )
        .absolute()
        .inset_0()
    });
    div()
        .relative()
        .flex_1()
        .h_full()
        .children(marks)
        .children(lines)
        .child(slots)
}

fn below(chart: &Graph, cx: &App) -> Div {
    let names = (0..chart.names.len()).map(|at| {
        let shown = u32::try_from(at).is_ok_and(|at| chart.named.contains(&at));
        let name = chart.names.get(at).filter(|_| shown).cloned();
        div()
            .flex_1()
            .w_0()
            .flex()
            .justify_center()
            .whitespace_nowrap()
            .children(name)
    });
    div()
        .flex()
        .pl(px(SIDE))
        .text_size(px(11.))
        .text_color(Theme::of(cx).muted)
        .children(names)
}

fn legend(chart: &Graph, colors: &[Hsla], cx: &App) -> Option<Div> {
    let line = chart.shape == GraphKind::Lines;
    let keys = chart
        .series
        .iter()
        .zip(colors)
        .map(|(s, color)| key(&s.name, *color, line));
    let row = || {
        div()
            .flex()
            .flex_wrap()
            .gap(px(14.))
            .text_size(px(12.))
            .text_color(Theme::of(cx).muted)
    };
    (chart.series.len() > 1).then(|| row().children(keys))
}

fn axis(chart: &Graph, cx: &App) -> Div {
    let labels = chart.marks.iter().map(|mark| {
        div()
            .absolute()
            .right(px(8.))
            .bottom(relative(share(mark.at)))
            .mb(px(-7.))
            .line_height(px(14.))
            .whitespace_nowrap()
            .child(mark.label.clone())
    });
    div()
        .relative()
        .flex_none()
        .w(px(SIDE))
        .h_full()
        .text_size(px(11.))
        .text_color(Theme::of(cx).muted)
        .children(labels)
}

pub(crate) fn chart_card(id: &str, chart: &Graph, cx: &App) -> AnyElement {
    let t = Theme::of(cx);
    let colors: Vec<Hsla> = (0..chart.series.len()).map(|at| colour(&t, at)).collect();
    let title = div()
        .flex_1()
        .font_weight(FontWeight::MEDIUM)
        .child(chart.title.clone());
    let copy = copy_button(format!("chart-copy-{id}"), chart.table(), cx);
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .my(px(6.))
        .p(px(14.))
        .rounded(px(12.))
        .border_1()
        .border_color(t.border)
        .bg(t.card)
        .child(div().flex().items_center().gap(px(8.)).child(title).child(copy))
        .children(legend(chart, &colors, cx))
        .child(
            div()
                .flex()
                .h(px(HIGH))
                .mt(px(4.))
                .child(axis(chart, cx))
                .child(plot(id, chart, &colors, cx)),
        )
        .child(below(chart, cx))
        .into_any_element()
}
