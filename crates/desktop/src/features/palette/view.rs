use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Stateful, Window, div, px};
use shed_ui_kit::{Icon, Theme, icon, menu_label, rule};

use super::Finder;
use super::picks::Row;

fn headed(rows: &[Row], at: usize) -> bool {
    let part = |at: usize| rows.get(at).map(|row| row.part);
    at.checked_sub(1).and_then(part) != part(at)
}

fn child(rows: &[Row], at: usize) -> usize {
    at + (0..=at).filter(|i| headed(rows, *i)).count()
}

impl Finder {
    pub(super) fn reveal(&self, rows: &[Row], at: usize) {
        let to = if at == 0 { 0 } else { child(rows, at) };
        self.scroll.scroll_to_item(to);
    }

    fn row(at: usize, row: Row, on: bool, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let lead = Some(row.lead).filter(|lead| !lead.is_empty());
        let about = Some(row.about).filter(|about| !about.is_empty());
        let side = if on { "↩".to_owned() } else { row.side };
        let words = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .children(lead.map(|lead| div().flex_none().font_weight(FontWeight::SEMIBOLD).child(lead)))
                    .child(div().flex_1().min_w_0().truncate().child(row.name)),
            )
            .children(about.map(|about| {
                let about = div().truncate().text_size(px(12.)).text_color(t.muted).child(about);
                about.line_height(px(17.))
            }));
        div()
            .id(("pick", at))
            .role(gpui::accesskit::Role::MenuItem)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .min_h(px(32.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(9.))
            .cursor_pointer()
            .when(on, move |s| s.bg(t.active))
            .hover(move |s| s.bg(t.hover))
            .child(icon(row.icon, 15., row.color.unwrap_or(t.muted)))
            .child(words)
            .child(div().flex_none().text_size(px(12.)).text_color(t.muted).child(side))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(row.pick.clone(), window, cx)))
    }

    fn list(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let rows = self.rows(self.field.read(cx).text(), cx);
        let chosen = self.chosen(&rows);
        let heads: Vec<bool> = (0..rows.len()).map(|at| headed(&rows, at)).collect();
        let mut out = Vec::new();
        for (at, (row, head)) in rows.into_iter().zip(heads).enumerate() {
            if head {
                out.push(menu_label(row.part, cx).flex_none().pt(px(10.)).into_any_element());
            }
            out.push(Self::row(at, row, Some(at) == chosen, cx).into_any_element());
        }
        out
    }
}

impl Render for Finder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let rows = self.list(cx);
        let none = rows.is_empty();
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(50.))
            .px(px(18.))
            .text_size(px(15.))
            .line_height(px(24.))
            .child(icon(Icon::Search, 16., t.faint))
            .child(div().flex_1().min_w_0().child(self.field.clone()))
            .child(div().flex_none().text_size(px(12.)).text_color(t.muted).child("esc"));
        let list = div()
            .id("picks")
            .flex()
            .flex_col()
            .max_h(px(460.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(8.))
            .pb(px(8.))
            .children(rows)
            .when(none, |s| s.child(menu_label("Nothing matches", cx)));
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .child(head)
            .child(rule(cx))
            .child(list)
    }
}
