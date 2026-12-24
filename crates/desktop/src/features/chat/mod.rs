mod find;
mod picked;
mod rewind;
mod view;

use std::collections::BTreeSet;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Entity, FollowMode, ListAlignment, ListState, Window, actions, px};
use shed_ui_core::timeline::Row;
use shed_ui_kit::Icon;

use crate::base::feature::{Feature, Key, Offer};
use crate::base::here::{Here, News};
use crate::base::part::{Asks, Part, Slot, on, open};
use crate::base::text::Parsed;
use find::Find;
use picked::Picked;

actions!(chat, [FindInThread]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[Key::new::<FindInThread>("find", "Find in the thread", "cmd-f", 3).item("View", 11, "Find in Thread")],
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
}

impl Asks for Chat {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Chat {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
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
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Main)
    }

    fn slot(&mut self, _: &Slot, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.here.read(cx).thread_id()?;
        Some(self.body(window, cx).into_any_element())
    }

    fn hear(&mut self, news: &News, _: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Leaving => {
                self.end_find(cx);
                self.unpick(cx);
                self.folds.clear();
                self.parsed.clear();
                self.set_rows(Vec::new());
                self.list.set_follow_mode(FollowMode::Tail);
            }
            News::Synced(_) => {
                self.rerow(cx);
                self.find_again(cx);
            }
            News::Sent => self.list.scroll_to_end(),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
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

    fn rerow(&mut self, cx: &App) {
        let rows = self.here.read(cx).rows(&self.folds);
        self.set_rows(rows);
    }
}
