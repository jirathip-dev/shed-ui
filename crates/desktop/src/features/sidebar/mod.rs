mod dialogs;
mod folders;
mod glance;
mod menu;
mod nap;
mod places;
mod relocate;
mod row;
mod shelf;
mod undo;
mod view;

use std::collections::BTreeSet;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, Focusable as _, KeyDownEvent, Subscription, Task, Window, actions};
use serde::{Deserialize, Serialize};
use shed_ui_kit::{Field, FieldEvent, Icon};

use crate::base::apart::own_window;
use crate::base::feature::{Feature, Key, Offer};
use crate::base::here::{Here, News, View};
use crate::base::part::{Asks, Part, Slot, fill, on, open};
use undo::Moved;

actions!(
    sidebar,
    [
        NewThread,
        Search,
        ToggleSidebar,
        NewAlone,
        Next,
        Previous,
        Undo,
        ByProject,
        ShowDetails
    ]
);

const ID: &str = "sidebar";
const TICK: Duration = Duration::from_secs(20);

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    turned: BTreeSet<String>,
    by_project: bool,
}

pub(crate) const FEATURE: Feature = Feature {
    keys: &[
        Key::new::<NewThread>("new", "New thread", "cmd-n", 1)
            .item("File", 10, "New Thread")
            .everywhere::<NewThread>(),
        Key::new::<NewAlone>("new-alone", "New thread without a project", "cmd-alt-n", 61).item(
            "File",
            11,
            "New Thread Without a Project",
        ),
        Key::new::<Search>("search", "Search threads", "cmd-shift-f", 5).item("View", 12, "Search Threads"),
        Key::new::<ToggleSidebar>("sidebar", "Show or hide the sidebar", "cmd-b", 6)
            .item("View", 20, "Sidebar")
            .everywhere::<ToggleSidebar>(),
        Key::new::<Next>("next", "Next thread", "cmd-shift-]", 18).item("View", 40, "Next Thread"),
        Key::new::<Previous>("previous", "Previous thread", "cmd-shift-[", 19).item("View", 41, "Previous Thread"),
        Key::new::<ShowDetails>("glance", "Show or hide the details of the thread's row", "cmd-i", 62).item(
            "View",
            42,
            "Details of the Row",
        ),
        Key::new::<Undo>("undo-move", "Take back what moved a thread", "cmd-z", 60),
    ],
    offers: &[
        Offer::new::<NewThread>("New thread", Icon::Compose, 1),
        Offer::new::<NewAlone>("New thread without a project", Icon::Compose, 1),
        Offer::new::<ByProject>("Group threads by project, or not", Icon::Folder, 7),
        Offer::new::<ToggleSidebar>("Toggle sidebar", Icon::Sidebar, 7),
    ],
    ..Feature::new(open::<Sidebar>)
};

/// The list of threads and pages.
pub struct Sidebar {
    here: Entity<Here>,
    search: Entity<Field>,
    seeking: bool,
    tall: f32,
    pointed: Option<String>,
    pointing: Option<(String, Task<()>)>,
    unfolded: BTreeSet<&'static str>,
    own: Own,
    picked: BTreeSet<String>,
    moved: Vec<Moved>,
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
        let held = cx.subscribe_in(&search, window, |this, _, event, window, cx| match event {
            FieldEvent::Changed => this.resection(cx),
            FieldEvent::Escape => this.sought(window, cx),
            _ => {}
        });
        Self::tick(&here, cx);
        let own = here.read(cx).prefs.own(ID);
        Self {
            here,
            own,
            picked: BTreeSet::new(),
            moved: Vec::new(),
            search,
            seeking: false,
            tall: 0.,
            pointed: None,
            pointing: None,
            unfolded: BTreeSet::from(["Working"]),
            _held: held,
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Sidebar)
    }

    fn slot(&mut self, _: &Slot, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.tall = f32::from(window.viewport_size().height);
        let foot = fill(&self.here, &Slot::SidebarFoot, window, cx);
        Some(self.body(foot, cx).into_any_element())
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Synced(_) => self.resection(cx),
            News::Undo => self.undo(window, cx),
            News::Next => self.onward(cx),
            News::Search => self.find(window, cx),
            News::Entered => self.unpoint(cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, NewThread>(root, this, |this, _, cx| this.new_thread(cx));
        let root = on::<_, NewAlone>(root, this, |this, _, cx| this.show(View::Draft(None), cx));
        let root = on::<_, Search>(root, this, |this, _, cx| this.tell_all(News::Search, cx));
        let root = on::<_, ToggleSidebar>(root, this, |this, _, cx| {
            this.set_prefs(|p| p.sidebar_open = !p.sidebar_open, cx);
        });
        let root = on::<_, Next>(root, this, |this, _, cx| this.step(true, cx));
        let root = on::<_, Undo>(root, this, |this, _, cx| this.tell_all(News::Undo, cx));
        let root = on::<_, ByProject>(root, this, |this, _, cx| this.by_project(cx));
        let root = on::<_, ShowDetails>(root, this, |this, _, cx| this.point_here(cx));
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
    fn tick(here: &Entity<Here>, cx: &Context<Self>) {
        let here = here.downgrade();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if here.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn sought(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.seeking = false;
        self.search.update(cx, |field, cx| field.set("", cx));
        self.resection(cx);
        window.blur(cx);
        cx.notify();
    }

    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.seeking = true;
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
        let project = self.here.read(cx).next_project();
        self.show(View::Draft(project), cx);
    }

    fn beside(&self, down: bool, cx: &Context<Self>) -> Option<String> {
        let here = self.here.read(cx);
        let mut all = self.in_order(cx);
        all.retain(|t| own_window(&t.id, cx).is_none());
        let at = all.iter().position(|t| Some(t.id.as_str()) == here.thread_id());
        let to = match (at, down) {
            (None, _) => Some(0),
            (Some(i), true) => Some(i + 1),
            (Some(i), false) => i.checked_sub(1),
        };
        to.and_then(|i| all.get(i)).map(|t| t.id.clone())
    }

    fn step(&self, down: bool, cx: &mut Context<Self>) {
        if let Some(id) = self.beside(down, cx) {
            self.show(View::Thread(id), cx);
        }
    }

    fn onward(&self, cx: &mut Context<Self>) {
        match self.beside(true, cx) {
            Some(id) => self.show(View::Thread(id), cx),
            None => self.new_thread(cx),
        }
    }

    fn jump(&self, at: usize, cx: &mut Context<Self>) {
        let mut all = self.in_order(cx);
        all.retain(|t| !t.settled && t.snoozed.is_none());
        if let Some(thread) = all.get(at) {
            self.show(View::Thread(thread.id.clone()), cx);
        }
    }
}
