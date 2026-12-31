use std::collections::BTreeSet;
use std::sync::Arc;

use shed_ui_core::{Body, Cloud, Event, Item, Status};

use super::door::stays_here;
use super::later::is_less;
use crate::db::{Held, Out, Record};
use crate::hub::{Hub, Live, World};
use crate::{Error, fail};

pub(super) const OPEN: &str = "Less access could not be set yet, so the message waits";
const WAITS: &str = "\u{201c}Ask first\u{201d} could not be set on the cloud machine yet, and the agent there still has \
                     full access. So messages wait here, and go out by themselves in their order once it is set. \
                     \u{201c}Send now\u{201d} on a message sends that one anyway, with full access";
const BARRED: &str = "A message waits here for you. An agent or a link sent it that has to ask first, and the agent of \
                      this thread may act without asking, now or after this turn. \u{201c}Send now\u{201d} lets the message \
                      go, and the agent then acts on it without asking. When you choose \u{201c}Ask first\u{201d} again, it goes by itself";

impl Record {
    fn is_open(&self) -> bool {
        let there = self.thread.cloud.as_ref().is_some_and(Cloud::is_up);
        there && self.thread.kept.iter().any(|k| is_less(&k.change) && !self.is_so(k))
    }
}

impl Live {
    pub(super) fn keeps_back(&self, prompt: &Held, entering: bool) -> bool {
        self.held_back_by(usize::from(entering)) || self.record.bars(prompt)
    }

    pub(super) fn lets_in(&self, prompt: &Held) -> bool {
        !self.record.is_open() || self.anyway.contains(&prompt.first_key())
    }
}

impl World {
    /// Whether a thread is still on this computer, or where it went.
    pub fn goes_on_here(&self, id: &str) -> Result<(), Error> {
        match &self.thread(id)?.moved {
            Some(moved) => fail(format!("This thread goes on on {}", moved.name)),
            None => Ok(()),
        }
    }

    /// Whether the agent of a thread runs on a cloud machine with more access than the person chose. Nothing starts or joins a turn there then.
    pub fn is_open(&self, id: &str) -> bool {
        self.threads.get(id).is_some_and(|l| l.record.is_open())
    }

    pub(super) fn goes_anyway(&self, id: &str, prompt: &Held) -> bool {
        self.is_open(id) && self.threads.get(id).is_some_and(|l| l.lets_in(prompt))
    }

    pub(super) fn next_anyway(&self, id: &str) -> Option<usize> {
        let held = &self.threads.get(id)?.record.held;
        held.iter()
            .position(|h| !h.by_hand && !h.rests && self.goes_anyway(id, h))
    }

    /// Say in the thread why a message waits whose sender has to ask first, once for all that wait.
    pub fn says_barred(&mut self, id: &str, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let held = self.live(id)?.record.held.iter();
        let Some(since) = held.filter(|h| h.barred).map(Held::came).max() else {
            return Ok(());
        };
        self.says_once(id, since, BARRED, emit)
    }

    fn says_once(&mut self, id: &str, since: u64, what: &str, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let said = |i: &Item| i.at >= since && matches!(&i.body, Body::Note { text } if text == what);
        if self.fold(id)?.items.iter().any(said) {
            return Ok(());
        }
        let text = what.to_owned();
        self.say(id, emit, Body::Note { text }).map(drop)
    }

    pub(super) fn says_open(&mut self, id: &str, refused: bool, emit: &dyn Fn(Event)) -> Result<(), Error> {
        self.says_barred(id, emit)?;
        let live = self.live(id)?;
        let (record, coming) = (&live.record, live.coming());
        let less = record.thread.kept.iter().find(|k| is_less(&k.change));
        let Some(less) = less.filter(|_| record.is_open() && !coming) else {
            return Ok(());
        };
        let (since, new) = (less.at, refused && !less.refused && !record.thread.status.busy());
        if new {
            self.edit(id, emit, |r| {
                let less = r.thread.kept.iter_mut().filter(|k| is_less(&k.change));
                less.for_each(|k| k.refused = true);
            })?;
        }
        self.says_once(id, since, WAITS, emit)
    }
}

impl Hub {
    pub(super) fn sends_anyway(&self, id: &str, prompt: &Held) -> Result<(), Error> {
        let mut world = self.world();
        if world.is_open(id) {
            let live = world.live(id)?;
            let out = live.record.out.iter().map(|o| &o.prompt);
            let joins = live.record.joining.iter().map(|j| &j.prompt);
            let here: BTreeSet<u64> = live
                .record
                .held
                .iter()
                .chain(out)
                .chain(joins)
                .map(Held::first_key)
                .collect();
            live.anyway.retain(|key| here.contains(key));
            live.anyway.insert(prompt.first_key());
        }
        Ok(())
    }

    pub(super) fn waits_open(self: &Arc<Self>, id: &str, turn: u64) {
        let mut world = self.world();
        if !world.live(id).is_ok_and(|l| l.begins(turn)) {
            return;
        }
        let emit = |e| self.emit(e);
        world.give_up(id, None, true, &emit).ok();
        world.says_open(id, false, &emit).ok();
        drop(world);
        self.go_further(id, true);
    }
}

pub(super) fn free(prompt: Held) -> Held {
    Held {
        by_hand: prompt.barred,
        barred: false,
        rests: false,
        ..prompt
    }
}

pub(super) fn turned_back(record: &mut Record, item: u64, why: &Error) -> Option<Out> {
    let was = record.held.clone();
    let back = record.turned_back(Some(item))?;
    if stays_here(why) && back.prompt.news.is_none() {
        record.held = std::iter::once(free(back.prompt.clone())).chain(was).collect();
        record.due = true;
    }
    Some(back)
}

pub(super) fn may_try(world: &World, id: &str) -> bool {
    let begins = world.thread(id).is_ok_and(|t| t.status == Status::Starting);
    world.next_kept(id).is_some() || (world.is_open(id) && !begins)
}
