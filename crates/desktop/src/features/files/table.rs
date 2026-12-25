use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, FontWeight, UniformListScrollHandle, div, px, uniform_list};
use shed_ui_kit::{Passage, Theme};

use crate::base::text::plain;

const LETTER: f32 = 7.2;

pub(super) struct Table {
    rows: Rc<Vec<Vec<String>>>,
    wide: Rc<Vec<f32>>,
    scroll: UniformListScrollHandle,
}

fn widths(rows: &[Vec<String>]) -> Vec<f32> {
    let columns = rows.first().map_or(0, Vec::len);
    let long = |i: usize| {
        let cells = rows.iter().take(500).filter_map(|r| r.get(i));
        cells.map(|c| c.chars().take(60).count()).max().unwrap_or_default()
    };
    (0..columns)
        .map(|i| {
            f32::from(u16::try_from(long(i)).unwrap_or(60))
                .mul_add(LETTER, 24.)
                .clamp(60., 420.)
        })
        .collect()
}

fn row(at: usize, cells: &[String], wide: &[f32], cx: &App) -> gpui::Div {
    let t = Theme::of(cx);
    let cells = cells.iter().zip(wide).enumerate().map(|(i, (cell, wide))| {
        let text = cell.replace(['\n', '\r'], " ");
        div()
            .flex_none()
            .w(px(*wide))
            .px(px(10.))
            .truncate()
            .border_r_1()
            .border_color(t.border)
            .child(plain(format!("cell-{at}-{i}"), text))
    });
    div()
        .flex()
        .h(px(28.))
        .items_center()
        .border_b_1()
        .border_color(t.border)
        .children(cells)
}

impl Table {
    pub(super) fn new(rows: Vec<Vec<String>>) -> Self {
        Self {
            wide: Rc::new(widths(&rows)),
            rows: Rc::new(rows),
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub(super) fn view(&self, cx: &App) -> AnyElement {
        let t = Theme::of(cx);
        let Some(head) = self.rows.first() else {
            return div()
                .p(px(16.))
                .text_color(t.muted)
                .child("Nothing here")
                .into_any_element();
        };
        let (rows, wide) = (Rc::clone(&self.rows), Rc::clone(&self.wide));
        let list = uniform_list("table-rows", rows.len() - 1, move |range, _, cx| {
            range
                .filter_map(|i| Some(row(i + 1, rows.get(i + 1)?, &wide, cx)))
                .collect::<Vec<_>>()
        });
        let table = div()
            .flex()
            .flex_col()
            .h_full()
            .w(px(self.wide.iter().sum()))
            .child(
                row(0, head, &self.wide, cx)
                    .flex_none()
                    .bg(t.card)
                    .font_weight(FontWeight::MEDIUM),
            )
            .child(list.track_scroll(&self.scroll).flex_1().min_h_0());
        let table = div()
            .id("table")
            .size_full()
            .overflow_x_scroll()
            .text_size(px(12.))
            .child(table);
        Passage::new("table-text", table).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_is_as_wide_as_its_longest_cell_within_reason() {
        let rows = [["a", &"b".repeat(90)], ["twelve chars", ""]].map(|r| r.map(str::to_owned).to_vec());
        let wide = widths(&rows);
        assert!(
            wide.first().is_some_and(|w| (w - 110.4).abs() < 0.1) && wide.get(1) == Some(&420.),
            "{wide:?}"
        );
    }
}
