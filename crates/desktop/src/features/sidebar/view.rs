use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, MouseButton, div, px};
use shed_ui_core::menu::{MAIN, SETTINGS};
use shed_ui_core::page::Stop;
use shed_ui_core::{Status, Thread, fmt};
use shed_ui_kit::{Icon, Side, Theme, alpha, icon, icon_button, item, menu, menu_label, popover, rule, spinner};

use super::Sidebar;
use super::folders::FOLDER;
use super::shelf::{OPEN, SETTLED};
use crate::base::apart::own_window;
use crate::base::feature::pages;
use crate::base::here::News;
use crate::base::look::{project_badge, pull_color};
use crate::base::part::Asks;
use crate::base::stops::{covers, glyph_icon, inside};
use crate::base::text::now;

fn row_menu(thread: &Thread) -> String {
    format!("row-{}", thread.id)
}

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
                    s.child(self.tools(cx)).child(self.main_nav(cx)).child(list)
                }
            })
            .children(above_foot)
            .child(self.foot(cx))
    }

    fn nav_row(&self, stop: &'static Stop, cx: &Context<Self>) -> impl IntoElement + use<> {
        let on = self.here.read(cx).page_place().is_some_and(|p| covers(stop, p));
        item(stop.place, glyph_icon(stop.glyph), stop.name, on, cx)
            .on_click(cx.listener(|this, _, _, cx| this.go(stop.place, cx)))
    }

    fn main_nav(&self, cx: &Context<Self>) -> gpui::Div {
        let stops: Vec<_> = MAIN.iter().map(|s| self.nav_row(s, cx)).collect();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .px(px(8.))
            .pb(px(8.))
            .children(stops)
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
                item("settings-back", Some(Icon::Back), "Back to threads", false, cx).on_click(cx.listener(
                    |this, _, _, cx| {
                        let before = this.here.read(cx).before.clone();
                        this.show(before, cx);
                    },
                )),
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
        let t = Theme::of(cx);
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
            .child(icon(Icon::Mark, 17., t.primary))
            .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child("shed-ui"))
            .child(
                icon_button("hide-sidebar", Icon::Sidebar, "Hide sidebar (⌘B)", cx)
                    .on_click(cx.listener(|this, _, _, cx| this.set_prefs(|p| p.sidebar_open = false, cx))),
            )
    }

    fn tools(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let filtering = self.here.read(cx).filter.is_some();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .px(px(10.))
            .pb(px(8.))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(7.))
                    .h(px(30.))
                    .px(px(8.))
                    .rounded(px(8.))
                    .bg(t.hover)
                    .child(icon(Icon::Search, 14., t.faint))
                    .child(div().flex_1().min_w_0().child(self.search.clone())),
            )
            .child(
                div()
                    .relative()
                    .child(
                        icon_button("filter", Icon::Filter, "Filter by project", cx)
                            .when(filtering, move |s| s.bg(t.active))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu("filter", cx))),
                    )
                    .when(self.menu("filter", cx), |s| s.child(self.filter_menu(cx))),
            )
            .child(
                icon_button("add-project", Icon::Folder, "Add project (⌘O)", cx)
                    .on_click(cx.listener(|this, _, _, cx| this.tell_all(News::AddProject, cx))),
            )
            .child(
                icon_button("new-thread", Icon::Compose, "New thread (⌘N)", cx)
                    .on_click(cx.listener(|this, _, _, cx| this.new_thread(cx))),
            )
    }

    fn filter_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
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

    pub(super) fn status(thread: &Thread, cx: &gpui::App) -> gpui::AnyElement {
        let t = Theme::of(cx);
        let small = div().flex().flex_none().items_center().gap(px(5.)).text_size(px(11.));
        let since = thread
            .working_since
            .map_or_default(|s| fmt::duration(now().saturating_sub(s)));
        let working = |text: String| {
            small
                .text_color(t.info)
                .child(spinner(format!("busy-{}", thread.id), t.info, cx))
                .child(text)
                .into_any_element()
        };
        let said = |text: &'static str, color| {
            div()
                .text_size(px(11.))
                .text_color(color)
                .child(text)
                .into_any_element()
        };
        let marked = |mark, text: &'static str, color| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(3.))
                .text_size(px(11.))
                .text_color(color)
                .child(icon(mark, 12., color))
                .child(text)
                .into_any_element()
        };
        match thread.status {
            Status::Approval => said("Approval", t.warn),
            _ if matches!(thread.guest, Some(1..)) => said("Request", t.warn),
            Status::Starting => working("Starting".into()),
            Status::Working => working(format!("Working {since}")),
            Status::Failed => said("Failed", t.bad),
            Status::Idle if thread.limit.is_some() => said("Limited", t.warn),
            Status::Idle if thread.unread => marked(Icon::Check, "Done", t.ok),
            Status::Idle if thread.watched => marked(Icon::Eye, "Watching", t.info),
            Status::Idle if thread.guest.is_some() => marked(Icon::Person, "Shared", t.info),
            Status::Idle => div()
                .flex_none()
                .text_size(px(11.))
                .text_color(t.faint)
                .child(fmt::ago(now(), thread.updated))
                .into_any_element(),
        }
    }

    fn row_title(thread: &Thread) -> gpui::Div {
        div()
            .truncate()
            .when(thread.unread, |s| s.font_weight(FontWeight::SEMIBOLD))
            .child(thread.title.clone())
    }

    fn row_project(&self, thread: &Thread, cx: &Context<Self>) -> [gpui::Div; 2] {
        let project = thread.project.as_deref().and_then(|id| self.here.read(cx).project(id));
        let folder = fmt::folder_name(&thread.cwd).to_owned();
        let name = project.map_or(folder, |p| p.name.clone());
        let badge = div().flex_none().child(project_badge(&name, 15., cx));
        let muted = Theme::of(cx).muted;
        [
            badge,
            div().truncate().text_size(px(11.5)).text_color(muted).child(name),
        ]
    }

    fn row_top(&self, thread: &Thread, foldered: bool, cx: &Context<Self>) -> gpui::Div {
        let t = Theme::of(cx);
        let base = div().flex().items_center().gap(px(6.));
        let base = if foldered {
            base.child(Self::row_title(thread).flex_1().min_w_0())
        } else {
            let [badge, name] = self.row_project(thread, cx);
            base.child(badge).child(name.flex_1().min_w_0())
        };
        base.when(own_window(&thread.id, cx).is_some(), |s| {
            s.child(icon(Icon::Window, 12., t.faint))
        })
        .when(thread.pinned, |s| s.child(icon(Icon::Pin, 11., t.faint)))
        .child(
            div()
                .group_hover("thread", gpui::Styled::invisible)
                .child(Self::status(thread, cx)),
        )
    }

    fn row_bottom(&self, thread: &Thread, cx: &gpui::App) -> gpui::Div {
        let t = Theme::of(cx);
        let glyph = if thread.worktree { Icon::Tree } else { Icon::Branch };
        let pull = thread.pull_state.as_deref().map(|state| pull_color(state, &t));
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(px(11.))
            .text_color(t.faint)
            .when_some(thread.branch.clone(), |s, branch| {
                s.child(icon(glyph, 11., t.faint))
                    .child(div().min_w_0().truncate().child(branch))
            })
            .child(div().flex_1())
            .children(pull.map(|color| icon(Icon::Pull, 12., color)))
            .child(
                div()
                    .flex_none()
                    .child(fmt::worker(thread, &self.here.read(cx).snap.agents)),
            )
    }

    fn row_more(thread: &Thread, cx: &Context<Self>) -> gpui::Div {
        let menu = row_menu(thread);
        div()
            .absolute()
            .top(px(3.))
            .right(px(5.))
            .rounded(px(6.))
            .bg(Theme::of(cx).popover)
            .invisible()
            .group_hover("thread", gpui::Styled::visible)
            .child(
                icon_button(
                    format!("thread-more-{}", thread.id),
                    Icon::More,
                    "Snooze, pin and more",
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_menu(menu.clone(), cx);
                })),
            )
    }

    pub(super) fn row(&self, section: &'static str, thread: &Thread, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let id = thread.id.clone();
        let on = self.here.read(cx).thread_id() == Some(&thread.id);
        let picked = self.picked.contains(&thread.id);
        let menu_here = row_menu(thread);
        let foldered = section == FOLDER;
        let base = div()
            .id(format!("thread-{id}"))
            .group("thread")
            .relative()
            .role(gpui::accesskit::Role::Button)
            .aria_label(thread.title.clone())
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(1.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(9.))
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover))
            .when(on, move |s| s.bg(t.active))
            .when(picked, move |s| s.bg(alpha(t.primary, 0.18)))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| this.press(&id, event, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener({
                    let menu = menu_here.clone();
                    move |this, _, _, cx| this.toggle_menu(menu.clone(), cx)
                }),
            )
            .child(self.row_top(thread, foldered, cx))
            .when(!foldered, |s| s.child(Self::row_title(thread)))
            .child(self.row_bottom(thread, cx))
            .child(Self::row_more(thread, cx))
            .when(self.menu(&menu_here, cx), |s| {
                let body = self.thread_menu(thread, cx);
                s.child(popover("row-menu", Side::BelowLeft, body, self.closer(&menu_here), cx))
            });
        self.row_drag(base, section == OPEN, thread, cx).into_any_element()
    }

    fn foot(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let good = self.here.read(cx).link == shed_ui_client::Link::Online && self.here.read(cx).snap.shed.is_some();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .h(px(44.))
            .px(px(12.))
            .border_t_1()
            .border_color(t.border)
            .text_size(px(11.5))
            .text_color(t.muted)
            .child(
                div()
                    .flex_none()
                    .size(px(7.))
                    .rounded_full()
                    .bg(if good { t.ok } else { t.warn }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(self.here.read(cx).snap.host.clone()),
            )
            .child(
                icon_button("settings", Icon::Gear, "Settings (⌘,)", cx)
                    .on_click(cx.listener(|this, _, _, cx| this.go("app/general", cx))),
            )
    }
}
