use std::sync::Arc;

use shed_client::Calls as _;
use shed_ui_core::{Body, Event, Item, Reply, Status};

use super::launch::GONE;
use crate::db::{Held, Joining, Out, Record};
use crate::fold::Change;
use crate::hub::{Hub, World};
use crate::{Error, fail, now};

const STEERED: [&str; 1] = ["claude-acp"];
const PATIENCE: u64 = 30;

impl World {
    fn join(
        &mut self,
        id: &str,
        prompt: &Held,
        (sent, from): (&str, Option<usize>),
        told: bool,
        emit: &dyn Fn(Event),
    ) -> Result<Option<u64>, Error> {
        let mut record = self.live(id)?.record.clone();
        let status = record.thread.status;
        if !status.busy() || status == Status::Starting || record.out.is_some() {
            return Ok(None);
        }
        if let Some(at) = from {
            if record.held.get(at) != Some(prompt) {
                return fail(GONE);
            }
            record.held.remove(at);
        }
        let said = Body::User {
            text: prompt.text.clone(),
            files: prompt.files.clone(),
        };
        let grown = self.fold(id)?.pause();
        let Change::Item(item) = self.fold(id)?.add(now(), said) else {
            return fail("no item");
        };
        record.take(prompt);
        record.joining.push(Joining {
            item: item.id,
            text: sent.to_owned(),
            told,
            next: false,
        });
        record.out = Some(Out {
            prompt: prompt.clone(),
            item: item.id,
            from,
            text: Some(sent.to_owned()),
            joins: true,
            ..Out::default()
        });
        record.seq = record.seq.max(self.live(id)?.heard);
        (record.thread.updated, record.quiet) = (now(), false);
        let changed: Vec<Item> = grown.iter().chain([&item]).cloned().collect();
        if let Err(e) = self.store(id, record, &changed) {
            self.fold(id)?.take_off(item.id);
            let live = self.live(id)?;
            live.record.seq = live.record.seq.max(live.heard);
            live.owe(grown.into_iter().collect());
            return Err(e);
        }
        self.fold(id)?.sent = Some(sent.to_owned());
        let at = item.id;
        emit(Event::Item {
            thread: id.to_owned(),
            item,
        });
        let live = self.live(id)?;
        emit(live.waits(id));
        emit(Event::Thread {
            thread: Box::new(live.record.thread.clone()),
        });
        Ok(Some(at))
    }
}

impl Hub {
    pub(super) fn unqueue(&self, id: &str, index: u32) -> Result<Reply, Error> {
        let at = usize::try_from(index).unwrap_or(usize::MAX);
        let mut world = self.world();
        let held = world.live(id)?.record.held.get(at).cloned();
        let Held { text, files, .. } = held.ok_or_else(|| Error(GONE.into()))?;
        world.keep(id, |r| {
            let taken = r.held.remove(at);
            r.put_back(taken.once);
        })?;
        self.emit(world.live(id)?.waits(id));
        Ok(Reply::Prompt { text, files })
    }

    pub(super) fn hurry(self: &Arc<Self>, id: &str, index: u32) -> Result<Reply, Error> {
        let at = usize::try_from(index).unwrap_or(usize::MAX);
        let held = self.world().live(id)?.record.held.get(at).cloned();
        let mut prompt = held.ok_or_else(|| Error(GONE.into()))?;
        if self.send_waiting(id, at, Some(&prompt))? || self.joins(id, &prompt, Some(at))? {
            return Ok(Reply::Done);
        }
        let mut world = self.world();
        if world.live(id)?.record.held.get(at) != Some(&prompt) {
            return fail(GONE);
        }
        world.keep(id, |r| {
            r.held.remove(at);
            prompt.by_hand = false;
            r.held.insert(0, prompt.clone());
            r.halted &= !prompt.alone;
        })?;
        self.emit(world.live(id)?.waits(id));
        let turn = world.live(id)?.turn;
        drop(world);
        match self.send_waiting(id, 0, Some(&prompt)) {
            Ok(false) => {}
            Err(e) if e.0 != GONE => return Err(e),
            Ok(true) | Err(_) => return Ok(Reply::Done),
        }
        if !prompt.keeps_out() {
            self.interrupt(id, turn)?;
        }
        Ok(Reply::Done)
    }

    pub(super) fn resume(self: &Arc<Self>, id: &str) -> Result<Reply, Error> {
        self.send_waiting(id, 0, None).map(|_| Reply::Done)
    }

    /// Let the next prompt go where shed did not say for long what became of a message that went into the last turn.
    pub fn mind_late(self: &Arc<Self>, now: u64) {
        let mut world = self.world();
        let (online, mut late) = (world.shed.is_some(), Vec::new());
        for (id, live) in &mut world.threads {
            let record = &live.record;
            let settling = record.out.as_ref().is_none_or(|o| o.handed && o.joins) && record.unsettled();
            let waits = online && settling && !record.thread.status.busy();
            live.unsure = waits.then(|| live.unsure.unwrap_or(now));
            late.extend(live.unsure.filter(|at| at + PATIENCE <= now).map(|_| id.clone()));
        }
        for id in &late {
            let cut = |r: &mut Record| {
                r.cut_off();
                r.out = None;
            };
            world.keep(id, cut).ok();
        }
        drop(world);
        for id in late {
            self.send_due(&id).ok();
        }
    }

    fn joins(self: &Arc<Self>, id: &str, prompt: &Held, from: Option<usize>) -> Result<bool, Error> {
        let Some(name) = self.running(id)?.filter(|_| !prompt.keeps_out()) else {
            return Ok(false);
        };
        let agent = self.world().thread(id)?.agent.clone();
        let session = self.shed().get(&name)?.session;
        let stated = session.map(|s| s.capabilities.steer);
        let steers = stated.is_some_and(|s| s.unwrap_or_else(|| STEERED.contains(&agent.as_str())));
        if !steers {
            return Ok(false);
        }
        let whole = self.brief(prompt)?;
        let (emit, told) = (|e| self.emit(e), stated == Some(Some(true)));
        let Some(item) = self.world().join(id, prompt, (&whole.text, from), told, &emit)? else {
            return Ok(false);
        };
        if let Err(e) = self.hand_over(&name, &whole, told.then_some(item)) {
            self.world().retract(id, item, &emit)?;
            self.send_due(id)?;
            return Err(e);
        }
        self.arrived(id, item)?;
        Ok(true)
    }

    /// Send a prompt; with `now` into the running turn when its agent takes one.
    pub fn send_call(self: &Arc<Self>, id: &str, prompt: Held, now: bool) -> Result<Reply, Error> {
        if prompt.text.trim().is_empty() && prompt.files.is_empty() {
            return fail("Write a message first");
        }
        if now && self.world().thread(id)?.status.busy() && self.joins(id, &prompt, None)? {
            return Ok(Reply::Done);
        }
        self.accept(id, prompt).map(|()| Reply::Done)
    }
}
