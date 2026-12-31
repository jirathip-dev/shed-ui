mod carry;
mod computers;
mod dialogs;
mod folders;
mod glance;
mod groups;
mod lines;
mod list;
mod menu;
mod nap;
mod place;
mod places;
mod relocate;
mod row;
mod undo;
mod view;

use std::collections::BTreeSet;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, FocusHandle, Focusable as _, KeyDownEvent, Subscription, Task, WeakEntity,
    Window, actions, px,
};
use serde::{Deserialize, Serialize};
use shed_ui_client::Link;
use shed_ui_core::needs::NeedYou;
use shed_ui_core::{Computers, ListOrder, ListPart, Named, Project, Reach, Thread};
use shed_ui_kit::{Field, FieldEvent, Icon, Reel};

use crate::base::apart::own_window;
use crate::base::carried::Carried;
use crate::base::feature::{Feature, Key, Offer};
use crate::base::here::{Here, News, View};
use crate::base::part::{Asks, Part, Slot, on, open};
use computers::view_of;
use groups::Renaming;
use lines::{Folds, Line};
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
        ByState,
        ByProject,
        NewestFirst,
        ShowDetails,
        ShowList,
        PickPlace
    ]
);

const ID: &str = "sidebar";
const ROW: f32 = 54.;
const TICK: Duration = Duration::from_secs(20);

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    folds: Folds,
    order: Option<ListOrder>,
    only: Option<String>,
    #[serde(skip_serializing)]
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
        Key::new::<ShowList>("list", "Go to the list of threads", "cmd-shift-l", 62).item(
            "View",
            13,
            "List of Threads",
        ),
        Key::new::<PickPlace>("place", "Put the thread in a group, or move it", "cmd-alt-g", 62).item(
            "View",
            48,
            "Put in a Group…",
        ),
        Key::new::<Undo>("undo-move", "Take back what moved a thread", "cmd-z", 60),
    ],
    offers: &[
        Offer::new::<NewThread>("New thread", Icon::Compose, 1),
        Offer::new::<NewAlone>("New thread without a project", Icon::Compose, 1),
        Offer::new::<ByState>("List threads by state", Icon::Folder, 7),
        Offer::new::<ByProject>("List threads by project", Icon::Folder, 7),
        Offer::new::<NewestFirst>("List the newest threads first", Icon::Folder, 7),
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
    own: Own,
    parts: Vec<ListPart>,
    lines: Vec<Line>,
    needs: Option<NeedYou>,
    more_threads: Option<String>,
    computers: Computers,
    station: Option<usize>,
    projects: Vec<Project>,
    choices: Vec<Named>,
    reel: Reel,
    focus: FocusHandle,
    in_list: bool,
    cursor: Option<String>,
    carrying: Option<WeakEntity<Carried>>,
    renaming: Option<Renaming>,
    fixed: Option<(String, BTreeSet<String>)>,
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
            parts: Vec::new(),
            lines: Vec::new(),
            needs: None,
            more_threads: None,
            computers: Computers::default(),
            station: None,
            projects: Vec::new(),
            choices: Vec::new(),
            reel: Reel::new(px(ROW)),
            focus: cx.focus_handle(),
            in_list: false,
            cursor: None,
            carrying: None,
            renaming: None,
            fixed: None,
            _held: held,
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Sidebar)
    }

    fn slot(&mut self, _: &Slot, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.in_list = self.focus.is_focused(window);
        self.tall = f32::from(window.viewport_size().height);
        if cfg!(feature = "shots") {
            self.note_spots(cx);
        }
        Some(self.body(cx).into_any_element())
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Synced(synced) if synced.before.is_some() || synced.relinked => {
                self.resection(cx);
                self.write_name(window, cx);
            }
            News::Undo => self.undo(window, cx),
            News::Next => self.onward(cx),
            News::Search => self.find(window, cx),
            News::Entered => {
                self.unpoint(cx);
                self.relist(cx);
                if let Some(id) = self.current(cx) {
                    self.reel.reveal(&format!("thread/{id}"));
                }
            }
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
        let root = on::<_, ByProject>(root, this, |this, _, cx| this.set_order(ListOrder::Project, cx));
        let root = on::<_, ByState>(root, this, |this, _, cx| this.set_order(ListOrder::State, cx));
        let root = on::<_, NewestFirst>(root, this, |this, _, cx| this.set_order(ListOrder::Newest, cx));
        let root = on::<_, ShowList>(root, this, Self::show_list);
        let root = on::<_, PickPlace>(root, this, |this, window, cx| this.choose_place(window, cx));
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
        window.blur(cx);
        cx.notify();
    }

    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.seeking = true;
        self.set_prefs(|p| p.sidebar_open = true, cx);
        let handle = self.search.focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn resection(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text().to_owned();
        let order = self.order();
        let here = self.here.read(cx);
        self.computers = Computers::of(&here.snap);
        if here.link == Link::Online && self.computers.all.iter().all(|s| Some(&s.id) != self.own.only.as_ref()) {
            self.own.only = None;
        }
        let reach = self.reach();
        self.more_threads = here.snap.more_threads(&reach);
        self.projects = here.snap.projects_of(&Reach::All);
        self.choices = here.snap.project_choices(&reach);
        let known = |id: &String| self.choices.iter().any(|p| p.id == *id);
        if here.link == Link::Online && !here.filter.as_ref().is_none_or(known) {
            self.here.update(cx, |here, _| here.filter = None);
        }
        let here = self.here.read(cx);
        let parts = here.session.as_ref().map(|session| {
            let store = session.store();
            let parts = store.parts(&reach, &query, here.filter.as_deref(), order);
            (parts, store.need_you(&reach))
        });
        let (parts, needs) = parts.unzip();
        (self.parts, self.needs) = (parts.unwrap_or_default(), needs);
        self.relist(cx);
    }

    fn new_thread(&self, cx: &mut Context<Self>) {
        let project = self.here.read(cx).next_project();
        self.show(View::Draft(project), cx);
    }

    fn beside(&self, down: bool, cx: &Context<Self>) -> Option<View> {
        let here = self.here.read(cx);
        let all: Vec<&Thread> = self.listed().filter(|t| own_window(&t.id, cx).is_none()).collect();
        let at = all.iter().position(|t| view_of(t) == *here.view());
        let to = match (at, down) {
            (None, _) => Some(0),
            (Some(i), true) => Some(i + 1),
            (Some(i), false) => i.checked_sub(1),
        };
        to.and_then(|i| all.get(i)).map(|t| view_of(t))
    }

    fn step(&self, down: bool, cx: &mut Context<Self>) {
        if let Some(view) = self.beside(down, cx) {
            self.show(view, cx);
        }
    }

    fn onward(&self, cx: &mut Context<Self>) {
        match self.beside(true, cx) {
            Some(view) => self.show(view, cx),
            None => self.new_thread(cx),
        }
    }

    fn jump(&self, at: usize, cx: &mut Context<Self>) {
        let mut open = self.in_sight().filter(|t| !t.settled && t.snoozed.is_none());
        if let Some(view) = open.nth(at).map(view_of) {
            self.show(view, cx);
        }
    }
}
