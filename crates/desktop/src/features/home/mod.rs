mod view;

use gpui::{AnyElement, App, Context, Div, Entity, Window, actions};
use shed_ui_core::home::Happening;
use shed_ui_core::{Action, Command, PageCall, Reply};
use shed_ui_kit::Icon;

use crate::base::feature::{Feature, Key, Offer};
use crate::base::here::{Here, News, View};
use crate::base::part::{Asks, Part, Slot, on, open};
use crate::base::text::safe;

actions!(home, [OpenHome]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[Key::new::<OpenHome>("home", "Home", "cmd-0", 13).item("View", 29, "Home")],
    offers: &[Offer::new::<OpenHome>("Home", Icon::Home, 1)],
    ..Feature::new(open::<Home>)
};

/// The first screen: what went wrong, what runs and what is done.
pub struct Home {
    here: Entity<Here>,
}

impl Asks for Home {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Home {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Main)
    }

    fn slot(&mut self, _: &Slot, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        (self.here.read(cx).view() == &View::Home).then(|| self.view(window, cx))
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        on::<_, OpenHome>(root, this, |this, _, cx| this.show(View::Home, cx))
    }
}

impl Home {
    fn enter(&self, entry: &Happening, cx: &mut App) {
        if let Some(thread) = &entry.thread {
            self.show(View::Thread(thread.clone()), cx);
        } else if let Some(place) = &entry.place {
            self.go(place.clone(), cx);
        } else if let Some(link) = entry.link.as_ref().filter(|l| safe(l)) {
            cx.open_url(link);
        }
    }

    fn act(&self, action: &Action, window: &Window, cx: &mut Context<Self>) {
        self.no_menu(cx);
        if !action.inputs.is_empty() || action.confirm.is_some() {
            self.tell_all(News::Fill(action.clone(), None), cx);
            return;
        }
        let (act, args) = (action.act.clone(), action.args.clone());
        self.ask(PageCall::Act { act, args }, window, cx, |this, reply, _, cx| {
            if let Reply::Outcome { outcome } = reply
                && let Some(text) = outcome.text
            {
                this.notice(text, false, cx);
            }
        });
    }

    fn send(&self, call: impl Into<Command>, said: &'static str, window: &Window, cx: &mut Context<Self>) {
        self.no_menu(cx);
        self.ask(call, window, cx, move |this, _, _, cx| this.notice(said, false, cx));
    }
}
