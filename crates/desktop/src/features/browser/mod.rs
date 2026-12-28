mod agent;
mod film;
mod frame;
mod jars;
mod mark;
mod profiles;
mod view;

use std::collections::BTreeMap;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Entity, Focusable as _, Pixels, Size, Subscription, Window, actions};
use shed_ui_core::web::address;
use shed_ui_core::{BrowserCall, Port, Reply};
use shed_ui_kit::{Field, FieldEvent, Icon};
use shed_ui_web::{Seen, Shot, Store, Web};

use crate::base::feature::{Feature, Key, Panel, keys};
use crate::base::here::{Here, News, Wish, fresh};
use crate::base::part::{Asks, Part, on, open};

const ID: &str = "browser";

actions!(browser, [ToggleBrowser]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[Key::new::<ToggleBrowser>("browser", "Browser", "cmd-shift-b", 11).everywhere::<ToggleBrowser>()],
    panel: Some(Panel {
        id: ID,
        name: "Browser",
        tip: "Browser (⌘⇧B)",
        icon: Icon::Globe,
        rank: 4,
        needs_thread: true,
        needs_git: false,
        tab: true,
    }),
    ..Feature::new(open::<Browser>)
};

struct Leaf {
    id: u64,
    thread: String,
    web: Web,
    seen: Seen,
    zoom: f64,
    frame: Option<frame::Frame>,
    dark: Option<bool>,
    store: Store,
}

/// The browser panel: a few pages for each thread.
pub struct Browser {
    here: Entity<Here>,
    leaves: Vec<Leaf>,
    at: BTreeMap<String, u64>,
    address: Option<Entity<Field>>,
    find: Option<Entity<Field>>,
    ports: Vec<Port>,
    picking: Option<(u64, mark::Aim)>,
    room: Size<Pixels>,
    framing: bool,
    sides: Option<[Entity<Field>; 2]>,
    film: Option<film::Film>,
    looking: bool,
    held: Vec<Subscription>,
}

impl Asks for Browser {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Browser {
    const PANEL: &'static str = ID;

    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            here,
            leaves: Vec::new(),
            at: BTreeMap::new(),
            address: None,
            find: None,
            ports: Vec::new(),
            picking: None,
            room: Size::default(),
            framing: false,
            sides: None,
            film: None,
            looking: false,
            held: Vec::new(),
        }
    }

    fn panel(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.pane(cx).into_any_element()
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Shown(ID) => self.enter(window, cx),
            News::Synced(_) => self.take_jobs(window, cx),
            News::Stale(ID) => self.load_ports(window, cx),
            News::Address(url) => {
                if self.here.read(cx).tab != Some(ID) {
                    self.wish(Wish::Panel(ID), cx);
                }
                self.browse(url, window, cx);
            }
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        on::<_, ToggleBrowser>(root, this, |this, _, cx| this.wish(Wish::Panel(ID), cx))
    }
}

impl Browser {
    fn leaf_mut(&mut self, id: u64) -> Option<&mut Leaf> {
        self.leaves.iter_mut().find(|l| l.id == id)
    }

    fn shown(&self, thread: &str) -> Option<&Leaf> {
        let at = self.at.get(thread);
        self.leaves.iter().find(|l| Some(&l.id) == at)
    }

    fn current(&mut self, cx: &App) -> Option<&mut Leaf> {
        let id = self.leaf(cx)?.id;
        self.leaf_mut(id)
    }

    fn leaf(&self, cx: &App) -> Option<&Leaf> {
        self.shown(self.here.read(cx).thread_id()?)
    }

    pub(super) fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.address.is_none() {
            let field = cx.new(|cx| Field::new("Address, port or search", cx));
            let held = cx.subscribe_in(&field, window, |this, field, event, window, cx| {
                if *event == FieldEvent::Submit {
                    let typed = field.read(cx).text().to_owned();
                    this.browse(&typed, window, cx);
                }
            });
            self.held.push(held);
            self.address = Some(field);
        }
        self.load_ports(window, cx);
        self.show_address(cx);
        if self.leaf(cx).is_none() {
            self.focus_address(window, cx);
        }
        self.look(window, cx);
    }

    fn focus_address(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = &self.address {
            field.update(cx, Field::select_all);
            let handle = field.focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    fn show_address(&self, cx: &mut Context<Self>) {
        let url = self.leaf(cx).map_or_default(|l| l.seen.url.clone());
        if let Some(field) = &self.address
            && field.read(cx).text() != url
        {
            field.update(cx, |f, cx| f.set(url, cx));
        }
    }

    pub(super) fn load_ports(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(thread) = self.thread_id(cx) else {
            return;
        };
        self.ask(BrowserCall::Ports { thread }, window, cx, |this, reply, _, _| {
            if let Reply::Ports { ports } = reply {
                this.ports = ports;
            }
        });
    }

    fn stop_port(&self, port: u16, window: &Window, cx: &mut Context<Self>) {
        let Some(thread) = self.thread_id(cx) else {
            return;
        };
        self.ask(
            BrowserCall::Stop { thread, port },
            window,
            cx,
            move |this, _, window, cx| {
                this.notice(format!("Stopped the server on {port}"), false, cx);
                this.load_ports(window, cx);
            },
        );
    }

    fn look(&mut self, window: &Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.looking, true) {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
                match this.update_in(cx, Self::look_once) {
                    Ok(true) => {}
                    _ => return,
                }
            }
        })
        .detach();
    }

    fn look_once(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.here.read(cx).tab != Some(ID) {
            self.looking = false;
            return false;
        }
        let shown = self.leaf(cx).map(|l| l.id);
        let mut moved = false;
        for leaf in &mut self.leaves {
            let seen = leaf.web.seen();
            if seen != leaf.seen {
                moved |= Some(leaf.id) == shown && seen.url != leaf.seen.url;
                leaf.seen = seen;
                cx.notify();
            }
        }
        if moved {
            self.show_address(cx);
        }
        self.look_for_pick(window, cx);
        true
    }

    pub(super) fn browse(&mut self, typed: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(url), Some(thread)) = (address(typed), self.thread_id(cx)) else {
            return;
        };
        if self.leaf(cx).is_none() && !self.add_leaf(&thread, window, cx) {
            self.notice("This window cannot show web pages", true, cx);
            return;
        }
        if let Some(leaf) = self.leaf(cx) {
            leaf.web.load(&url);
            let handle = leaf.web.element().focus_handle(cx);
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    fn add_leaf(&mut self, thread: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let store = self.kept(cx).store();
        let Some(web) = Web::new(&store, window, cx) else {
            return false;
        };
        let shown = web.element();
        let features = self.here.read(cx).features;
        for reserve in keys(features).iter().filter_map(|k| k.reserve) {
            reserve(&shown);
        }
        shown.set_background(gpui::white(), cx);
        let id = fresh();
        self.at.insert(thread.to_owned(), id);
        self.leaves.push(Leaf {
            id,
            thread: thread.to_owned(),
            web,
            seen: Seen::default(),
            zoom: 1.,
            frame: None,
            dark: None,
            store,
        });
        true
    }

    fn close_leaf(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.leaves.retain(|l| l.id != id);
        if let Some(thread) = self.thread_id(cx) {
            match self.leaves.iter().rfind(|l| l.thread == thread) {
                Some(next) => self.at.insert(thread, next.id),
                None => self.at.remove(&thread),
            };
        }
        self.show_address(cx);
        if self.leaf(cx).is_none() {
            self.focus_address(window, cx);
        }
        cx.notify();
    }

    fn new_leaf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(thread) = self.thread_id(cx) {
            self.at.remove(&thread);
        }
        self.load_ports(window, cx);
        self.show_address(cx);
        self.focus_address(window, cx);
        cx.notify();
    }

    fn picture_leaf(&self, window: &Window, cx: &mut Context<Self>) {
        let Some(leaf) = self.leaf(cx) else { return };
        let this = cx.weak_entity();
        let mut cx = window.to_async(cx);
        leaf.web.picture(Shot::Whole, move |png| {
            this.update_in(&mut cx, |this, _, cx| match png {
                Some(png) => this.tell_all(News::Picture("Page.png".into(), png), cx),
                None => this.notice("The page gave no picture", true, cx),
            })
            .ok();
        });
    }

    fn zoom_leaf(&mut self, by: f64, cx: &mut Context<Self>) {
        let room = self.room;
        if let Some(leaf) = self.current(cx) {
            leaf.zoom = if by == 0. { 1. } else { (leaf.zoom + by).clamp(0.5, 3.) };
            leaf.fit(room);
        }
        cx.notify();
    }

    fn find_in_leaf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| Field::new("Find on the page", cx));
        let held = cx.subscribe_in(&field, window, |this, field, event, _, cx| match event {
            FieldEvent::Submit | FieldEvent::Changed => {
                let text = field.read(cx).text().to_owned();
                if let Some(leaf) = this.leaf(cx).filter(|_| !text.is_empty()) {
                    leaf.web.find(&text, false, |_| ());
                }
            }
            FieldEvent::Escape => {
                this.find = None;
                cx.notify();
            }
            _ => {}
        });
        let handle = field.focus_handle(cx);
        self.held.push(held);
        self.find = Some(field);
        window.focus(&handle, cx);
        cx.notify();
    }
}
