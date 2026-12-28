use std::collections::HashMap;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Entity, Stateful, SystemNotification, Window, div, px};
use serde::{Deserialize, Serialize};
use shed_ui_core::{Glyph, Status, Thread};
use shed_ui_kit::{Kind, button, switch};

use crate::base::feature::{Feature, Page};
use crate::base::here::{Here, News};
use crate::base::look::{card, line};
use crate::base::part::{Asks, Part, Slot, open};
use crate::base::stops::NOTICES;

const ID: &str = "alerts";

pub(crate) const FEATURE: Feature = Feature {
    pages: &[Page::new("Notices on this Mac", Glyph::Alert, NOTICES, 3)
        .about("When a thread needs you, breaks or is done")
        .words("notifications alert approval finished")],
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

impl Own {
    fn tells(&self, now: Status) -> bool {
        match now {
            Status::Approval => self.tell_asks,
            Status::Failed => self.tell_asks || self.tell_done,
            _ => self.tell_done,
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
        matches!(slot, Slot::Notices) || matches!(slot, Slot::Page(place) if place == NOTICES)
    }

    fn slot(&mut self, slot: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match slot {
            Slot::Notices => self.switches(Some(test(cx)), cx).into_any_element(),
            _ => self.page(cx).into_any_element(),
        })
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

fn test(cx: &Context<Alerts>) -> Stateful<Div> {
    button("tell-test", "Send one", Kind::Outline, cx).on_click(cx.listener(|_, _, _, cx| try_alert(cx)))
}

impl Alerts {
    fn announce(&self, before: &[Thread], cx: &App) {
        let was: HashMap<&str, &Thread> = before.iter().map(|x| (x.id.as_str(), x)).collect();
        for thread in &self.here.read(cx).snap.threads {
            let Some(was) = was.get(thread.id.as_str()) else {
                continue;
            };
            let Some(text) = thread.news(was.status) else {
                continue;
            };
            if self.own.tells(thread.status) {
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

    fn switches(&self, test: Option<Stateful<Div>>, cx: &Context<Self>) -> Div {
        let (done, asks) = (self.own.tell_done, self.own.tell_asks);
        let done_switch = switch("tell-done", "Also when work is done", done, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.set(|own| own.tell_done = !done, cx)));
        let asks_switch = switch("tell-asks", "Notices on this Mac", asks, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.set(|own| own.tell_asks = !asks, cx)));
        let asks = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .children(test)
            .child(asks_switch);
        div()
            .child(line(
                "Notices on this Mac",
                "When a thread needs you or breaks",
                asks,
                cx,
            ))
            .child(line(
                "Also when work is done",
                "Both only while another app is in front",
                done_switch,
                cx,
            ))
    }

    fn page(&self, cx: &Context<Self>) -> Div {
        let about = "See how a notice looks. macOS asks for permission the first time.";
        card(cx)
            .child(self.switches(None, cx))
            .child(line("Test", about, test(cx), cx).border_b_0())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_breaks_is_told_with_either_switch() {
        let own = |tell_asks, tell_done| Own { tell_done, tell_asks };
        let told = |own: Own| [Status::Approval, Status::Failed, Status::Idle].map(|s| own.tells(s));
        assert_eq!(told(own(true, false)), [true, true, false]);
        assert_eq!(told(own(false, true)), [false, true, true]);
        assert_eq!(told(own(false, false)), [false; 3]);
    }
}
