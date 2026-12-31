use std::cell::Cell;
use std::io::ErrorKind;
use std::sync::{Arc, PoisonError};

use shed_client::Calls as _;
use shed_client::proto::ErrorCode;
use shed_ui_core::{Body, Event, Item, Reply, Status};

use super::launch::{By, GONE, JITTER};
use super::stop::Since;
use crate::db::{Held, Joining};
use crate::fold::Change;
use crate::hub::{Hub, Live, World};
use crate::uploads::Unsent;
use crate::{Error, fail, now};

const PATIENCE: u64 = 120;
const LOADS: &str = "The agent is still loading the conversation. You can go on waiting, or press Stop";

/// How long the agent's side of an ended turn has said nothing.
#[derive(Debug, Clone, Copy)]
pub struct Silence {
    signs: u64,
    since: u64,
    slept: u64,
    lasted: u64,
}

/// Whether shed surely did not get what was sent.
pub fn never_went(e: &shed_client::Error) -> bool {
    match e {
        shed_client::Error::Io { source, .. } => {
            matches!(source.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused)
        }
        shed_client::Error::Bad(_) => false,
        _ => true,
    }
}

struct Entering<'a> {
    hub: &'a Arc<Hub>,
    id: &'a str,
    looks: Cell<bool>,
    since: Since,
    turn: u64,
    by: By,
}

impl Entering<'_> {
    fn looks(&self, world: &mut World, looks: bool) {
        if self.looks.replace(looks) == looks {
            return;
        }
        if let Ok(live) = world.live(self.id) {
            live.entering = live.entering.saturating_add_signed(if looks { 1 } else { -1 });
        }
    }
}

impl Entering<'_> {
    fn keeps_out(&self, live: &Live, prompt: &Held) -> bool {
        let record = &live.record;
        let itself = self.by == By::Itself;
        live.overtaken(self.since) || (itself && (!record.asked.is_empty() || record.comes_after(prompt)))
    }
}

impl Drop for Entering<'_> {
    fn drop(&mut self) {
        self.looks(&mut self.hub.world(), false);
        self.hub.release(self.id, false);
    }
}

enum Joined {
    Yes,
    No,
    Gone,
}

impl World {
    fn join(
        &mut self,
        id: &str,
        prompt: &Held,
        (sent, waits): (&str, bool),
        way: &Entering<'_>,
        emit: &dyn Fn(Event),
    ) -> Result<Option<u64>, Error> {
        self.fold(id)?;
        let live = self.live(id)?;
        let (mut record, awaits) = (live.record.clone(), !live.flying.is_empty());
        if way.keeps_out(live, prompt) {
            return Ok(None);
        }
        let status = record.thread.status;
        let giving = record.joining.iter().any(|j| !j.handed);
        if !status.busy() || status == Status::Starting || record.end.is_some() || giving {
            return Ok(None);
        }
        let from = record.place(prompt).filter(|_| waits);
        match from {
            Some(at) => drop(record.held.remove(at)),
            None if waits => return fail(GONE),
            None => {}
        }
        let said = Body::User {
            text: prompt.text.clone(),
            files: prompt.files.clone(),
        };
        let grown = self.fold(id)?.pause();
        let Change::Item(item) = self.fold(id)?.add(now(), said) else {
            return fail("no item");
        };
        if way.by == By::Person || !self.comes_from_hand(id, prompt) {
            record.ties.woken = 0;
        }
        record.lets_in(prompt, way.by == By::Person, awaits);
        record.joining.push(Joining {
            item: item.id,
            prompt: Held {
                rests: false,
                ..prompt.clone()
            },
            text: sent.to_owned(),
            from,
            ..Joining::default()
        });
        record.seq = record.seq.max(self.live(id)?.heard);
        (record.thread.updated, record.quiet) = (now(), false);
        let changed: Vec<Item> = grown.iter().chain([&item]).cloned().collect();
        if let Err(e) = self.store_with(id, record, &changed, |ledger| ledger.begins(id, prompt)) {
            self.fold(id)?.take_off(item.id);
            let live = self.live(id)?;
            live.record.seq = live.record.seq.max(live.heard);
            live.owe(grown.into_iter().collect());
            return Err(e);
        }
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

impl World {
    fn waiting(&mut self, id: &str, (index, key): (u32, Option<u64>)) -> Result<(usize, Held), Error> {
        let mut held = self.live(id)?.record.held.iter().enumerate();
        let found = match key {
            Some(key) => held.find(|(_, h)| h.key == key),
            None => held.nth(usize::try_from(index).unwrap_or(usize::MAX)),
        };
        let (at, prompt) = found.ok_or_else(|| Error(GONE.into()))?;
        Ok((at, prompt.clone()))
    }
}

impl Hub {
    pub(super) fn unqueue(self: &Arc<Self>, id: &str, named: (u32, Option<u64>)) -> Result<Reply, Error> {
        let mut world = self.world();
        let (at, Held { text, files, .. }) = world.waiting(id, named)?;
        world.edit(id, &|e| self.emit(e), |r| drop(r.held.remove(at)))?;
        self.emit(world.live(id)?.waits(id));
        drop(world);
        self.release(id, false);
        Ok(Reply::Prompt { text, files })
    }

    pub(super) fn hurry(self: &Arc<Self>, id: &str, named: (u32, Option<u64>)) -> Result<Reply, Error> {
        let (_, prompt) = self.world().waiting(id, named)?;
        let way = loop {
            if self.send_waiting(id, Some(&prompt))? {
                return Ok(Reply::Done);
            }
            if let Some(way) = self.entering(id, By::Person)? {
                break way;
            }
        };
        let turn = way.turn;
        match self.joins(&way, &prompt, true, &|_| Ok(()))? {
            Joined::Yes => return Ok(Reply::Done),
            Joined::No => self.goes_first(&way, prompt)?,
            Joined::Gone => {
                self.found_gone(id, turn)?;
                self.goes_first(&way, prompt)?;
            }
        }
        Ok(Reply::Done)
    }

    fn goes_first(self: &Arc<Self>, way: &Entering<'_>, mut prompt: Held) -> Result<(), Error> {
        let (id, mut world) = (way.id, self.world());
        let Some(at) = world.live(id)?.record.place(&prompt) else {
            return fail(GONE);
        };
        (prompt.by_hand, prompt.rests) = (false, false);
        let live = world.live(id)?;
        let awaits = !live.flying.is_empty();
        if live.overtaken(way.since) {
            return world.waits_first(id, prompt, Some(at), &|e| self.emit(e));
        }
        world.keep(id, |r| {
            r.held.remove(at);
            r.held.insert(0, prompt.clone());
            r.go_on_with(awaits);
        })?;
        self.emit(world.live(id)?.waits(id));
        let live = world.live(id)?;
        let (turn, open) = (live.turn, !live.record.joining.is_empty());
        drop(world);
        match self.send_waiting(id, Some(&prompt)) {
            Ok(false) => {}
            Err(e) if e.0 != GONE => return Err(e),
            Ok(true) | Err(_) => return Ok(()),
        }
        if !prompt.keeps_out() && !open {
            self.interrupt(id, turn)?;
        }
        Ok(())
    }

    pub(super) fn resume(self: &Arc<Self>, id: &str) -> Result<Reply, Error> {
        self.send_waiting(id, None).map(|_| Reply::Done)
    }

    /// Stop agents that say nothing for 2 minutes while a message is open, but only tell of those that still load. `awake` is a clock that stands still while the computer sleeps. Returns how many it stops.
    pub fn mind_open(self: &Arc<Self>, now: u64, awake: u64) -> usize {
        self.catch_exits();
        let (mut world, mut silent, mut slow) = (self.world(), Vec::new(), Vec::new());
        let (hears, slept) = (world.hears, now.saturating_sub(awake));
        for (id, live) in &mut world.threads {
            let (record, signs) = (&live.record, live.signs);
            let (status, loads) = (record.thread.status, record.loading);
            let open = record.end.is_some() && status == Status::Working;
            if !hears || !(open || (loads && status.busy())) {
                live.silence = None;
                continue;
            }
            let known = |s: &Silence| s.signs == signs && s.slept.abs_diff(slept) <= JITTER;
            let last = live.silence.filter(known);
            let (since, before) = last.map_or((awake, 0), |s| (s.since, s.lasted));
            let lasted = awake.saturating_sub(since);
            live.silence = Some(Silence {
                signs,
                since,
                slept,
                lasted,
            });
            if before >= PATIENCE || lasted < PATIENCE {
                continue;
            }
            if loads {
                slow.push(id.clone());
            } else {
                live.silence = None;
                silent.push((id.clone(), signs));
            }
        }
        for id in slow {
            let text = LOADS.to_owned();
            world.say(&id, &|e| self.emit(e), Body::Note { text }).ok();
        }
        drop(world);
        let stops = silent.len();
        for (id, signs) in silent {
            let hub = Arc::clone(self);
            std::thread::spawn(move || hub.give_up_on(&id, signs).ok());
        }
        stops
    }

    fn catch_exits(self: &Arc<Self>) {
        let world = self.world();
        let early = world.threads.iter().filter(|(_, l)| l.lost_early());
        let early: Vec<String> = early.map(|(id, _)| id.clone()).collect();
        drop(world);
        for id in early {
            self.catch_exit(&id);
        }
    }

    fn entering<'a>(self: &'a Arc<Self>, id: &'a str, by: By) -> Result<Option<Entering<'a>>, Error> {
        let mut world = self.world();
        let live = world.live(id)?;
        let (record, since, turn) = (&live.record, live.since(), live.turn);
        if !record.thread.status.busy() || (by == By::Itself && !record.asked.is_empty()) {
            return Ok(None);
        }
        let way = Entering {
            hub: self,
            id,
            looks: Cell::new(false),
            since,
            turn,
            by,
        };
        way.looks(&mut world, true);
        Ok(Some(way))
    }

    fn after_a_stop(&self, way: &Entering<'_>) -> Result<(), Error> {
        let mut world = self.world();
        let live = world.live(way.id)?;
        let stopping = (live.overtaken(way.since)).then(|| Arc::clone(&live.stopping));
        drop(world);
        drop(
            stopping
                .as_ref()
                .map(|s| s.lock().unwrap_or_else(PoisonError::into_inner)),
        );
        Ok(())
    }

    fn joins(
        self: &Arc<Self>,
        way: &Entering<'_>,
        prompt: &Held,
        waits: bool,
        may: &dyn Fn(&World) -> Result<(), Error>,
    ) -> Result<Joined, Error> {
        let id = way.id;
        let Some(name) = self.running(id)? else {
            return Ok(Joined::Gone);
        };
        if prompt.keeps_out() {
            return Ok(Joined::No);
        }
        let session = match self.shed().get(&name) {
            Err(e) if e.is(ErrorCode::NoSuchTerminal) => return Ok(Joined::Gone),
            known => known?.session,
        };
        if session.is_none_or(|s| s.capabilities.steer != Some(true)) {
            return Ok(Joined::No);
        }
        let whole = self.brief(prompt)?;
        let emit = |e| self.emit(e);
        self.after_a_stop(way)?;
        let mut world = self.world();
        may(&world)?;
        let Some(item) = world.join(id, prompt, (&whole.text, waits), way, &emit)? else {
            return Ok(Joined::No);
        };
        way.looks(&mut world, false);
        drop(world);
        let taken_back = |else_: Result<Joined, Error>| {
            let mut world = self.world();
            let Some(next) = world.retract(id, item, &emit)? else {
                return Ok(Joined::Yes);
            };
            way.looks(&mut world, true);
            drop(world);
            self.go_further(id, next);
            else_
        };
        let files = match self.attach(&name, &whole) {
            Ok(files) => files,
            Err(Unsent::Gone) => return taken_back(Ok(Joined::Gone)),
            Err(e) => return taken_back(Err(e.into())),
        };
        let open = self.world().live(id)?.record.joining.iter().any(|j| j.item == item);
        if !open {
            return Ok(Joined::Yes);
        }
        match self.steer(&name, &whole, files, item) {
            Ok(()) => self.arrived(id, item)?,
            Err(e) if e.is(ErrorCode::NoSuchTerminal) => return taken_back(Ok(Joined::Gone)),
            Err(e) if never_went(&e) => return taken_back(Err(e.into())),
            Err(_) => {}
        }
        Ok(Joined::Yes)
    }

    /// Send a prompt; with `now` into the running turn when its agent takes one.
    pub fn send_call(self: &Arc<Self>, id: &str, prompt: Held, now: bool) -> Result<Reply, Error> {
        self.send_as(id, prompt, now, By::Person, &|_| Ok(()))
    }

    /// The same for a prompt that comes by itself, when `may` still allows it at the moment the thread takes it.
    pub fn send_when(
        self: &Arc<Self>,
        id: &str,
        prompt: Held,
        now: bool,
        may: &dyn Fn(&World) -> Result<(), Error>,
    ) -> Result<Reply, Error> {
        self.send_as(id, prompt, now, By::Itself, may)
    }

    fn send_as(
        self: &Arc<Self>,
        id: &str,
        prompt: Held,
        now: bool,
        by: By,
        may: &dyn Fn(&World) -> Result<(), Error>,
    ) -> Result<Reply, Error> {
        if prompt.text.trim().is_empty() && prompt.files.is_empty() {
            return fail("Write a message first");
        }
        let way = if now { self.entering(id, by)? } else { None };
        let Some(way) = way else {
            return self.take_up(id, prompt, (by, None), |w| may(w)).map(|()| Reply::Done);
        };
        match self.joins(&way, &prompt, false, may)? {
            Joined::Yes => return Ok(Reply::Done),
            Joined::No => {}
            Joined::Gone => drop(self.found_gone(id, way.turn)?),
        }
        let way = (by, Some(way.since));
        self.take_up(id, prompt, way, |w| may(w)).map(|()| Reply::Done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_goes_back_only_when_it_surely_never_went() {
        let io = |kind: ErrorKind| shed_client::Error::Io {
            socket: "/shed.sock".into(),
            source: kind.into(),
        };
        assert!(never_went(&io(ErrorKind::NotFound)) && never_went(&io(ErrorKind::ConnectionRefused)));
        assert!(!never_went(&io(ErrorKind::TimedOut)) && !never_went(&io(ErrorKind::BrokenPipe)));
        assert!(!never_went(&shed_client::Error::Bad("half an answer".into())));
    }
}
