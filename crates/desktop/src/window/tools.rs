use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, SharedString, div, px};
use shed_ui_client::Link;
use shed_ui_kit::{Icon, Relief, Side, Theme, icon, icon_button, item, menu, popover, rule, segment, tip};

use super::workspace::Workspace;
use crate::base::feature::{Panel, panels};
use crate::base::here::{Here, View, Wish};
use crate::base::keys::keyed;
use crate::base::part::Asks;

const MORE: &str = "thread-more";

impl Workspace {
    pub(super) fn header_tools(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let here = self.here.read(cx);
        if *here.view() == View::Home {
            return (here.link != Link::Connecting).then(|| Self::live(here, cx));
        }
        here.place()?;
        let t = Theme::of(cx);
        let (open, beside) = (here.tab.is_some(), self.beside(cx));
        let panel = beside.map(|id| {
            icon_button("panel", Icon::Code, "Changes, files, terminal and browser", cx)
                .when(open, move |s| s.bg(t.active))
                .on_click(cx.listener(move |this, _, window, cx| this.toggle(id, window, cx)))
        });
        let more = here.thread_id().is_some().then(|| self.more(cx));
        let pill = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(12.))
            .raised(cx)
            .children(panel)
            .children(more);
        Some(pill.into_any_element())
    }

    fn live(here: &Here, cx: &App) -> AnyElement {
        let t = Theme::of(cx);
        let live = here.link == Link::Online && here.snap.shed.is_some();
        let (word, color) = if live { ("Live", t.ok) } else { ("Offline", t.bad) };
        div()
            .id("live")
            .tooltip(tip(here.snap.host.clone()))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .text_size(px(12.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(color)
            .child(div().size(px(7.)).rounded_full().bg(color))
            .child(word)
            .into_any_element()
    }

    fn beside(&self, cx: &App) -> Option<&'static str> {
        let here = self.here.read(cx);
        let known: Vec<&str> = self.panels(cx).map(|p| p.id).collect();
        let last = here.last_tab.filter(|id| known.contains(id));
        here.tab.or(last).or_else(|| self.panels(cx).next().map(|p| p.id))
    }

    fn more(&self, cx: &Context<Self>) -> Div {
        let more = icon_button(MORE, Icon::More, "More", cx)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MORE, cx)));
        let body = self.menu(MORE, cx).then(|| {
            let body = self.more_menu(cx);
            popover("thread-more-menu", Side::BelowRight, body, self.closer(MORE), cx)
        });
        div().relative().flex_none().child(more).children(body)
    }

    fn more_menu(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let here = self.here.read(cx);
        let hint = |id: &str| {
            let keys = div().flex_none().text_size(px(11.5)).text_color(t.muted);
            keys.child(keyed(here, id))
        };
        let apart = if here.alone.is_some() {
            "Return to the main window"
        } else {
            "Open in its own window"
        };
        let apart = item("own-window", Some(Icon::Window), apart, false, cx)
            .child(hint("own-window"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.no_menu(cx);
                if let Some(thread) = this.thread_id(cx) {
                    this.wish(Wish::Apart(thread), cx);
                }
            }));
        let shown = here.prefs.details_open;
        let details = item("details", Some(Icon::Info), "Details", false, cx)
            .when(shown, |s| s.child(icon(Icon::Check, 13., t.muted)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.no_menu(cx);
                this.set_prefs(|p| p.details_open = !p.details_open, cx);
            }));
        let others = self.panels(cx).filter(|p| !p.tab).map(|panel| {
            let on = here.tab == Some(panel.id);
            item(panel.id, Some(panel.icon), panel.name, on, cx)
                .tooltip(tip(panel.tip))
                .child(hint(panel.id))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.no_menu(cx);
                    this.toggle(panel.id, window, cx);
                }))
        });
        menu(240., cx)
            .child(apart)
            .child(details)
            .child(div().py(px(4.)).child(rule(cx)))
            .children(others)
    }

    fn panels(&self, cx: &App) -> impl Iterator<Item = &'static Panel> + use<> {
        let here = self.here.read(cx);
        let thread = here.thread_id().is_some();
        let git = here.git.as_ref().is_none_or(|g| g.repo);
        panels(here.features)
            .into_iter()
            .filter(move |p| (thread || !p.needs_thread) && (git || !p.needs_git))
    }

    pub(super) fn panel_bar(&self, tab: &'static str, cx: &Context<Self>) -> Div {
        let shown = self.panels(cx).filter(|p| p.tab || p.id == tab).map(|panel| {
            segment(
                SharedString::from(format!("tab-{}", panel.id)),
                panel.name,
                tab == panel.id,
                cx,
            )
            .tooltip(tip(panel.tip))
            .flex_1()
            .px(px(4.))
            .on_click(cx.listener(|this, _, window, cx| {
                if this.here.read(cx).tab != Some(panel.id) {
                    this.toggle(panel.id, window, cx);
                }
            }))
        });
        let track = div()
            .flex()
            .flex_1()
            .min_w_0()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(10.))
            .sunk(cx)
            .children(shown);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(52.))
            .px(px(10.))
            .child(track)
            .child(
                icon_button("close-panel", Icon::Close, "Close panel", cx)
                    .on_click(cx.listener(move |this, _, window, cx| this.toggle(tab, window, cx))),
            )
    }
}
