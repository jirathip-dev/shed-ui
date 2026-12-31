use std::sync::{Arc, PoisonError};

use shed_ui_core::{Body, Event, Item, Status, Thread};

use super::door::stays_here;
use super::open::{free, turned_back};
use super::stop::Since;
use crate::control::Ledger;
use crate::db::{Held, Out, Record, astray, new_key};
use crate::early::Start;
use crate::fold::Change;
use crate::health::Level;
use crate::hub::{Hub, Live, World};
use crate::{Error, fail, now};

pub(super) const GONE: &str = "That message is no longer waiting";
pub(super) const JITTER: u64 = 2;
/// Who sends a prompt: the person, or the service, a program or another agent without a tap of the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Person,
    Itself,
}

pub(super) struct Begun {
    pub outsider: Option<crate::outside::StartLink>,
    pub turn: u64,
    pub item: u64,
}

fn awaken(record: &mut Record, by: By) {
    (record.resumed, record.quiet, record.due) = (0, false, false);
    (record.end, record.resets, record.began) = (None, None, new_key());
    record.left.put_away = false;
    if by == By::Person {
        record.go_on();
        record.asked.clear();
        record.going = None;
    }
    let thread = &mut record.thread;
    thread.status = Status::Starting;
    (thread.updated, thread.working_since) = (now(), Some(now()));
    (thread.settled, thread.unread, thread.error) = (false, false, None);
    (thread.snoozed, thread.archived, thread.next, thread.limit) = (None, false, None, None);
}

/// Whether what waits in a thread may go without a person: it is here, not put away, and at no limit.
pub fn in_reach(thread: &Thread) -> bool {
    thread.limit.is_none() && thread.moved.is_none() && !thread.settled && !thread.archived
}

impl Live {
    fn announce_turn(&mut self, id: &str, item: Item, queued: bool, emit: &dyn Fn(Event)) {
        emit(Event::Item {
            thread: id.to_owned(),
            item,
        });
        if queued {
            emit(self.waits(id));
        }
        emit(Event::Thread {
            thread: Box::new(self.record.thread.clone()),
        });
        if self.found.take().is_some() {
            emit(Event::Resync);
        }
    }

    /// Whether nothing may start by itself: a stop is not settled, or a message still looks for its place.
    pub fn held_back(&self) -> bool {
        self.held_back_by(0)
    }

    pub(super) fn held_back_by(&self, own: usize) -> bool {
        self.entering > own || !self.record.asked.is_empty()
    }

    pub(super) fn begins(&self, turn: u64) -> bool {
        let handed = self.record.out.as_ref().is_some_and(|o| o.handed);
        self.turn == turn && self.record.thread.status == Status::Starting && !handed
    }

    /// Whether its agent did not get the prompt of its turn yet.
    pub fn coming(&self) -> bool {
        let record = &self.record;
        let waits = record.out.as_ref().is_some_and(|o| !o.handed);
        record.thread.status == Status::Starting && (waits || record.unready || record.landing.is_some())
    }

    /// Show a prompt as sent after all, when the agent speaks of one that nobody knew to have arrived.
    pub fn recognise(&mut self, id: &str, prompt: &str, items: &mut Vec<Item>, emit: &mut dyn FnMut(Event)) {
        let same = |text: Option<&String>| text.is_some_and(|t| t.trim() == prompt.trim());
        let Some(fold) = self.fold.as_mut().filter(|f| !same(f.sent.as_ref())) else {
            let out = self.record.got(|o| o.stays() && same(o.text.as_ref()));
            self.record.quiet |= out.is_some_and(|o| o.prompt.news.is_some());
            return;
        };
        let record = &mut self.record;
        let late = record.comes_late(prompt);
        let Some(out) = late.or_else(|| record.got(|o| o.says(prompt))) else {
            return;
        };
        record.passes();
        if out.stays() {
            fold.sent = Some(prompt.to_owned());
            record.quiet |= out.prompt.news.is_some();
            return;
        }
        let at = record.held.iter().position(|h| h.is(&out.prompt));
        record.quiet |= at.is_none() && out.prompt.news.is_some();
        let Held { text, files, .. } = at.map_or(out.prompt, |at| record.held.remove(at));
        items.extend(fold.pause());
        let Change::Item(item) = fold.add(now(), Body::User { text, files }) else {
            return;
        };
        fold.sent = Some(prompt.to_owned());
        record.thread.status = Status::Starting;
        items.push(item.clone());
        emit(Event::Item {
            thread: id.to_owned(),
            item,
        });
        emit(self.waits(id));
    }

    /// Whether its agent ended before its turn began, and nobody has looked at that yet.
    pub fn lost_early(&self) -> bool {
        self.missed.is_some() && self.record.thread.status == Status::Starting && !self.coming()
    }
}

impl World {
    pub(super) fn may_hear(&self, id: &str, prompt: &Held) -> Result<(), Error> {
        if prompt.reports() { self.charged(id) } else { Ok(()) }
    }

    pub(super) fn begin(
        &mut self,
        id: &str,
        prompt: &Held,
        (by, from): (By, Option<usize>),
        emit: &dyn Fn(Event),
    ) -> Result<Begun, Error> {
        self.goes_on_here(id)?;
        self.may_hear(id, prompt)?;
        let said = Body::User {
            text: prompt.text.clone(),
            files: prompt.files.clone(),
        };
        self.live(id)?.look_again();
        let Change::Item(item) = self.fold(id)?.add(now(), said) else {
            return fail("no item");
        };
        let from_hand = self.comes_from_hand(id, prompt);
        let mut record = self.live(id)?.record.clone();
        let prompt = &record.takes_in(prompt, by == By::Person && from.is_some());
        record.start.iter_mut().for_each(Start::goes_on);
        if let Some(at) = from {
            record.held.remove(at);
        }
        record.out = Some(Out {
            prompt: prompt.clone(),
            item: item.id,
            from,
            ..Out::default()
        });
        record.doubt.iter_mut().for_each(|o| o.past = o.stays());
        record.untold |= record.thread.session.is_none();
        awaken(&mut record, by);
        record.ties.begins(prompt, by == By::Person, from_hand);
        record.quiet = prompt.news.is_some();
        let begins = |ledger: &mut Ledger| ledger.starts(id, prompt);
        if let Err(e) = self.store_with(id, record, std::slice::from_ref(&item), begins) {
            self.fold(id)?.take_off(item.id);
            return Err(e);
        }
        let fold = self.fold(id)?;
        fold.said = Some(item.id);
        (fold.sent, fold.turn_at) = (Some(prompt.text.clone()), Some(now()));
        let live = self.live(id)?;
        (live.turn, live.missed) = (live.turn + 1, None);
        live.flying.clear();
        let begun = Begun {
            outsider: prompt.link.clone(),
            turn: live.turn,
            item: item.id,
        };
        live.announce_turn(id, item, from.is_some(), emit);
        Ok(begun)
    }

    pub(super) fn retract(&mut self, id: &str, item: u64, emit: &dyn Fn(Event)) -> Result<Option<bool>, Error> {
        self.fold(id)?;
        let mut record = self.live(id)?.record.clone();
        let Some(at) = record.joining.iter().position(|j| j.item == item) else {
            return Ok(None);
        };
        let back = record.joining.remove(at);
        if back.from.is_none() {
            record.takes_back_urged(&back.prompt);
        }
        match back.from {
            Some(at) => record.held.insert(at.min(record.held.len()), back.prompt),
            None => record.took.retain(|name| back.prompt.once.as_ref() != Some(name)),
        }
        self.takes_back(id, record, item, emit).map(Some)
    }

    fn takes_back(&mut self, id: &str, record: Record, item: u64, emit: &dyn Fn(Event)) -> Result<bool, Error> {
        self.fold(id)?.take_out(item);
        let live = self.live(id)?;
        let before = live.record.thread.clone();
        live.unsaved.retain(|i| i.id != item);
        live.gone.push(item);
        live.record = record;
        let next = live.settled(id, &mut |e| emit(e));
        self.follow(id, &[], (&before, false), now(), &mut |e| emit(e));
        self.look_above(&before, now(), &mut |e| emit(e));
        let live = self.live(id)?;
        emit(live.waits(id));
        emit(Event::Thread {
            thread: Box::new(live.record.thread.clone()),
        });
        emit(Event::Resync);
        self.note(id, |_| {})?;
        Ok(next)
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

    pub(super) fn give_up(
        &mut self,
        id: &str,
        why: Option<&str>,
        back: bool,
        emit: &dyn Fn(Event),
    ) -> Result<(), Error> {
        self.fold(id)?;
        let mut record = self.live(id)?.record.clone();
        let out = record.out.take().filter(|o| back || o.prompt.wakes());
        record.doubts(out.clone().filter(|o| o.unsure));
        let stays = out.as_ref().filter(|o| o.stays()).map(|o| (o.text.clone(), o.item));
        let out = out.filter(|o| !o.stays() && o.prompt.news.is_none());
        let gone = out.map(|out| {
            let at = out.from.unwrap_or(0).min(record.held.len());
            let failed = why.is_some();
            record
                .held
                .insert(at, if failed { out.prompt } else { free(out.prompt) });
            out.item
        });
        if !record.thread.control {
            record.drop_reports();
        }
        record.due = why.is_none();
        if why.is_some() {
            record.hold_all();
        }
        let awaits = !self.live(id)?.flying.is_empty();
        let ended = if why.is_some() { Status::Failed } else { Status::Idle };
        record.ends(ended, awaits);
        (record.thread.error, record.thread.updated) = (why.map(str::to_owned), now());
        let fold = self.fold(id)?;
        fold.drop_turn();
        if let Some((text, item)) = stays {
            fold.awaits(text, item);
        }
        record.turns = Some(0);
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

    pub(super) fn waits_first(
        &mut self,
        id: &str,
        prompt: Held,
        from: Option<usize>,
        emit: &dyn Fn(Event),
    ) -> Result<(), Error> {
        self.keep(id, |r| {
            let rests = !r.stop_open();
            if let Some(at) = from {
                r.held.remove(at);
                r.held.insert(0, Held { rests, ..prompt });
            } else {
                r.take(&prompt);
                r.put_first(Held { rests, ..prompt });
            }
            r.due |= !rests && !r.thread.status.busy();
        })?;
        emit(self.live(id)?.waits(id));
        Ok(())
    }

    fn goes_when_it_can(&mut self, id: &str, at: usize, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let awaits = !self.live(id)?.flying.is_empty();
        self.keep(id, |r| {
            let prompt = r.held.remove(at);
            let prompt = r.sent_by_hand(&prompt);
            r.held.insert(0, prompt);
            r.go_on_with(awaits);
            r.due = true;
        })?;
        emit(self.live(id)?.waits(id));
        self.says_open(id, true, emit).ok();
        Ok(())
    }

    fn hold(&mut self, id: &str, prompt: Held, by: By, emit: &dyn Fn(Event)) -> Result<(), Error> {
        self.keep(id, |r| {
            r.take(&prompt);
            let stopped = r.held.iter().position(|h| h.rests).filter(|_| by == By::Person);
            r.held.insert(stopped.unwrap_or(r.held.len()), prompt);
            if by == By::Person {
                r.go_on();
                r.going = None;
            }
            r.due |= !r.thread.status.busy();
        })?;
        emit(self.live(id)?.waits(id));
        self.says_open(id, true, emit).ok();
        Ok(())
    }
}

impl Hub {
    /// Send a prompt, or hold it until the running turn ends.
    pub fn send(self: &Arc<Self>, id: &str, text: &str, files: Vec<String>) -> Result<(), Error> {
        self.accept(id, Held::of_person(text.to_owned(), files))
    }

    /// The same for a message that no person sends now: it waits while the thread is held back.
    pub fn send_itself(self: &Arc<Self>, id: &str, text: &str) -> Result<(), Error> {
        self.accept_itself(id, Held::of_service(text.to_owned()), |_| Ok(()))
    }

    pub(crate) fn accept(self: &Arc<Self>, id: &str, prompt: Held) -> Result<(), Error> {
        self.take_up(id, prompt, (By::Person, None), |_| Ok(()))
    }

    pub(crate) fn accept_itself(
        self: &Arc<Self>,
        id: &str,
        prompt: Held,
        may: impl FnOnce(&mut World) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.take_up(id, prompt, (By::Itself, None), may)
    }

    pub(super) fn take_up(
        self: &Arc<Self>,
        id: &str,
        prompt: Held,
        (by, way): (By, Option<Since>),
        may: impl FnOnce(&mut World) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if prompt.text.trim().is_empty() && prompt.files.is_empty() {
            return fail("Write a message first");
        }
        let (mut world, late) = self.after_kept(id);
        may(&mut world)?;
        let emit = |e| self.emit(e);
        let live = world.live(id)?;
        if way.is_some_and(|since| live.overtaken(since)) {
            return world.waits_first(id, prompt, None, &emit);
        }
        let held_back = late || by == By::Itself && live.keeps_back(&prompt, way.is_some());
        if live.record.thread.status.busy() || held_back {
            return world.hold(id, prompt, by, &emit);
        }
        if by == By::Itself && live.record.comes_after(&prompt) {
            world.hold(id, prompt, by, &emit)?;
            drop(world);
            self.send_due(id).ok();
            return Ok(());
        }
        let begun = world.begin(id, &prompt, (by, None), &emit)?;
        drop(world);
        self.set_off(id, begun, prompt, |_| Ok(()));
        Ok(())
    }

    fn stays_put(&self, id: &str, why: &Error) {
        if self.world().thread(id).is_err() {
            return;
        }
        let text = format!("A message did not go and waits again: {}", why.0);
        self.health.journal.write(Level::Bad, &text);
        let mut world = self.world();
        let limit = world.thread(id).ok().and_then(|t| t.limit.as_ref());
        if limit.is_none_or(|l| l.resume.is_some()) {
            return;
        }
        let waits = |r: &mut Record| {
            (r.thread.limit, r.due) = (None, false);
            r.hold_all();
        };
        world.note(id, waits).ok();
        if let Ok(thread) = world.thread(id).cloned().map(Box::new) {
            self.emit(Event::Thread { thread });
        }
    }

    /// Start a turn with a prompt that waits, the first one when none is named. Returns whether it did: not while one runs. While a change has to be made it is the first to go after that.
    pub fn send_waiting(self: &Arc<Self>, id: &str, which: Option<&Held>) -> Result<bool, Error> {
        let (mut world, late) = self.after_kept(id);
        if world.thread(id)?.status.busy() {
            return Ok(false);
        }
        let record = &world.live(id)?.record;
        let at = which.map_or(Some(0), |prompt| record.place(prompt));
        let found = at.and_then(|at| Some((at, record.held.get(at)?.clone())));
        let (at, prompt) = found.ok_or_else(|| Error(GONE.into()))?;
        if late && !world.goes_anyway(id, &prompt) {
            return world.goes_when_it_can(id, at, &|e| self.emit(e)).map(|()| true);
        }
        let begun = world.begin(id, &prompt, (By::Person, Some(at)), &|e| self.emit(e))?;
        drop(world);
        self.set_off(id, begun, prompt, |_| Ok(()));
        Ok(true)
    }

    /// Go on with the first prompt that waits, when the last turn ended in a way that allows it. When it cannot start, the log says so, and so does a thread that stays at its usage limit.
    pub fn send_due(self: &Arc<Self>, id: &str) -> Result<bool, Error> {
        self.send_next(id, |_| true).inspect_err(|why| self.stays_put(id, why))
    }

    /// The same for a thread that nobody put away and that nothing else holds.
    pub fn send_quiet(self: &Arc<Self>, id: &str) -> Result<bool, Error> {
        self.send_next(id, in_reach)
    }

    fn send_next(self: &Arc<Self>, id: &str, may: fn(&Thread) -> bool) -> Result<bool, Error> {
        let (mut world, late) = self.after_kept(id);
        let stays = world.live(id)?.held_back() || !may(world.thread(id)?);
        let anyway = world.next_anyway(id).filter(|_| late);
        if (late && anyway.is_none()) || stays || world.thread(id)?.status.busy() {
            return Ok(false);
        }
        if !late && world.put_together(id)? {
            self.emit(world.live(id)?.waits(id));
        }
        let record = &world.live(id)?.record;
        let next = anyway
            .or_else(|| record.goes_on())
            .and_then(|at| Some((at, record.held.get(at)?.clone())));
        let Some((at, prompt)) = next else {
            return Ok(false);
        };
        let begun = world.begin(id, &prompt, (By::Itself, Some(at)), &|e| self.emit(e))?;
        drop(world);
        self.set_off(id, begun, prompt, |_| Ok(()));
        Ok(true)
    }

    /// Send what still waited in threads whose turn ended just before the service stopped.
    pub fn send_left(self: &Arc<Self>) {
        let world = self.world();
        let records = world.threads.values().map(|l| &l.record);
        let left = records.filter(|r| {
            let quiet = !r.thread.status.busy() && in_reach(&r.thread);
            quiet && r.goes_on().is_some()
        });
        let left: Vec<String> = left.map(|r| r.thread.id.clone()).collect();
        drop(world);
        for id in left {
            self.send_quiet(&id).ok();
        }
    }

    /// The same while shed is there, for what the disk did not take at first.
    pub fn send_kept(self: &Arc<Self>) {
        if self.world().hears {
            self.send_left();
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
            let done = before(&hub).and_then(|()| hub.deliver(&id, &begun, &prompt));
            if let Err(e) = done
                && !hub.waits_again(&id, begun.item, &e).unwrap_or(false)
            {
                if stays_here(&e) {
                    hub.waits_open(&id, begun.turn);
                } else {
                    hub.failed(&id, begun.turn, &e);
                }
            }
        });
    }

    fn waits_again(self: &Arc<Self>, id: &str, item: u64, why: &Error) -> Result<bool, Error> {
        let mut world = self.world();
        world.fold(id)?;
        let mut record = world.live(id)?.record.clone();
        let Some(back) = turned_back(&mut record, item, why) else {
            return Ok(false);
        };
        let lost = back.prompt.reports() && !record.thread.control && record.drop_reports();
        world.fold(id)?.sent.take_if(|sent| back.text.as_ref() == Some(sent));
        let next = world.takes_back(id, record, item, &|e| self.emit(e))?;
        if lost {
            let text = astray(back.text.is_some()).into();
            world.say(id, &|e| self.emit(e), Body::Note { text }).ok();
        }
        drop(world);
        let what = if lost {
            astray(back.text.is_some())
        } else {
            "A message did not go and waits again"
        };
        let text = format!("{what}: {}", why.0);
        self.health.journal.write(Level::Bad, &text);
        self.go_further(id, next);
        Ok(true)
    }

    pub(crate) fn current(&self, id: &str, turn: u64) -> Result<(), Error> {
        if self.world().live(id)?.turn == turn {
            return Ok(());
        }
        fail("This turn was stopped")
    }

    pub(super) fn arrived(&self, id: &str, item: u64) -> Result<(), Error> {
        let mut world = self.world();
        let record = &world.live(id)?.record;
        let out = record.out.as_ref().filter(|o| o.item == item);
        let passed = record.joining.iter().find(|j| j.item == item && j.brings);
        let text = out.and_then(|o| o.text.clone());
        if let Some(text) = text.or_else(|| passed.map(|j| j.text.clone())) {
            world.takes_off(id, &text);
        }
        world.note(id, |r| {
            r.has(item);
        })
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
            Ok(None) => drop(self.bury_as(id, turn, &kind)),
            Ok(Some(_)) => {
                let mut world = self.world();
                if let Some(live) = world.live(id).ok().filter(|l| l.turn == turn) {
                    live.missed = None;
                }
            }
            Err(_) => {}
        }
    }

    /// A turn failed before the agent had its prompt. Nothing changes when another turn began or this one runs.
    pub fn failed(&self, id: &str, turn: u64, why: &Error) {
        let mut world = self.world();
        if !world.live(id).is_ok_and(|l| l.begins(turn)) {
            return;
        }
        world.give_up(id, Some(&why.0), true, &|e| self.emit(e)).ok();
        drop(world);
        let text = format!("A thread failed: {}", why.0);
        self.health.journal.write(Level::Bad, &text);
    }
}
