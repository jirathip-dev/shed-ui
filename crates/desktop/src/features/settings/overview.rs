use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Stateful, Window, div, px};
use shed_ui_core::menu::Found;
use shed_ui_core::{Glyph, warning};
use shed_ui_kit::{FieldEvent, Icon, Relief, Theme, icon, menu_label};

use super::Settings;
use crate::base::keys::Dismiss;
use crate::base::look::card;
use crate::base::part::{Asks, Slot, fill};
use crate::base::stops::{find, glyph_icon, listed};

const COLUMNS: [[&str; 2]; 2] = [["Computers", "This Mac"], ["Work", "Seldom needed"]];

impl Settings {
    fn stop_row(
        &self,
        glyph: Glyph,
        name: &'static str,
        about: &'static str,
        place: &'static str,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let t = Theme::of(cx);
        let wrong = warning::below(place, &self.here.read(cx).snap.warnings);
        let color = if wrong.is_some() { t.need } else { t.muted };
        let about = wrong.unwrap_or_else(|| about.to_owned());
        div()
            .id(SharedString::from(format!("setting-{place}")))
            .role(gpui::accesskit::Role::Link)
            .aria_label(name)
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(14.))
            .py(px(10.))
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover))
            .focus_visible(move |s| s.bg(t.hover))
            .children(glyph_icon(glyph).map(|glyph| icon(glyph, 16., t.muted)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::MEDIUM).child(name))
                    .child(div().text_size(px(12.)).text_color(color).child(about)),
            )
            .child(icon(Icon::Right, 13., t.faint))
            .on_click(cx.listener(move |this, _, _, cx| this.go(place, cx)))
    }

    fn parted(rows: impl Iterator<Item = Stateful<Div>>, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let edge = Theme::of(cx).border;
        let row = |(at, row): (usize, Stateful<Div>)| row.when(at > 0, |s| s.border_t_1().border_color(edge));
        rows.enumerate().map(row).collect()
    }

    fn group(&self, name: &'static str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let notices = if name == "This Mac" {
            fill(&self.here, &Slot::Notices, window, cx)
        } else {
            Vec::new()
        };
        let stops = listed(self.here.read(cx).features, name);
        let rows = stops
            .into_iter()
            .map(|s| self.stop_row(s.glyph, s.name, s.about, s.place, cx));
        let rows = Self::parted(rows, cx);
        div()
            .child(menu_label(name, cx))
            .child(card(cx).children(notices).children(rows))
    }

    fn hits(&self, query: &str, cx: &Context<Self>) -> AnyElement {
        let found = self.found(query, cx);
        if found.is_empty() {
            let faint = Theme::of(cx).faint;
            let none = div().py(px(36.)).text_center().text_color(faint);
            return none.child("No setting matches").into_any_element();
        }
        let rows = found.into_iter().map(|f| {
            let about = if f.about.is_empty() { f.within } else { f.about };
            self.stop_row(f.glyph, f.name, about, f.place, cx)
        });
        card(cx).children(Self::parted(rows, cx)).into_any_element()
    }

    fn found(&self, query: &str, cx: &Context<Self>) -> Vec<Found> {
        let mut all = find(self.here.read(cx).features, query);
        all.retain(|f| !f.within.is_empty());
        all
    }

    pub(super) fn typed(&mut self, event: FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            FieldEvent::Submit => {
                let query = self.seek.read(cx).text().trim().to_owned();
                if let Some(first) = self.found(&query, cx).first().filter(|_| !query.is_empty()) {
                    self.go(first.place, cx);
                }
            }
            FieldEvent::Escape => {
                if self.seek.read(cx).text().is_empty() {
                    window.dispatch_action(Box::new(Dismiss), cx);
                }
                self.seek.update(cx, |field, cx| field.set("", cx));
            }
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn overview(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let query = self.seek.read(cx).text().trim().to_owned();
        let body = if query.is_empty() {
            let columns = COLUMNS.map(|groups| {
                let groups = groups.map(|name| self.group(name, window, cx));
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(280.))
                    .gap(px(14.))
                    .children(groups)
            });
            let columns = div().flex().flex_wrap().items_start().gap(px(20.)).children(columns);
            columns.into_any_element()
        } else {
            self.hits(&query, cx)
        };
        let seek = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .w(px(240.))
            .h(px(32.))
            .px(px(10.))
            .rounded(px(10.))
            .sunk(cx)
            .child(icon(Icon::Search, 14., Theme::of(cx).faint))
            .child(div().flex_1().min_w_0().child(self.seek.clone()));
        div()
            .child(div().flex().justify_end().pb(px(12.)).child(seek))
            .child(body)
    }
}
