use std::rc::Rc;

use gpui::{Action, App, Entity, NativeView, Window};
use shed_ui_core::Glyph;
use shed_ui_core::page::Stop;
use shed_ui_kit::Icon;

use crate::base::here::Here;
use crate::base::part::Fitted;

type Make = fn() -> Box<dyn Action>;

/// All that a feature adds to the window. Lists put entries in the order of their rank.
pub struct Feature {
    pub keys: &'static [Key],
    pub offers: &'static [Offer],
    pub pages: &'static [Page],
    pub panel: Option<Panel>,
    pub slashes: &'static [Slash],
    pub open: fn(&Entity<Here>, &mut Window, &mut App) -> Rc<dyn Fitted>,
}

impl Feature {
    /// A feature that only fills places in the window.
    pub const fn new(open: fn(&Entity<Here>, &mut Window, &mut App) -> Rc<dyn Fitted>) -> Self {
        Self {
            keys: &[],
            offers: &[],
            pages: &[],
            panel: None,
            slashes: &[],
            open,
        }
    }
}

/// A shortcut a person can change.
pub struct Key {
    pub id: &'static str,
    pub name: &'static str,
    pub usual: &'static str,
    pub rank: u8,
    pub action: Make,
    pub item: Option<Item>,
    /// Works while a web page has the keyboard.
    pub reserve: Option<fn(&NativeView)>,
}

/// Where a shortcut is in the menu bar. Each ten ranks are a group.
#[derive(Clone, Copy)]
pub struct Item {
    pub menu: &'static str,
    pub rank: u8,
    pub name: &'static str,
}

impl Key {
    pub const fn new<A: Action + Default>(id: &'static str, name: &'static str, usual: &'static str, rank: u8) -> Self {
        Self {
            id,
            name,
            usual,
            rank,
            action: || Box::new(A::default()),
            item: None,
            reserve: None,
        }
    }

    pub const fn item(mut self, menu: &'static str, rank: u8, name: &'static str) -> Self {
        self.item = Some(Item { menu, rank, name });
        self
    }

    pub const fn everywhere<A: Action>(mut self) -> Self {
        self.reserve = Some(NativeView::reserve_action::<A>);
        self
    }
}

/// An action that Search finds.
pub struct Offer {
    pub name: &'static str,
    pub icon: Icon,
    pub rank: u8,
    pub needs_thread: bool,
    pub action: Make,
}

impl Offer {
    pub const fn new<A: Action + Default>(name: &'static str, icon: Icon, rank: u8) -> Self {
        Self {
            name,
            icon,
            rank,
            needs_thread: false,
            action: || Box::new(A::default()),
        }
    }

    pub(crate) const fn in_thread(mut self) -> Self {
        self.needs_thread = true;
        self
    }
}

/// A command a thread's prompt can start with. The feature hears it as `News::Slash`.
pub struct Slash {
    pub name: &'static str,
    pub about: &'static str,
}

/// A settings page of this app.
pub struct Page {
    pub rank: u8,
    pub stop: Stop,
}

impl Page {
    pub const fn new(name: &'static str, glyph: Glyph, place: &'static str, rank: u8) -> Self {
        let stop = Stop::new("This Mac", name, glyph, place);
        Self { rank, stop }
    }

    pub const fn about(mut self, about: &'static str) -> Self {
        self.stop.about = about;
        self
    }

    /// What else a search finds it by.
    pub const fn words(mut self, words: &'static str) -> Self {
        self.stop.words = words;
        self
    }

    pub const fn within(mut self, group: &'static str) -> Self {
        self.stop.group = group;
        self
    }
}

/// A panel beside the main area.
#[derive(Clone, Copy)]
pub struct Panel {
    pub id: &'static str,
    pub name: &'static str,
    pub tip: &'static str,
    pub icon: Icon,
    pub rank: u8,
    pub needs_thread: bool,
    pub needs_git: bool,
    /// One of the tabs that are always there; the others are in the menu of the thread.
    pub tab: bool,
}

fn ranked<T, K: Ord>(all: impl Iterator<Item = &'static T>, rank: fn(&T) -> K) -> Vec<&'static T> {
    let mut all: Vec<_> = all.collect();
    all.sort_by_key(|x| rank(x));
    all
}

pub fn keys(features: &'static [Feature]) -> Vec<&'static Key> {
    ranked(features.iter().flat_map(|f| f.keys), |k| (k.rank, k.id))
}

pub(crate) fn offers(features: &'static [Feature]) -> Vec<&'static Offer> {
    ranked(features.iter().flat_map(|f| f.offers), |o| (o.rank, o.name))
}

pub(crate) fn panels(features: &'static [Feature]) -> Vec<&'static Panel> {
    ranked(features.iter().filter_map(|f| f.panel.as_ref()), |p| (p.rank, p.id))
}

pub(crate) fn slashes(features: &'static [Feature]) -> impl Iterator<Item = &'static Slash> {
    features.iter().flat_map(|f| f.slashes)
}

/// The settings pages of this app.
pub fn pages(features: &'static [Feature]) -> impl Iterator<Item = &'static Stop> {
    let pages = ranked(features.iter().flat_map(|f| f.pages), |p| (p.rank, p.stop.name));
    pages.into_iter().map(|p| &p.stop)
}
