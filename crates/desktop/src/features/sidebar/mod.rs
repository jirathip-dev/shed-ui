mod dialogs;
mod menu;
mod view;

use std::collections::BTreeSet;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, Focusable as _, KeyDownEvent, Subscription, Window, actions};
use shed_ui_core::Thread;
use shed_ui_kit::{Field, FieldEvent, Icon};

use crate::base::feature::{Feature, Key, Offer};
use crate::base::here::{Here, News, View};
use crate::base::part::{Asks, Part, Slot, on, open};

actions!(sidebar, [NewThread, Search, ToggleSidebar, Next, Previous]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[
        Key::new::<NewThread>("new", "New thread", "cmd-n", 1)
            .item("File", 10, "New Thread")
            .everywhere::<NewThread>(),
        Key::new::<Search>("search", "Search threads", "cmd-shift-f", 5).item("View", 12, "Search Threads"),
        Key::new::<ToggleSidebar>("sidebar", "Show or hide the sidebar", "cmd-b", 6)
            .item("View", 20, "Sidebar")
            .everywhere::<ToggleSidebar>(),
        Key::new::<Next>("next", "Next thread", "cmd-shift-]", 18).item("View", 40, "Next Thread"),
        Key::new::<Previous>("previous", "Previous thread", "cmd-shift-[", 19).item("View", 41, "Previous Thread"),
    ],
    offers: &[
        Offer::new::<NewThread>("New thread", Icon::Compose, 1),
        Offer::new::<ToggleSidebar>("Toggle sidebar", Icon::Sidebar, 7),
    ],
    ..Feature::new(open::<Sidebar>)
};

/// The list of threads and pages.
pub struct Sidebar {
    here: Entity<Here>,
    search: Entity<Field>,
    unfolded: BTreeSet<&'static str>,
    _held: Subscription,
}

impl Asks for Sidebar {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Sidebar {
    fn new(here: Entity<Here>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| Field::new("Search threads", cx));
        let held = cx.subscribe_in(&search, window, |this, _, event, _, cx| {
            if *event == FieldEvent::Changed {
                this.resection(cx);
            }
        });
        Self {
            here,
            search,
            unfolded: BTreeSet::from(["Working"]),
            _held: held,
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Sidebar)
    }

    fn slot(&mut self, _: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(self.body(cx).into_any_element())
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Synced(_) => self.resection(cx),
            News::Search => self.find(window, cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, NewThread>(root, this, |this, _, cx| this.new_thread(cx));
        let root = on::<_, Search>(root, this, |this, window, cx| this.find(window, cx));
        let root = on::<_, ToggleSidebar>(root, this, |this, _, cx| {
            this.set_prefs(|p| p.sidebar_open = !p.sidebar_open, cx);
        });
        let root = on::<_, Next>(root, this, |this, _, cx| this.step(true, cx));
        let root = on::<_, Previous>(root, this, |this, _, cx| this.step(false, cx));
        let this = this.clone();
        root.on_key_down(move |event: &KeyDownEvent, _, cx| {
            let key = &event.keystroke;
            let bare = !(key.modifiers.shift || key.modifiers.alt || key.modifiers.control);
            let digit = key.key.parse::<usize>().ok().and_then(|d| d.checked_sub(1));
            if let Some(at) = digit.filter(|_| key.modifiers.platform && bare) {
                this.update(cx, |this, cx| this.jump(at, cx));
            }
        })
    }
}

impl Sidebar {
    fn find(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_prefs(|p| p.sidebar_open = true, cx);
        let handle = self.search.focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn resection(&self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text().to_owned();
        self.here.update(cx, |here, cx| {
            if let Some(session) = &here.session {
                here.sections = session.store().sections(&query, here.filter.as_deref());
            }
            cx.notify();
        });
    }

    fn new_thread(&self, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        let own = here.open.as_ref().and_then(|o| o.thread.project.clone());
        let project = own
            .or_else(|| here.filter.clone())
            .or_else(|| here.snap.projects.last().map(|p| p.id.clone()));
        self.show(View::Draft(project), cx);
    }

    fn step(&self, down: bool, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        let s = &here.sections;
        let all: Vec<&Thread> = s
            .open
            .iter()
            .chain(&s.working)
            .chain(&s.settled)
            .chain(&s.snoozed)
            .collect();
        let at = all.iter().position(|t| Some(t.id.as_str()) == here.thread_id());
        let to = match (at, down) {
            (None, _) => Some(0),
            (Some(i), true) => Some(i + 1),
            (Some(i), false) => i.checked_sub(1),
        };
        if let Some(thread) = to.and_then(|i| all.get(i)) {
            let id = thread.id.clone();
            self.show(View::Thread(id), cx);
        }
    }

    fn jump(&self, at: usize, cx: &mut Context<Self>) {
        let s = &self.here.read(cx).sections;
        let id = s.open.iter().chain(&s.working).nth(at).map(|x| x.id.clone());
        if let Some(id) = id {
            self.show(View::Thread(id), cx);
        }
    }
}
