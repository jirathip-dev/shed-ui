mod find;
mod picked;
mod rewind;
mod turns;
mod view;

use std::collections::BTreeSet;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, FollowMode, ListAlignment, ListState, Window, WindowId, actions, px,
};
use shed_ui_core::timeline::{Noise, Row};
use shed_ui_kit::Icon;

use crate::base::asks::shorten;
use crate::base::feature::{Feature, Key, Offer};
use crate::base::here::{Here, News};
use crate::base::part::{Asks, Part, Slot, on, open};
use crate::base::text::Parsed;
use find::Find;
use picked::Picked;

actions!(chat, [FindInThread, PromptBefore, PromptAfter]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[
        Key::new::<FindInThread>("find", "Find in the thread", "cmd-f", 3).item("View", 11, "Find in Thread"),
        Key::new::<PromptBefore>("prompt-before", "Your message before this", "cmd-alt-up", 69).item(
            "View",
            46,
            "Previous Prompt",
        ),
        Key::new::<PromptAfter>("prompt-after", "Your next message", "cmd-alt-down", 70).item(
            "View",
            47,
            "Next Prompt",
        ),
    ],
    offers: &[Offer::new::<FindInThread>("Find in thread", Icon::Search, 4).in_thread()],
    ..Feature::new(open::<Chat>)
};

/// The open thread's conversation.
pub struct Chat {
    here: Entity<Here>,
    rows: Vec<Row>,
    list: ListState,
    folds: BTreeSet<u64>,
    parsed: Parsed,
    find: Option<Find>,
    picked: Option<Picked>,
    window: WindowId,
    along: bool,
    aim: Option<(String, u64)>,
    noise: Noise,
    bare: bool,
}

impl Asks for Chat {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Chat {
    fn new(here: Entity<Here>, window: &mut Window, _: &mut Context<Self>) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(600.));
        list.set_follow_mode(FollowMode::Tail);
        Self {
            here,
            rows: Vec::new(),
            list,
            folds: BTreeSet::new(),
            parsed: Parsed::default(),
            find: None,
            picked: None,
            window: window.window_handle().window_id(),
            along: true,
            aim: None,
            noise: Noise::default(),
            bare: false,
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Main)
    }

    fn slot(&mut self, _: &Slot, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.here.read(cx).thread_id()?;
        if self.noise != self.noise(cx) {
            self.rerow(cx);
        }
        Some(self.body(window, cx).into_any_element())
    }

    fn hear(&mut self, news: &News, _: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Leaving => {
                self.end_find(cx);
                self.unpick(cx);
                self.folds.clear();
                self.bare = false;
                self.parsed.clear();
                self.set_rows(Vec::new());
                self.list.set_follow_mode(FollowMode::Tail);
            }
            News::Synced(_) => {
                self.rerow(cx);
                self.find_again(cx);
                self.reach(cx);
            }
            News::Card => {
                self.rerow(cx);
                self.find_again(cx);
                cx.notify();
            }
            News::Reach(thread, item) => {
                self.aim = Some((thread.clone(), *item));
                self.reach(cx);
            }
            News::Along => self.along = true,
            News::Reading(item) if self.along => Self::go_along(*item, cx),
            News::Sent => self.list.scroll_to_end(),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, PromptBefore>(root, this, |this, _, cx| this.turn(false, cx));
        let root = on::<_, PromptAfter>(root, this, |this, _, cx| this.turn(true, cx));
        on::<_, FindInThread>(root, this, Self::open_find)
    }
}

impl Chat {
    fn set_rows(&mut self, rows: Vec<Row>) {
        let same = |(a, b): &(&Row, &Row)| a == b;
        let head = self.rows.iter().zip(&rows).take_while(same).count();
        let room = self.rows.len().min(rows.len()) - head;
        let tail = self
            .rows
            .iter()
            .rev()
            .zip(rows.iter().rev())
            .take(room)
            .take_while(same)
            .count();
        let (old, new) = (head..self.rows.len() - tail, rows.len() - tail - head);
        if old.len() == new && new > 0 {
            self.list.remeasure_items(old);
        } else if !old.is_empty() || new > 0 {
            self.list.splice(old, new);
        }
        self.rows = rows;
    }

    fn fold(&mut self, id: u64, cx: &mut Context<Self>) {
        if !self.folds.remove(&id) {
            self.folds.insert(id);
        }
        self.rerow(cx);
        cx.notify();
    }

    fn unfold_work(&mut self, cx: &App) {
        let shut = self.rows.iter().filter_map(|row| match row {
            Row::Worked { id, open: false, .. } => Some(*id),
            _ => None,
        });
        let shut: Vec<u64> = shut.collect();
        self.folds.extend(shut);
        self.rerow(cx);
    }

    fn noise(&self, cx: &App) -> Noise {
        if self.bare || self.find.is_some() {
            Noise::All
        } else {
            self.here.read(cx).prefs.noise
        }
    }

    fn rerow(&mut self, cx: &App) {
        self.noise = self.noise(cx);
        let mut rows = self.here.read(cx).rows(&self.folds, self.noise);
        let here = self.here.read(cx);
        if let Some((open, asked)) = here.open.as_ref().and_then(|o| Some((o, o.approval.as_ref()?))) {
            shorten(here, &open.thread.id, asked, &mut rows, cx);
        }
        self.set_rows(rows);
    }
}
