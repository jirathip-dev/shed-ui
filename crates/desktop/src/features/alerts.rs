use std::collections::HashMap;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Entity, SystemNotification, Window};
use serde::{Deserialize, Serialize};
use shed_ui_core::{Glyph, Status, Thread};
use shed_ui_kit::{Kind, button, switch};

use crate::base::feature::{Feature, Page};
use crate::base::here::{Here, News};
use crate::base::look::{card, line};
use crate::base::part::{Asks, Part, Slot, open};

const ID: &str = "alerts";
const PLACE: &str = "app/notifications";

pub(crate) const FEATURE: Feature = Feature {
    pages: &[Page::new("Notifications", Glyph::Alert, PLACE, 3)],
    ..Feature::new(open::<Alerts>)
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    tell_done: bool,
    tell_asks: bool,
}

impl Default for Own {
    fn default() -> Self {
        Self {
            tell_done: true,
            tell_asks: true,
        }
    }
}

/// Notifications about threads while another app is in front.
pub struct Alerts {
    here: Entity<Here>,
    own: Own,
}

impl Asks for Alerts {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Alerts {
    fn new(here: Entity<Here>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let own = here.read(cx).prefs.own(ID);
        Self { here, own }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Page(place) if place == PLACE)
    }

    fn slot(&mut self, _: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(self.notifications(cx).into_any_element())
    }

    fn hear(&mut self, news: &News, _: &mut Window, cx: &mut Context<Self>) {
        if let News::Synced(synced) = news
            && let Some(before) = &synced.before
            && cx.active_window().is_none()
            && self.here.read(cx).alone.is_none()
        {
            self.announce(&before.threads, cx);
        }
    }
}

fn try_alert(cx: &App) {
    cx.show_system_notification(SystemNotification {
        tag: "test".into(),
        title: "shed-ui".into(),
        body: "This is how a finished thread looks.".into(),
        actions: Vec::new(),
    });
}

impl Alerts {
    fn announce(&self, before: &[Thread], cx: &App) {
        let was: HashMap<&str, &Thread> = before.iter().map(|x| (x.id.as_str(), x)).collect();
        for thread in &self.here.read(cx).snap.threads {
            let Some(was) = was.get(thread.id.as_str()) else {
                continue;
            };
            let wrote = thread.guest_wrote(was.guest);
            let wrote_so = wrote.then_some("A guest wrote");
            let Some(text) = wrote_so.or_else(|| thread.news(was.status)) else {
                continue;
            };
            let asks = wrote || thread.status == Status::Approval;
            if (asks && self.own.tell_asks) || (!asks && self.own.tell_done) {
                cx.show_system_notification(SystemNotification {
                    tag: thread.id.clone().into(),
                    title: thread.title.clone().into(),
                    body: text.into(),
                    actions: Vec::new(),
                });
            }
        }
    }

    fn set(&mut self, change: impl FnOnce(&mut Own), cx: &mut Context<Self>) {
        change(&mut self.own);
        self.remember(ID, &self.own, cx);
    }

    fn notifications(&self, cx: &Context<Self>) -> Div {
        let (done, asks) = (self.own.tell_done, self.own.tell_asks);
        let done_switch = switch("tell-done", "When a thread finishes", done, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.set(|own| own.tell_done = !done, cx)));
        let asks_switch = switch("tell-asks", "When a thread asks for approval", asks, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.set(|own| own.tell_asks = !asks, cx)));
        let test =
            button("tell-test", "Send one", Kind::Outline, cx).on_click(cx.listener(|_, _, _, cx| try_alert(cx)));
        card(cx)
            .child(line(
                "When a thread finishes",
                "Only while another app is in front.",
                done_switch,
                cx,
            ))
            .child(line(
                "When a thread asks for approval",
                "Only while another app is in front.",
                asks_switch,
                cx,
            ))
            .child(line("Test", "macOS asks for permission the first time.", test, cx).border_b_0())
    }
}
