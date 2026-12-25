use std::time::{Duration, Instant};

use gpui::{Context, Window};
use shed_ui_core::{Command, Shelf, ShelfCall, Thread};

use super::Sidebar;
use crate::base::here::{Wish, fresh};
use crate::base::part::Asks;

const PATIENCE: Duration = Duration::from_secs(6);

pub(super) struct Moved {
    turn: u64,
    at: Instant,
    shelves: Vec<Shelf>,
}

impl Sidebar {
    pub(super) fn shelve(
        &mut self,
        threads: &[Thread],
        said: &'static str,
        calls: Vec<Command>,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let turn = fresh();
        self.picked.clear();
        let one = calls.len() == threads.len();
        for (i, call) in calls.into_iter().enumerate() {
            let its = threads.iter().enumerate().filter(|(n, _)| !one || *n == i);
            let shelves: Vec<Shelf> = its.map(|(_, t)| t.shelf()).collect();
            self.ask(call, window, cx, move |this, _, _, cx| {
                this.moved(turn, shelves);
                if !said.is_empty() {
                    this.wish(Wish::Offer(said.to_owned()), cx);
                }
            });
        }
    }

    fn moved(&mut self, turn: u64, shelves: Vec<Shelf>) {
        let at = Instant::now();
        self.moved.retain(|m| m.at.elapsed() < PATIENCE);
        match self.moved.last_mut().filter(|m| m.turn == turn) {
            Some(same) => same.shelves.extend(shelves),
            None => self.moved.push(Moved { turn, at, shelves }),
        }
    }

    pub(super) fn undo(&mut self, window: &Window, cx: &Context<Self>) {
        self.moved.retain(|m| m.at.elapsed() < PATIENCE);
        if let Some(Moved { shelves, .. }) = self.moved.pop() {
            self.tell(ShelfCall::Restore { shelves }, window, cx);
        }
    }
}
