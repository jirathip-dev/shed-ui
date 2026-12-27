use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Instant;

use shed_client::Calls as _;
use shed_ui_core::{Body, Event, Status};

use crate::db::{Held, Out, Record};
use crate::fold::Change;
use crate::health::Level;
use crate::hub::{Hub, World};
use crate::{Error, fail, now};

pub(super) const GONE: &str = "That message is no longer waiting";
pub(super) const JITTER: u64 = 2;
const STOPPED: &str = "The agent was stopped before it said whether it got your message. Work it still had in the \
    background ended with it";
const SILENT: &str = "The agent did not say for 2 minutes whether it got your message, so it was stopped. Work it \
    still had in the background ended with it";

#[derive(Clone, Copy)]
pub(super) struct Begun {
    pub turn: u64,
    pub item: u64,
}

fn awaken(record: &mut Record) {
    (record.resumed, record.quiet, record.halted, record.going) = (0, false, false, None);
    (record.due, record.unstopped, record.farewell) = (false, false, None);
    (record.end, record.resets, record.parked) = (None, None, false);
    let thread = &mut record.thread;
    thread.status = Status::Starting;
    (thread.updated, thread.working_since) = (now(), Some(now()));
    (thread.settled, thread.unread, thread.error) = (false, false, None);
    (thread.snoozed, thread.archived, thread.next, thread.limit) = (None, false, None, None);
}

impl World {
    pub(super) fn begin(
        &mut self,
        id: &str,
        prompt: &Held,
        from: Option<usize>,
        emit: &dyn Fn(Event),
    ) -> Result<Begun, Error> {
        if let Some(moved) = &self.thread(id)?.moved {
            return fail(format!("This thread goes on on {}", moved.name));
        }
        let mut record = self.live(id)?.record.clone();
        if let Some(at) = from {
            record.held.remove(at);
        }
        let said = Body::User {
            text: prompt.text.clone(),
            files: prompt.files.clone(),
        };
        let Change::Item(item) = self.fold(id)?.add(now(), said) else {
            return fail("no item");
        };
        record.take(prompt);
        record.out = Some(Out {
            prompt: prompt.clone(),
            item: item.id,
            from,
            ..Out::default()
        });
        record.doubt.take_if(|o| o.prompt == *prompt);
        if prompt.once.is_some() || record.thread.limit.is_none() {
            (record.on, record.from) = (prompt.once.clone(), item.id);
        }
        awaken(&mut record);
        if let Err(e) = self.store(id, record, std::slice::from_ref(&item)) {
            self.fold(id)?.take_off(item.id);
            return Err(e);
        }
        let fold = self.fold(id)?;
        fold.said = Some(item.id);
        (fold.sent, fold.turn_at) = (Some(prompt.text.clone()), Some(now()));
        let live = self.live(id)?;
        (live.turn, live.missed) = (live.turn + 1, None);
        let begun = Begun {
            turn: live.turn,
            item: item.id,
        };
        emit(Event::Item {
            thread: id.to_owned(),
            item,
        });
        if from.is_some() {
            emit(live.waits(id));
        }
        emit(Event::Thread {
            thread: Box::new(live.record.thread.clone()),
        });
        Ok(begun)
    }

    pub(super) fn retract(&mut self, id: &str, item: u64, emit: &dyn Fn(Event)) -> Result<Option<bool>, Error> {
        let mut record = self.live(id)?.record.clone();
        let Some(at) = record.joining.iter().position(|j| j.item == item) else {
            return Ok(None);
        };
        let back = record.joining.remove(at);
        match back.from {
            Some(at) => record.held.insert(at.min(record.held.len()), back.prompt),
            None => record.took.retain(|name| back.prompt.once.as_ref() != Some(name)),
        }
        self.fold(id)?.take_out(item);
        let live = self.live(id)?;
        live.unsaved.retain(|i| i.id != item);
        live.gone.push(item);
        live.record = record;
        let next = live.settled(id, &mut |e| emit(e));
        emit(live.waits(id));
        emit(Event::Thread {
            thread: Box::new(live.record.thread.clone()),
        });
        emit(Event::Resync);
        self.note(id, |_| {})?;
        Ok(Some(next))
    }

    fn settle(&mut self, id: &str, record: Record, gone: Option<u64>) -> Result<(), Error> {
        if let Some(item) = gone {
            self.fold(id)?.take_out(item);
        }
        let live = self.live(id)?;
        live.unsaved.retain(|i| Some(i.id) != gone);
        live.gone.extend(gone);
        self.note(id, |r| *r = record)
    }

    fn give_up(&mut self, id: &str, why: &str, back: bool, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let mut record = self.live(id)?.record.clone();
        let out = record.out.take().filter(|_| back);
        let out = out.and_then(|o| Some((o.from?, o)));
        let gone = out.map(|(at, out)| {
            record.held.insert(at.min(record.held.len()), out.prompt);
            out.item
        });
        (record.due, record.halted) = (false, !record.held.is_empty());
        let thread = &mut record.thread;
        (thread.status, thread.error) = (Status::Failed, Some(why.to_owned()));
        (thread.working_since, thread.updated) = (None, now());
        let fold = self.fold(id)?;
        fold.drop_turn();
        record.turns = Some(0);
        if gone.is_none() {
            record.close_turn(fold.next.saturating_sub(1), Some(why));
        }
        self.settle(id, record, gone)?;
        let live = self.live(id)?;
        emit(live.waits(id));
        emit(Event::Thread {
            thread: Box::new(live.record.thread.clone()),
        });
        if gone.is_some() {
            emit(Event::Resync);
        }
        Ok(())
    }

    fn hold(&mut self, id: &str, prompt: Held, emit: &dyn Fn(Event)) -> Result<(), Error> {
        self.keep(id, |r| {
            r.take(&prompt);
            r.held.push(prompt);
            r.going = None;
            if !r.thread.status.busy() {
                (r.due, r.halted) = (true, false);
            }
        })?;
        emit(self.live(id)?.waits(id));
        Ok(())
    }
}

impl Hub {
    /// Send a prompt, or hold it until the running turn ends.
    pub fn send(self: &Arc<Self>, id: &str, text: &str, files: Vec<String>) -> Result<(), Error> {
        self.accept(id, Held::new(text.to_owned(), files))
    }

    pub(crate) fn accept(self: &Arc<Self>, id: &str, prompt: Held) -> Result<(), Error> {
        self.accept_when(id, prompt, |_| Ok(()))
    }

    pub(crate) fn accept_when(
        self: &Arc<Self>,
        id: &str,
        prompt: Held,
        may: impl FnOnce(&World) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if prompt.text.trim().is_empty() && prompt.files.is_empty() {
            return fail("Write a message first");
        }
        let mut world = self.world();
        may(&world)?;
        let emit = |e| self.emit(e);
        if world.thread(id)?.status.busy() {
            return world.hold(id, prompt, &emit);
        }
        let begun = world.begin(id, &prompt, None, &emit)?;
        drop(world);
        self.set_off(id, begun, prompt, |_| Ok(()));
        Ok(())
    }

    /// Start a turn with the prompt that waits at `at`, when it is `which`. Returns whether it did: not while one runs.
    pub fn send_waiting(self: &Arc<Self>, id: &str, at: usize, which: Option<&Held>) -> Result<bool, Error> {
        let mut world = self.world();
        if world.thread(id)?.status.busy() {
            return Ok(false);
        }
        let prompt = world.live(id)?.record.held.get(at).cloned();
        let prompt = prompt.filter(|p| which.is_none_or(|w| w == p));
        let prompt = prompt.ok_or_else(|| Error(GONE.into()))?;
        let begun = world.begin(id, &prompt, Some(at), &|e| self.emit(e))?;
        drop(world);
        self.set_off(id, begun, prompt, |_| Ok(()));
        Ok(true)
    }

    /// Go on with the first prompt that waits, when the last turn ended in a way that allows it.
    pub fn send_due(self: &Arc<Self>, id: &str) -> Result<bool, Error> {
        let mut world = self.world();
        let record = &world.live(id)?.record;
        let next = record.goes_on().and_then(|at| Some((at, record.held.get(at)?.clone())));
        let Some((at, prompt)) = next else {
            return Ok(false);
        };
        if record.thread.status.busy() {
            return Ok(false);
        }
        let begun = world.begin(id, &prompt, Some(at), &|e| self.emit(e))?;
        drop(world);
        self.set_off(id, begun, prompt, |_| Ok(()));
        Ok(true)
    }

    /// Send what still waited in threads whose turn ended just before the service stopped.
    pub fn send_left(self: &Arc<Self>) {
        let world = self.world();
        let records = world.threads.values().map(|l| &l.record);
        let left = records.filter(|r| {
            let quiet = !r.thread.status.busy() && r.thread.limit.is_none() && r.thread.moved.is_none();
            quiet && r.goes_on().is_some()
        });
        let left: Vec<String> = left.map(|r| r.thread.id.clone()).collect();
        drop(world);
        for id in left {
            self.send_due(&id).ok();
        }
    }

    pub(super) fn set_off(
        self: &Arc<Self>,
        id: &str,
        begun: Begun,
        prompt: Held,
        before: impl FnOnce(&Self) -> Result<(), Error> + Send + 'static,
    ) {
        let (hub, id) = (Arc::clone(self), id.to_owned());
        std::thread::spawn(move || {
            let Ok(launching) = hub.world().live(&id).map(|l| Arc::clone(&l.launching)) else {
                return;
            };
            let _one = launching.lock().unwrap_or_else(PoisonError::into_inner);
            let done = before(&hub).and_then(|()| hub.deliver(&id, begun, &prompt));
            if let Err(e) = done {
                hub.failed(&id, begun.turn, &e);
            }
        });
    }

    pub(crate) fn current(&self, id: &str, turn: u64) -> Result<(), Error> {
        if self.world().live(id)?.turn == turn {
            return Ok(());
        }
        fail("This turn was stopped")
    }

    pub(super) fn arrived(&self, id: &str, item: u64) -> Result<(), Error> {
        self.world().note(id, |r| {
            r.out
                .iter_mut()
                .filter(|o| o.item == item)
                .for_each(|o| o.handed = true);
            r.joining
                .iter_mut()
                .filter(|j| j.item == item)
                .for_each(|j| j.handed = true);
        })
    }

    /// Stop the running turn. What waits stays until the user goes on.
    pub fn stop(self: &Arc<Self>, id: &str) -> Result<(), Error> {
        self.stop_when(id, &|_| true)
    }

    pub(crate) fn stop_when(self: &Arc<Self>, id: &str, ours: &dyn Fn(&Record) -> bool) -> Result<(), Error> {
        if !ours(&self.world().live(id)?.record) {
            return Ok(());
        }
        for task in self.tasks(id).iter().filter(|t| t.status.busy()) {
            self.stop(&task.id)?;
        }
        let stopping = Arc::clone(&self.world().live(id)?.stopping);
        let _one = stopping.lock().unwrap_or_else(PoisonError::into_inner);
        let early = "Stopped before the agent started";
        let mut world = self.world();
        if !ours(&world.live(id)?.record) {
            return Ok(());
        }
        world.keep(id, |r| {
            (r.thread.watched, r.due, r.halted) = (false, false, !r.held.is_empty());
        })?;
        let starting = world.thread(id)?.status == Status::Starting;
        if !world.live(id)?.record.joining.is_empty() {
            return self.cut(world, id);
        }
        if starting {
            world.live(id)?.turn += 1;
            world.live(id)?.record.unstopped = true;
            world.give_up(id, early, false, &|e| self.emit(e))?;
        }
        let (turn, late) = (world.live(id)?.turn, starting || world.live(id)?.record.unstopped);
        drop(world);
        let ceased = self.cease(id, late);
        if late && self.current(id, turn).is_ok() {
            self.world().note(id, |r| r.unstopped = ceased.is_err())?;
        }
        if !ceased? && !starting {
            let mut world = self.world();
            if world.live(id)?.turn == turn && world.thread(id)?.status.busy() {
                world.give_up(id, early, false, &|e| self.emit(e))?;
            }
        }
        Ok(())
    }

    fn cut(self: &Arc<Self>, mut world: MutexGuard<'_, World>, id: &str) -> Result<(), Error> {
        let turn = world.live(id)?.turn;
        world.keep(id, |r| (r.farewell, r.parked) = (Some(STOPPED.to_owned()), true))?;
        drop(world);
        let ceased = self.cease(id, true);
        self.parted(id, turn, ceased)
    }

    fn parted(self: &Arc<Self>, id: &str, turn: u64, gone: Result<bool, Error>) -> Result<(), Error> {
        match gone {
            Ok(true) => {}
            Ok(false) => self.bury(id, turn),
            Err(e) => {
                self.world().note(id, |r| (r.farewell, r.parked) = (None, false))?;
                return Err(e);
            }
        }
        Ok(())
    }

    pub(super) fn give_up_on(self: &Arc<Self>, id: &str, signs: u64) -> Result<(), Error> {
        let stopping = Arc::clone(&self.world().live(id)?.stopping);
        let Ok(_one) = stopping.try_lock() else {
            return Ok(());
        };
        let (asked, wall) = (Instant::now(), now());
        let name = self.running(id)?;
        let slept = now().saturating_sub(wall) > asked.elapsed().as_secs() + JITTER;
        let mut world = self.world();
        let (hears, live) = (world.hears, world.live(id)?);
        if slept || !hears || live.signs != signs || live.record.end.is_none() {
            return Ok(());
        }
        let turn = live.turn;
        world.keep(id, |r| r.farewell = Some(SILENT.to_owned()))?;
        drop(world);
        let gone = name.map_or(Ok(false), |name| Ok(self.shed().kill(&name).map(|_| true)?));
        self.parted(id, turn, gone)
    }

    /// End the turn of an agent that went away before shed confirmed its prompt.
    pub fn catch_exit(self: &Arc<Self>, id: &str) {
        let mut world = self.world();
        let lost = world.live(id).ok().filter(|l| l.lost_early());
        let Some((kind, turn)) = lost.and_then(|l| Some((l.missed.clone()?, l.turn))) else {
            return;
        };
        drop(world);
        match self.running(id) {
            Ok(None) => self.bury_as(id, turn, &kind),
            Ok(Some(_)) => {
                let mut world = self.world();
                if let Some(live) = world.live(id).ok().filter(|l| l.turn == turn) {
                    live.missed = None;
                }
            }
            Err(_) => {}
        }
    }

    pub(super) fn interrupt(&self, id: &str, turn: u64) -> Result<(), Error> {
        let stopping = Arc::clone(&self.world().live(id)?.stopping);
        let _one = stopping.lock().unwrap_or_else(PoisonError::into_inner);
        if self.world().at_work(id, turn) {
            self.cease(id, false)?;
        }
        Ok(())
    }

    fn cease(&self, id: &str, kill: bool) -> Result<bool, Error> {
        let Some(name) = self.running(id)? else {
            return Ok(false);
        };
        if kill {
            self.shed().kill(&name)?;
        } else {
            self.shed().cancel(&name)?;
        }
        Ok(true)
    }

    pub(super) fn may_begin(&self, id: &str, turn: u64) -> Result<(), Error> {
        let stopping = Arc::clone(&self.world().live(id)?.stopping);
        drop(stopping.lock().unwrap_or_else(PoisonError::into_inner));
        self.current(id, turn)
    }

    /// A turn failed before the agent had its prompt. Nothing changes when another turn began or this one runs.
    pub fn failed(&self, id: &str, turn: u64, why: &Error) {
        let mut world = self.world();
        let ours = world.live(id).is_ok_and(|l| {
            let handed = l.record.out.as_ref().is_some_and(|o| o.handed);
            l.turn == turn && l.record.thread.status == Status::Starting && !handed
        });
        if !ours {
            return;
        }
        world.give_up(id, &why.0, true, &|e| self.emit(e)).ok();
        drop(world);
        let text = format!("A thread failed: {}", why.0);
        self.health.journal.write(Level::Bad, &text);
    }
}
