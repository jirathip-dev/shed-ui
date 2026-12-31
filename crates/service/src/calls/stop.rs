use std::sync::{Arc, PoisonError};
use std::time::Instant;

use shed_client::Calls as _;
use shed_client::proto::{ErrorCode, EventKind};
use shed_ui_core::deed::EARLY;
use shed_ui_core::{Event, Status, Thread};

use super::launch::JITTER;
use super::queue::never_went;
use crate::cloud::PATIENCE;
use crate::db::{Asked, Record, StopBy, new_key};
use crate::hub::{Hub, Live, World};
use crate::{Error, fail, now};

const STOPPED: &str = "The agent was stopped before it said whether it got your message. Work it still had in the \
    background ended with it";
const SILENT: &str = "The agent did not say for 2 minutes whether it got your message, so it was stopped. Work it \
    still had in the background ended with it";

enum Told {
    Ended,
    Gone,
    Refused(Error),
    Unsure(Error),
}

impl From<Result<(), shed_client::Error>> for Told {
    fn from(said: Result<(), shed_client::Error>) -> Self {
        match said {
            Ok(()) => Self::Ended,
            Err(e) if e.is(ErrorCode::NoSuchTerminal) => Self::Gone,
            Err(e) if never_went(&e) => Self::Refused(e.into()),
            Err(e) => Self::Unsure(e.into()),
        }
    }
}

/// Whether something may still be done to a thread.
pub type May<'a> = dyn Fn(&World, &str) -> Result<(), Error> + Sync + 'a;

struct Flight {
    hub: Arc<Hub>,
    id: String,
    n: u64,
}

impl Drop for Flight {
    fn drop(&mut self) {
        let mut world = self.hub.world();
        let flies = world.live(&self.id).is_ok_and(|l| l.flying.contains(&self.n));
        if flies {
            let lost = Told::Unsure(Error("Nobody knows whether it stopped".into()));
            world
                .answered(&self.id, self.n, &lost, false, &|e| self.hub.emit(e))
                .ok();
        }
        drop(world);
        if flies {
            self.hub.release(&self.id, false);
        }
    }
}

/// The turn in which something wants to be done, and when that began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Since {
    turn: u64,
    pub(crate) began: u64,
    pub(crate) n: u64,
}

impl Live {
    /// Its turn and the moment, for [`Self::goes_on_since`] and [`Self::overtaken`].
    pub fn since(&self) -> Since {
        Since {
            turn: self.turn,
            began: self.record.began,
            n: new_key(),
        }
    }

    /// Whether the same turn still runs, and no stop is meant for it or has ended it since.
    pub fn goes_on_since(&self, then: Since) -> bool {
        let [_, ended] = self.record.ended;
        self.record.asked.is_empty() && self.turn == then.turn && ended < then.n && self.record.held_stop().is_none()
    }

    /// Whether an explicit stop was asked for since then, as far as shed did not refuse it.
    pub fn overtaken(&self, then: Since) -> bool {
        let [ended, _] = self.record.ended;
        let later = |a: &Asked| !a.silence && a.n > then.n;
        ended > then.n || self.record.asked.iter().any(later)
    }

    /// Take the marks away since the turn they are for is over. Returns whether everything that waits has to stay.
    pub fn end_marks(&mut self) -> bool {
        self.flying.clear();
        self.record.end_marks()
    }

    /// What the thread says when messages get lost with an agent that was stopped.
    pub fn why_stopped(&self) -> &'static str {
        if self.record.stopper().is_some() {
            STOPPED
        } else {
            SILENT
        }
    }
}

impl World {
    /// Whether the agent of a thread may still do what it began then.
    pub fn still(&self, own: &str, since: Since) -> Result<(), Error> {
        let Some(live) = self.threads.get(own) else {
            return fail("This thread is gone");
        };
        if live.goes_on_since(since) {
            return Ok(());
        }
        if live.record.began != since.began {
            return fail("Another turn began since then");
        }
        if live.record.awaits_earlier_stop() {
            return fail("A stop in this thread is not settled yet");
        }
        if let Some(by) = live.record.stopper().or_else(|| live.record.held_stop()) {
            return fail(by.reason());
        }
        if live.overtaken(since) {
            let by = live.record.last_stop.map_or(StopBy::Other, |(_, by)| by);
            return fail(by.reason());
        }
        if !live.record.asked.is_empty() {
            return fail("This call cannot go on");
        }
        fail("That turn is over")
    }

    /// Whether the turn that was named as it began still runs.
    pub fn runs(&self, id: &str, turn: u64) -> Result<(), Error> {
        let Some(live) = self.threads.get(id) else {
            return fail("That thread is gone");
        };
        if live.record.began > turn {
            return fail("Another turn began since then");
        }
        if live.record.began == turn && live.record.thread.status.busy() {
            Ok(())
        } else {
            fail("That turn is over")
        }
    }

    fn mark(&mut self, ids: &[String], by: Option<StopBy>) -> Result<u64, Error> {
        let (n, at) = (new_key(), now());
        let flying = ids.iter().filter_map(|id| self.threads.get(id));
        let flying = flying.flat_map(|l| l.flying.iter().copied()).collect();
        self.store_all(ids, |r| {
            r.thin_marks(&flying);
            r.asked.push(Asked {
                n,
                at,
                began: Some(r.began),
                silence: by.is_none(),
                by: by.unwrap_or(StopBy::Other),
                taken: false,
            });
            if ids.first() != Some(&r.thread.id) {
                r.ties.hushed = r.began;
            }
        })?;
        for id in ids {
            self.live(id)?.flying.insert(n);
        }
        Ok(n)
    }

    pub(crate) fn stopped(&mut self, id: &str, emit: &dyn Fn(Event)) -> Result<(), Error> {
        self.fold(id)?;
        let live = self.live(id)?;
        let (turn, status) = (live.turn, live.record.thread.status);
        live.why = Some(live.why_stopped());
        let explicit = live.record.stopper().is_some();
        live.end_marks();
        if status.busy() {
            live.record.drop_left();
        }
        if explicit {
            live.record.rest();
        }
        if status == Status::Starting && !live.lost_early() {
            live.turn += 1;
            return self.give_up(id, Some(EARLY), false, emit);
        }
        self.bury(id, turn, &EventKind::Killed, &mut |e| emit(e))?;
        if self.live(id)?.why.take().is_some() {
            self.note(id, Record::drop_left)?;
            self.tell(id, emit)?;
        }
        Ok(())
    }

    fn cancelled(&mut self, id: &str, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let live = self.live(id)?;
        let over = !live.record.thread.status.busy();
        for mark in &mut live.record.asked {
            mark.taken |= over || !live.flying.contains(&mark.n);
        }
        if over {
            live.end_marks();
        }
        live.record.thin_marks(&live.flying);
        self.note(id, Record::rest)?;
        self.tell(id, emit)
    }

    fn tell(&self, id: &str, emit: &dyn Fn(Event)) -> Result<(), Error> {
        emit(Event::Thread {
            thread: Box::new(self.thread(id)?.clone()),
        });
        Ok(())
    }

    fn answered(&mut self, id: &str, n: u64, told: &Told, kill: bool, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let live = self.live(id)?;
        live.flying.remove(&n);
        if live.record.asked.iter().all(|a| a.n != n) {
            return Ok(());
        }
        match told {
            Told::Ended if !kill => return self.cancelled(id, emit),
            Told::Ended | Told::Gone => return self.stopped(id, emit),
            Told::Refused(_) => {
                live.record.asked.retain(|a| a.n != n);
                live.record.ties.hushed = 0;
            }
            Told::Unsure(_) if live.record.thread.awaits().is_some() => live.record.drop_left(),
            Told::Unsure(_) => {}
        }
        if !live.record.thread.status.busy() && live.flying.is_empty() {
            live.end_marks();
        }
        live.record.thin_marks(&live.flying);
        self.note(id, |_| {})?;
        self.tell(id, emit)
    }
}

impl Hub {
    /// Stop the running turn. What waits stays until the user goes on.
    pub fn stop(self: &Arc<Self>, id: &str) -> Result<(), Error> {
        self.stop_when(id, StopBy::Person, &|_, _| Ok(())).map(drop)
    }

    /// The same for each of the thread and its helpers that `may` still allows at the moment of the change. Returns how many helpers go on because it does not. One that shed does not stop is named in the error, and keeps nobody else from stopping.
    pub fn stop_when(self: &Arc<Self>, id: &str, by: StopBy, may: &May<'_>) -> Result<usize, Error> {
        let (n, helpers, forbidden) = {
            let mut world = self.world();
            may(&world, id)?;
            let busy = world.tasks(id).into_iter().filter(Thread::active);
            let (mine, others): (Vec<_>, Vec<_>) = busy.partition(|t| may(&world, &t.id).is_ok());
            let ids = std::iter::once(id).chain(mine.iter().map(|t| t.id.as_str()));
            let n = world.mark(&ids.map(str::to_owned).collect::<Vec<_>>(), Some(by))?;
            (n, mine, others.len())
        };
        let flight = |id: &str| Flight {
            hub: Arc::clone(self),
            id: id.to_owned(),
            n,
        };
        std::thread::scope(|scope| {
            let own = flight(id);
            let each = |task: Thread| {
                let flight = flight(&task.id);
                (task, scope.spawn(move || self.stop_marked(&flight, may)))
            };
            let all: Vec<_> = helpers.into_iter().map(each).collect();
            let own = self.stop_marked(&own, may);
            let done = all
                .into_iter()
                .map(|(task, one)| (task, one.join().unwrap_or_else(|_| fail("It broke"))));
            self.stopped_all(own, done, may).map(|left| left + forbidden)
        })
    }

    fn stop_marked(self: &Arc<Self>, Flight { id, n, .. }: &Flight, may: &May<'_>) -> Result<(), Error> {
        let stopping = Arc::clone(&self.world().live(id)?.stopping);
        let _one = stopping.lock().unwrap_or_else(PoisonError::into_inner);
        let mut world = self.world();
        if world.live(id)?.record.asked.iter().all(|a| a.n != *n) {
            return Ok(());
        }
        let record = &world.live(id)?.record;
        let left = record.thread.awaits().is_some();
        let alone = record.left.is_free() && record.thread.status == Status::Approval;
        let kill = left || alone || !record.joining.is_empty() || record.thread.status == Status::Starting;
        let forbidden = may(&world, id).err();
        drop(world);
        let told = forbidden.map_or_else(|| self.cease(id, kill), Told::Refused);
        self.settle_stop(id, *n, told, kill)
    }

    fn stopped_all(
        &self,
        own: Result<(), Error>,
        helpers: impl Iterator<Item = (Thread, Result<(), Error>)>,
        may: &May<'_>,
    ) -> Result<usize, Error> {
        let (mut left, mut wrong) = (0, Vec::new());
        wrong.extend(own.err().map(|e| e.0));
        for (task, done) in helpers {
            let Err(why) = done else { continue };
            if may(&self.world(), &task.id).is_ok() {
                wrong.push(format!(
                    "Its helper \u{201c}{}\u{201d} was not stopped: {}",
                    task.title, why.0
                ));
            } else {
                left += 1;
            }
        }
        if wrong.is_empty() {
            Ok(left)
        } else {
            fail(wrong.join(". "))
        }
    }

    fn settle_stop(self: &Arc<Self>, id: &str, n: u64, told: Told, kill: bool) -> Result<(), Error> {
        let settled = self.world().answered(id, n, &told, kill, &|e| self.emit(e));
        let ended = kill && matches!(told, Told::Ended | Told::Gone);
        self.release(id, ended);
        match told {
            Told::Refused(e) | Told::Unsure(e) => Err(e),
            Told::Ended | Told::Gone => settled,
        }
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
        let n = world.mark(&[id.to_owned()], None)?;
        drop(world);
        let _flight = Flight {
            hub: Arc::clone(self),
            id: id.to_owned(),
            n,
        };
        let told = name.map_or(Told::Gone, |name| self.end_agent(&name, true));
        self.settle_stop(id, n, told, true)
    }

    pub(super) fn interrupt(self: &Arc<Self>, id: &str, turn: u64) -> Result<(), Error> {
        let stopping = Arc::clone(&self.world().live(id)?.stopping);
        let _one = stopping.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.world().at_work(id, turn) {
            return Ok(());
        }
        match self.cease(id, false) {
            Told::Ended => {}
            Told::Gone => self.bury(id, turn)?,
            Told::Refused(e) | Told::Unsure(e) => return Err(e),
        }
        Ok(())
    }

    pub(super) fn found_gone(&self, id: &str, turn: u64) -> Result<bool, Error> {
        let stopping = Arc::clone(&self.world().live(id)?.stopping);
        let _one = stopping.lock().unwrap_or_else(PoisonError::into_inner);
        self.lay_down(id, turn)
    }

    pub(super) fn lay_down(&self, id: &str, turn: u64) -> Result<bool, Error> {
        let mut world = self.world();
        world.bury(id, turn, &EventKind::Killed, &mut |e| self.emit(e))
    }

    pub(super) fn release(self: &Arc<Self>, id: &str, ended: bool) {
        let due = self.world().live(id).is_ok_and(|l| {
            let record = &l.record;
            !record.thread.status.busy() && !l.held_back() && record.goes_on().is_some()
        });
        if due || ended {
            self.go_further(id, due);
        }
    }

    fn cease(&self, id: &str, kill: bool) -> Told {
        let name = match self.running(id) {
            Ok(Some(name)) => name,
            Ok(None) => return Told::Gone,
            Err(e) => return Told::Refused(e),
        };
        let shed = self.shed();
        if kill && self.world().off_cloud(id).is_err() {
            return shed.timeout(Some(PATIENCE)).kill(&name).map(drop).into();
        }
        self.end_agent(&name, kill)
    }

    fn end_agent(&self, name: &str, kill: bool) -> Told {
        let shed = self.shed();
        let said = if kill {
            shed.kill(name).map(drop)
        } else {
            shed.cancel(name)
        };
        said.into()
    }

    pub(super) fn may_begin(&self, id: &str, turn: u64) -> Result<(), Error> {
        let stopping = Arc::clone(&self.world().live(id)?.stopping);
        drop(stopping.lock().unwrap_or_else(PoisonError::into_inner));
        let mut world = self.world();
        let live = world.live(id)?;
        if live.turn == turn && !live.record.asked.is_empty() {
            world.stopped(id, &|e| self.emit(e))?;
        }
        drop(world);
        self.current(id, turn)
    }
}
