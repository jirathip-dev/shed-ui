use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Stateful, div, px};
use shed_ui_core::menu::MAIN;
use shed_ui_core::page::Stop;
use shed_ui_kit::{Icon, Relief, Side, Theme, icon, icon_button, item, menu, popover, rule};

use super::Sidebar;
use crate::base::here::{News, View};
use crate::base::keys::keyed;
use crate::base::part::Asks;
use crate::base::stops::{covers, glyph_icon, of_machines};

const MACHINES: &str = "machines";
const MORE: &str = "more-places";

impl Sidebar {
    fn aside(text: String, cx: &Context<Self>) -> Div {
        div()
            .flex_none()
            .text_size(px(11.5))
            .text_color(Theme::of(cx).muted)
            .child(text)
    }

    fn place_row(&self, stop: &'static Stop, cx: &Context<Self>) -> Stateful<Div> {
        let on = self.here.read(cx).page_place().is_some_and(|p| covers(stop, p));
        item(stop.place, glyph_icon(stop.glyph), stop.name, on, cx)
    }

    pub(super) fn nav_row(&self, stop: &'static Stop, cx: &Context<Self>) -> Stateful<Div> {
        self.place_row(stop, cx)
            .on_click(cx.listener(|this, _, _, cx| this.go(stop.place, cx)))
    }

    pub(super) fn top(&self, cx: &Context<Self>) -> Div {
        let here = self.here.read(cx);
        let count = here.snap.home.as_ref().map_or(0, |h| h.count.led());
        let machines = here.page_place().is_some_and(of_machines);
        let home = item("home", Some(Icon::Home), "Home", *here.view() == View::Home, cx)
            .when(count > 0, |s| s.child(Self::aside(count.to_string(), cx)))
            .on_click(cx.listener(|this, _, _, cx| this.show(View::Home, cx)));
        let machines = item(MACHINES, Some(Icon::Machine), "Machines", machines, cx)
            .on_click(cx.listener(|this, _, _, cx| this.go(MACHINES, cx)));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(1.))
            .px(px(8.))
            .child(if self.seeking {
                self.seek_field(cx)
            } else {
                self.seek_button(cx)
            })
            .child(home)
            .child(machines)
    }

    fn well(cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(32.))
            .mb(px(8.))
            .px(px(9.))
            .rounded(px(10.))
            .sunk(cx)
            .child(icon(Icon::Search, 14., Theme::of(cx).faint))
    }

    fn seek_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        Self::well(cx)
            .id("seek")
            .role(gpui::accesskit::Role::Button)
            .aria_label("Search")
            .cursor_pointer()
            .text_color(t.muted)
            .hover(move |s| s.text_color(t.fg))
            .child(div().flex_1().child("Search"))
            .child(Self::aside(keyed(self.here.read(cx), "palette"), cx))
            .on_click(cx.listener(|this, _, _, cx| this.tell_all(News::Palette, cx)))
    }

    fn seek_field(&self, cx: &Context<Self>) -> Stateful<Div> {
        let close = icon_button("seek-end", Icon::Close, "Show all threads", cx)
            .size(px(22.))
            .on_click(cx.listener(|this, _, window, cx| this.sought(window, cx)));
        Self::well(cx)
            .id("seek-threads")
            .pr(px(5.))
            .child(div().flex_1().min_w_0().child(self.search.clone()))
            .child(close)
    }

    pub(super) fn label(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let filtering = self.here.read(cx).filter.is_some();
        let filter = icon_button("filter", Icon::Filter, "Filter by project", cx)
            .size(px(24.))
            .when(filtering, move |s| s.bg(t.active))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu("filter", cx)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .mt(px(12.))
            .mb(px(2.))
            .pl(px(16.))
            .pr(px(10.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.muted)
                    .child("Threads"),
            )
            .child(
                div()
                    .relative()
                    .child(filter)
                    .when(self.menu("filter", cx), |s| s.child(self.filter_menu(cx))),
            )
    }

    fn more_menu(&self, cx: &Context<Self>) -> Div {
        let stops = MAIN.iter().map(|stop| {
            self.nav_row(stop, cx).on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.no_menu(cx);
                this.go(stop.place, cx);
            }))
        });
        let add = item("add-project", Some(Icon::Folder), "Add project…", false, cx)
            .child(Self::aside(keyed(self.here.read(cx), "project"), cx))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.no_menu(cx);
                this.tell_all(News::AddProject, cx);
            }));
        menu(230., cx)
            .children(stops)
            .child(div().py(px(4.)).child(rule(cx)))
            .child(add)
    }

    pub(super) fn foot(&self, cx: &Context<Self>) -> Div {
        let here = self.here.read(cx);
        let draft = matches!(here.view(), View::Draft(_));
        let inside = here
            .page_place()
            .is_some_and(|place| MAIN.iter().any(|stop| covers(stop, place)));
        let open = self.menu(MORE, cx);
        let new = item("new-thread", Some(Icon::Plus), "New thread", draft, cx)
            .child(Self::aside(keyed(self.here.read(cx), "new"), cx))
            .on_click(cx.listener(|this, _, _, cx| this.new_thread(cx)));
        let more = item(MORE, Some(Icon::More), "More", inside || open, cx)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MORE, cx)));
        let settings = item("settings", Some(Icon::Sliders), "Settings", false, cx)
            .child(Self::aside(keyed(self.here.read(cx), "settings"), cx))
            .on_click(cx.listener(|this, _, _, cx| this.go("app/general", cx)));
        let menu = open.then(|| popover("more-menu", Side::AboveLeft, self.more_menu(cx), self.closer(MORE), cx));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(1.))
            .px(px(8.))
            .pt(px(6.))
            .pb(px(10.))
            .child(new)
            .child(div().relative().child(more).children(menu))
            .child(settings)
    }
}
