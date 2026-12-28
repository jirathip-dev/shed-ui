use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, div, px};
use shed_ui_core::fleet::{ANY, HERE};
use shed_ui_kit::{Icon, Side, item, menu, menu_label, rule};

use super::Composer;
use crate::base::part::Asks;

impl Composer {
    pub(super) fn goal(&self, cx: &gpui::App) -> Option<String> {
        let here = self.here.read(cx);
        let chosen = self.on.as_deref();
        let goal = here.snap.fleet.goal(chosen);
        goal.filter(|g| g != ANY || self.place(cx).is_some() && self.joining.is_none())
    }

    pub(super) fn fleet_picker(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let here = self.here.read(cx);
        if here.open.is_some() || here.snap.fleet.computers.is_empty() {
            return None;
        }
        let fleet = &here.snap.fleet;
        let label = match self.goal(cx).as_deref() {
            None => format!("on {}", here.snap.host),
            Some(ANY) => "where there is room".to_owned(),
            goal => format!("on {}", fleet.called(goal)),
        };
        let menu = |cx: &Context<Self>| self.fleet_menu(cx);
        let at = ("computer", Side::BelowLeft);
        Some(self.picker("pick-computer", Icon::Machine, label, at, menu, cx))
    }

    fn fleet_menu(&self, cx: &Context<Self>) -> Div {
        let fleet = &self.here.read(cx).snap.fleet;
        let now = self.goal(cx);
        let row = |id: &str, name: String, on: bool| {
            let id = id.to_owned();
            item(format!("on-{id}"), Some(Icon::Machine), name, on, cx).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.no_menu(cx);
                    this.on = Some(id.clone()).filter(|id| id != ANY);
                    this.focus(window, cx);
                    cx.notify();
                },
            ))
        };
        let shared = fleet.spread && self.place(cx).is_some();
        let any = shared.then(|| {
            div()
                .child(row(ANY, fleet.called(Some(ANY)), now.as_deref() == Some(ANY)))
                .child(div().py(px(4.)).child(rule(cx)))
        });
        let others = fleet.computers.iter();
        menu(260., cx)
            .child(menu_label("Where it runs", cx))
            .children(any)
            .child(row(HERE, self.here.read(cx).snap.host.clone(), now.is_none()))
            .children(others.map(|c| row(&c.id, c.name.clone(), now.as_ref() == Some(&c.id))))
    }
}
