use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, MouseButton, div, px};
use shed_ui_core::Thread;
use shed_ui_core::menu::SETTINGS;
use shed_ui_kit::{Icon, Side, Theme, icon, icon_button, item, logo, menu, menu_label, popover, rule};

use super::Sidebar;
use super::shelf::{OPEN, SETTLED};
use crate::base::feature::pages;
use crate::base::part::Asks;
use crate::base::stops::inside;

impl Sidebar {
    pub(super) fn body(&self, above_foot: Vec<AnyElement>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let s = &self.here.read(cx).sections;
        let empty = s.open.is_empty() && s.working.is_empty() && s.settled.is_empty() && s.snoozed.is_empty();
        let list = div()
            .id("threads")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(8.))
            .pb(px(8.))
            .gap(px(1.))
            .map(|list| {
                if self.own.by_project {
                    return list.children(self.foldered(cx));
                }
                list.children(self.shelved(OPEN, &s.open, cx))
                    .children(self.group_of("Working", &s.working, cx))
            })
            .when(empty, |s| s.child(self.nothing(cx)))
            .children(self.group_of(SETTLED, &s.settled, cx))
            .children(self.group_of("Snoozed", &s.snoozed, cx));
        let list = Self::below(list, cx);
        let settings = self.here.read(cx).page_place().is_some_and(inside);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(self.here.read(cx).prefs.sidebar))
            .h_full()
            .bg(t.sidebar)
            .border_r_1()
            .border_color(t.border)
            .child(Self::brand(cx))
            .map(|s| {
                if settings {
                    s.child(self.settings_nav(cx))
                } else {
                    s.child(self.top(cx)).child(self.label(cx)).child(list)
                }
            })
            .children(above_foot)
            .when(!settings, |s| s.child(self.foot(cx)))
    }

    fn settings_nav(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let mut body = div()
            .id("settings-nav")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(8.))
            .pb(px(8.))
            .child(
                item("settings-back", Some(Icon::Back), "Back", false, cx).on_click(cx.listener(|this, _, _, cx| {
                    let before = this.here.read(cx).before.clone();
                    this.show(before, cx);
                })),
            );
        let mut group = "";
        for stop in pages(self.here.read(cx).features).chain(SETTINGS.iter()) {
            if stop.group != group {
                group = stop.group;
                body = body.child(menu_label(group, cx).pt(px(12.)));
            }
            body = body.child(self.nav_row(stop, cx));
        }
        body
    }

    fn brand(cx: &Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("brand")
            .flex()
            .flex_none()
            .items_center()
            .h(px(52.))
            .pl(px(92.))
            .pr(px(10.))
            .gap(px(7.))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            .child(logo(20., cx))
            .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child("shed-ui"))
            .child(
                icon_button("hide-sidebar", Icon::Sidebar, "Hide sidebar (⌘B)", cx)
                    .on_click(cx.listener(|this, _, _, cx| this.set_prefs(|p| p.sidebar_open = false, cx))),
            )
    }

    pub(super) fn filter_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let choose = |id: Option<String>| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                this.here.update(cx, |here, _| here.filter.clone_from(&id));
                this.no_menu(cx);
                this.resection(cx);
            })
        };
        let rows = self.here.read(cx).snap.choices().map(|p| {
            item(
                format!("filter-{}", p.id),
                Some(Icon::Folder),
                p.name.clone(),
                self.here.read(cx).filter.as_ref() == Some(&p.id),
                cx,
            )
            .on_click(choose(Some(p.id.clone())))
        });
        let body = menu(220., cx)
            .child(
                item(
                    "filter-all",
                    None,
                    "All projects",
                    self.here.read(cx).filter.is_none(),
                    cx,
                )
                .on_click(choose(None)),
            )
            .children(rows)
            .child(div().py(px(4.)).child(rule(cx)))
            .child(
                item(
                    "by-project",
                    Some(Icon::Folder),
                    "Group by project",
                    self.own.by_project,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.by_project(cx))),
            );
        popover("filter-menu", Side::BelowLeft, body, self.closer("filter"), cx)
    }

    fn nothing(&self, cx: &gpui::App) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let text = if self.search.read(cx).text().is_empty() {
            "No threads yet"
        } else {
            "No thread matches"
        };
        div().px(px(10.)).py(px(18.)).text_color(t.faint).child(text)
    }

    fn group_of(&self, name: &'static str, threads: &[Thread], cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        if threads.is_empty() {
            return None;
        }
        let t = Theme::of(cx);
        let open = self.unfolded.contains(name);
        let head = div()
            .id(name)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .mt(px(10.))
            .px(px(8.))
            .h(px(26.))
            .rounded(px(6.))
            .cursor_pointer()
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.muted)
            .hover(move |s| s.bg(t.hover))
            .child(format!("{name} {}", threads.len()))
            .child(icon(if open { Icon::Down } else { Icon::Right }, 12., t.faint))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.unfolded.remove(name) {
                    this.unfolded.insert(name);
                }
                cx.notify();
            }));
        let shown = threads.get(..threads.len().min(200)).filter(|_| open);
        let rows = shown.map_or_default(|threads| self.shelved(name, threads, cx));
        let body = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(1.))
            .child(head)
            .children(rows);
        Some(if name == SETTLED {
            Self::settle_drop(body, cx)
        } else {
            body
        })
    }
}
