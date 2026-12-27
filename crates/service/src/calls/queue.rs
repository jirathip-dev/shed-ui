use std::io::ErrorKind;
use std::sync::Arc;

use shed_client::Calls as _;
use shed_ui_core::{Body, Event, Item, Reply, Status};

use super::launch::{GONE, JITTER};
use crate::db::{Held, Joining};
use crate::fold::Change;
use crate::hub::{Hub, World};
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

fn never_went(e: &shed_client::Error) -> bool {
    match e {
        shed_client::Error::Io { source, .. } => {
            matches!(source.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused)
        }
        shed_client::Error::Bad(_) => false,
        _ => true,
    }
}

impl World {
    fn join(
        &mut self,
        id: &str,
        prompt: &Held,
        (sent, from): (&str, Option<usize>),
        emit: &dyn Fn(Event),
    ) -> Result<Option<u64>, Error> {
        let mut record = self.live(id)?.record.clone();
        let status = record.thread.status;
        let giving = record.joining.iter().any(|j| !j.handed);
        if !status.busy() || status == Status::Starting || record.end.is_some() || giving {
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
            prompt: prompt.clone(),
            text: sent.to_owned(),
            from,
            ..Joining::default()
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
        let live = world.live(id)?;
        let (turn, open) = (live.turn, !live.record.joining.is_empty());
        drop(world);
        match self.send_waiting(id, 0, Some(&prompt)) {
            Ok(false) => {}
            Err(e) if e.0 != GONE => return Err(e),
            Ok(true) | Err(_) => return Ok(Reply::Done),
        }
        if !prompt.keeps_out() && !open {
            self.interrupt(id, turn)?;
        }
        Ok(Reply::Done)
    }

    pub(super) fn resume(self: &Arc<Self>, id: &str) -> Result<Reply, Error> {
        self.send_waiting(id, 0, None).map(|_| Reply::Done)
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

    fn joins(self: &Arc<Self>, id: &str, prompt: &Held, from: Option<usize>) -> Result<bool, Error> {
        let Some(name) = self.running(id)?.filter(|_| !prompt.keeps_out()) else {
            return Ok(false);
        };
        let session = self.shed().get(&name)?.session;
        if session.is_none_or(|s| s.capabilities.steer != Some(true)) {
            return Ok(false);
        }
        let whole = self.brief(prompt)?;
        let emit = |e| self.emit(e);
        let Some(item) = self.world().join(id, prompt, (&whole.text, from), &emit)? else {
            return Ok(false);
        };
        let refused = |e: Error| {
            let Some(next) = self.world().retract(id, item, &emit)? else {
                return Ok(true);
            };
            self.go_further(id, next);
            Err(e)
        };
        let files = match self.attach(&name, &whole) {
            Ok(files) => files,
            Err(e) => return refused(e),
        };
        let open = self.world().live(id)?.record.joining.iter().any(|j| j.item == item);
        if !open {
            return Ok(true);
        }
        match self.steer(&name, &whole, files, item) {
            Ok(()) => self.arrived(id, item)?,
            Err(e) if never_went(&e) => return refused(e.into()),
            Err(_) => {}
        }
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
