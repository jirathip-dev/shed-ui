use std::sync::{Arc, PoisonError};
use std::time::Instant;

use shed_client::Calls as _;
use shed_client::proto::{ErrorCode, EventKind};
use shed_ui_core::{Event, Status};

use super::launch::JITTER;
use super::queue::never_went;
use crate::db::{Asked, Record};
use crate::hub::{Hub, World};
use crate::{Error, now};

/// Why a thread stands as failed that was stopped before its turn.
pub const EARLY: &str = "Stopped before the agent started";
const STOPPED: &str = "The agent was stopped before it said whether it got your message. Work it still had in the \
    background ended with it";
const SILENT: &str = "The agent did not say for 2 minutes whether it got your message, so it was stopped. Work it \
    still had in the background ended with it";

#[derive(Clone, Copy)]
struct Press {
    turn: u64,
    kill: bool,
    older: Option<Asked>,
    stood: u64,
}

impl Asked {
    /// What the thread says about it when messages get lost with the agent.
    pub const fn why(self) -> &'static str {
        if self.silence { SILENT } else { STOPPED }
    }
}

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

impl World {
    fn press(&mut self, id: &str, silence: bool) -> Result<Press, Error> {
        let older = self.live(id)?.record.asked;
        let silence = silence && older.is_none_or(|a| a.silence);
        self.keep(id, |r| r.asked = Some(Asked { at: now(), silence }))?;
        let live = self.live(id)?;
        let record = &live.record;
        let asked = Press {
            turn: live.turn,
            kill: !record.joining.is_empty() || record.thread.status == Status::Starting,
            older,
            stood: live.stands,
        };
        live.awaits = Some(live.turn);
        if !silence {
            live.presses += 1;
            live.stands = live.presses;
        }
        Ok(asked)
    }

    pub(crate) fn stopped(&mut self, id: &str, by: Asked, emit: &dyn Fn(Event)) -> Result<(), Error> {
        self.fold(id)?;
        let live = self.live(id)?;
        let (turn, status) = (live.turn, live.record.thread.status);
        live.why = Some(by.why());
        live.record.asked = None;
        if !by.silence {
            live.record.rest();
        }
        if status == Status::Starting && !live.lost_early() {
            live.turn += 1;
            return self.give_up(id, EARLY, false, emit);
        }
        self.bury(id, turn, &EventKind::Killed, &mut |e| emit(e))?;
        if self.live(id)?.why.take().is_some() {
            self.note(id, |_| {})?;
            self.tell(id, emit)?;
        }
        Ok(())
    }

    fn cancelled(&mut self, id: &str, emit: &dyn Fn(Event)) -> Result<(), Error> {
        self.note(id, Record::rest)?;
        self.tell(id, emit)
    }

    fn tell(&self, id: &str, emit: &dyn Fn(Event)) -> Result<(), Error> {
        emit(Event::Thread {
            thread: Box::new(self.thread(id)?.clone()),
        });
        Ok(())
    }

    fn answered(&mut self, id: &str, asked: Press, told: &Told, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let live = self.live(id)?;
        live.awaits = None;
        if matches!(told, Told::Refused(_)) {
            live.stands = asked.stood;
        }
        let Some(by) = live.record.asked.filter(|_| live.turn == asked.turn) else {
            return Ok(());
        };
        match told {
            Told::Ended if !asked.kill => return self.cancelled(id, emit),
            Told::Ended | Told::Gone => return self.stopped(id, by, emit),
            Told::Refused(_) => self.note(id, |r| {
                r.asked = asked.older;
                r.unanswered();
            })?,
            Told::Unsure(_) => self.note(id, |r| {
                r.unanswered();
            })?,
        }
        self.tell(id, emit)
    }
}

impl Hub {
    /// Stop the running turn. What waits stays until the user goes on.
    pub fn stop(self: &Arc<Self>, id: &str) -> Result<(), Error> {
        self.stop_when(id, &|_, _| Ok(())).map(drop)
    }

    /// The same for each of the thread and its helpers that `may` still allows at the moment of the change. Returns how many helpers go on.
    pub fn stop_when(
        self: &Arc<Self>,
        id: &str,
        may: &dyn Fn(&World, &str) -> Result<(), Error>,
    ) -> Result<usize, Error> {
        let helpers = {
            let world = self.world();
            may(&world, id)?;
            world.tasks(id)
        };
        let mut left = 0;
        for task in helpers.iter().filter(|t| t.status.busy()) {
            if let Err(why) = self.stop_when(&task.id, may) {
                if may(&self.world(), &task.id).is_ok() {
                    return Err(why);
                }
                left += 1;
            }
        }
        self.stop_one(id, may)?;
        Ok(left)
    }

    fn stop_one(self: &Arc<Self>, id: &str, may: &dyn Fn(&World, &str) -> Result<(), Error>) -> Result<(), Error> {
        let stopping = Arc::clone(&self.world().live(id)?.stopping);
        let _one = stopping.lock().unwrap_or_else(PoisonError::into_inner);
        let mut world = self.world();
        may(&world, id)?;
        let asked = world.press(id, false)?;
        drop(world);
        let told = self.cease(id, asked.kill);
        self.settle_stop(id, asked, told)
    }

    fn settle_stop(self: &Arc<Self>, id: &str, asked: Press, told: Told) -> Result<(), Error> {
        let settled = self.world().answered(id, asked, &told, &|e| self.emit(e));
        let ended = asked.kill && matches!(told, Told::Ended | Told::Gone);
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
        let asked = world.press(id, true)?;
        drop(world);
        let told = name.map_or(Told::Gone, |name| self.end_agent(&name, true));
        self.settle_stop(id, asked, told)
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
        if let (Some(asked), true) = (world.live(id)?.record.asked, world.live(id)?.turn == turn) {
            world.stopped(id, asked, &|e| self.emit(e))?;
        }
        drop(world);
        self.current(id, turn)
    }
}
