mod jobs;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use shed_client::Calls as _;
use shed_client::proto::{ChildProc, ErrorCode, EventKind, Reported};
use shed_ui_core::{Event, Reply, Runs, Status, fmt};

use crate::db::Record;
use crate::hub::{Hub, World};
use crate::{Error, moment, now, ports};
use jobs::{Job, LONGEST, alive, foremost, jobs};

const WORD: u64 = 2;
const GOES_ON: u64 = 15;
const QUIET: u64 = 60;
const STEP: u64 = 5;
const SLOW: u64 = 60 * 60;
const YOUNG: u64 = 120;
const SELDOM: u64 = 60;
const SHOWN: usize = 80;
const SPARED: &str = "spared";
const LISTED: &str = "running: ";
const TIDIES: &str = "Compact conversation";

type Spared = BTreeSet<String>;

/// What an agent left running when its turn ended, and whether anybody still has to hear of that end.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Left {
    pub jobs: Vec<Job>,
    /// Its turn came to its own end, and that was not told yet.
    pub owed: bool,
    /// Since when somebody waits for it.
    pub since: u64,
    /// Until when it waits for shed's word on what the agent left running.
    pub word: Option<u64>,
    /// Until when it waits for the agent to go on by itself.
    pub until: Option<u64>,
    /// What the agent did last without a turn. Shed tells of no such turn and of no end of it.
    pub acts: Option<Act>,
    /// Calls still waiting for another thread, only while this service is running.
    #[serde(skip)]
    pub waits: BTreeSet<u64>,
    /// The person put the thread away while a command of it had to end. It comes back only when something is wrong.
    pub put_away: bool,
    /// Shed says what this agent leaves running. An older one does not.
    pub told: bool,
    /// In how many turns the agent is, as far as shed told.
    pub turns: Option<usize>,
}

/// Something that an agent does by itself, without a prompt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Act {
    pub at: u64,
    /// It is a tool that still runs.
    pub tool: bool,
}

impl Act {
    const fn past(self, now: u64) -> bool {
        now.saturating_sub(self.at) >= if self.tool { LONGEST } else { QUIET }
    }
}

const fn says(kind: &EventKind) -> bool {
    answers(kind) || lists(kind) || goes_on(kind)
}

/// Whether an event says that the agent got an answer.
pub const fn answers(kind: &EventKind) -> bool {
    matches!(kind, EventKind::Approved { .. } | EventKind::QuestionClosed { .. })
}

/// Whether an event says which commands an agent left running.
pub const fn lists(kind: &EventKind) -> bool {
    matches!(kind, EventKind::State(_) | EventKind::Exited { .. } | EventKind::Killed)
}

/// Whether an event says that the agent goes on by itself when no turn runs.
pub const fn goes_on(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Text { parent_call: None, .. } | EventKind::Plan { parent_call: None, .. }
    )
}

fn in_tool(said: &Reported) -> bool {
    let tool = |note: &String| !note.is_empty() && note != TIDIES && !note.starts_with(LISTED);
    said.state == "running" && said.note.as_ref().is_some_and(tool)
}

impl Record {
    /// Keep back that a turn came to its end, until shed said what the agent left running. Returns whether it is kept back.
    pub fn holds_end(&mut self, now: u64) -> bool {
        if self.left.told {
            self.left.owes(now);
            self.left.word = Some(now + WORD);
            self.thread.runs = Some(self.left.waiting());
        }
        self.left.told
    }

    /// Take in what shed says of the commands its agent left running.
    pub fn hears_left(&mut self, kind: &EventKind, spared: &Spared, now: u64) {
        match kind {
            EventKind::State(said) => {
                self.left.told = true;
                self.reports(said, spared, now);
            }
            EventKind::Exited { .. } | EventKind::Killed if !self.asked.is_empty() => self.drop_left(),
            EventKind::Exited { .. } | EventKind::Killed => {
                self.left.told = false;
                self.left_alone(spared, now);
            }
            EventKind::Approved { .. } | EventKind::QuestionClosed { .. } => self.has_answer(now),
            _ if goes_on(kind) => self.acts(false, now),
            _ => {}
        }
    }

    /// Note that the person answered. Without a turn its agent goes on by itself.
    pub fn has_answer(&mut self, now: u64) {
        let free = self.thread.limit.is_none() && self.first_free().is_some();
        if let Some(act) = self.left.acts.as_mut().filter(|_| self.thread.status == Status::Idle) {
            act.at = now;
            self.due |= free;
            self.thread.runs = Some(self.left.waiting());
        }
    }

    /// Whether a message goes now that its agent works on without a turn.
    pub fn goes_itself(&self) -> bool {
        self.left.acts.is_some() && self.thread.status == Status::Idle && self.goes_on().is_some()
    }

    /// Where it stands when nothing waits for the person any more.
    pub const fn after_answer(&self) -> Status {
        if self.left.is_free() {
            Status::Idle
        } else {
            Status::Working
        }
    }

    fn left_alone(&mut self, spared: &Spared, now: u64) {
        self.left = Left {
            owed: self.left.owed,
            since: self.left.since,
            put_away: self.left.put_away,
            told: self.left.told,
            ..Left::default()
        };
        self.weigh(spared, now);
    }

    fn reports(&mut self, said: &Reported, spared: &Spared, now: u64) {
        if in_tool(said) {
            self.acts(true, now);
        } else if let Some(act) = self.left.acts.as_mut().filter(|a| a.tool) {
            *act = Act { at: now, tool: false };
        }
        if self.hears_of_before() {
            self.leaves(&said.children, spared, now);
        }
    }

    const fn hears_of_before(&self) -> bool {
        !self.thread.status.busy() || matches!(self.thread.status, Status::Starting) || self.end.is_some()
    }

    fn acts(&mut self, tool: bool, now: u64) {
        let same = |a: Act| (a.tool && !tool) || (a.tool == tool && now.saturating_sub(a.at) < STEP);
        let known = self.left.owed && self.left.acts.is_some_and(same);
        let late = !self.left.owed && now < self.left.since + WORD;
        if self.thread.status != Status::Idle || self.thread.archived || !self.left.told || known || late {
            return;
        }
        self.goes_alone(now);
        self.left.acts = Some(Act { at: now, tool });
        self.thread.runs = Some(self.left.waiting());
    }

    fn goes_alone(&mut self, now: u64) {
        if !self.left.owed {
            self.left.owes(now);
            self.left.put_away = self.thread.settled;
            (self.thread.finished, self.thread.unread) = (None, false);
        }
    }

    fn leaves(&mut self, children: &[ChildProc], spared: &Spared, now: u64) {
        self.left
            .jobs
            .iter_mut()
            .filter(|j| j.older)
            .for_each(|j| j.grows(children));
        let mut new = jobs(children, &self.left.jobs, now);
        let gone = |j: &&Job| new.iter().all(|n| n.pid != j.pid);
        let older: Vec<Job> = self
            .left
            .jobs
            .iter()
            .filter(|j| j.older)
            .filter(gone)
            .cloned()
            .collect();
        let mut awaited = self.left.jobs.iter().filter(|j| !j.older && !j.stays(spared, now));
        if awaited.any(|j| gone(&j)) {
            self.left.until = Some(now + GOES_ON);
        }
        new.extend(older);
        (self.left.jobs, self.left.word) = (new, None);
        self.weigh(spared, now);
    }

    fn lives(&mut self, alive: &BTreeMap<i32, Option<u64>>, spared: &Spared, now: u64) {
        for job in self.left.jobs.extract_if(.., |j| j.older && !j.lives(alive)) {
            if job.seen && !job.stays(spared, now) {
                self.left.until = Some(now + GOES_ON);
            }
        }
        let asked = self.left.jobs.iter_mut().filter(|j| alive.contains_key(&j.pid));
        asked.for_each(|j| j.seen = true);
    }

    fn weigh(&mut self, spared: &Spared, now: u64) {
        if self.thread.status.busy() {
            return;
        }
        let since = self.left.since;
        let long = |j: &Job| now.saturating_sub(j.began.max(since)) >= SLOW && !j.stays(spared, now);
        let owed = self.left.owed;
        for job in &mut self.left.jobs {
            job.told = !job.stays(spared, now) && (job.told || owed && long(job));
        }
        let slow = self.left.slow();
        let first = foremost(&self.left.jobs, spared, now);
        let works = first.is_some_and(|(_, _, works)| works);
        let acts = !self.left.waits.is_empty() || self.left.acts.is_some_and(|act| !act.past(now));
        let until = self.left.until.max(self.left.word);
        let open = acts || until.is_some_and(|at| now < at);
        let awaited = self.left.owed && (works || open);
        let named = first.map(|(job, more, _)| Runs {
            what: fmt::plain(&job.what, SHOWN),
            since: job.began,
            more: u32::try_from(more).unwrap_or(u32::MAX),
            awaited,
            slow: awaited && slow,
        });
        self.thread.runs = if awaited && (acts || !works) {
            Some(self.left.waiting())
        } else {
            named
        };
        if self.left.owed && !awaited && self.thread.status == Status::Idle {
            self.rests(now);
        }
    }

    fn rests(&mut self, now: u64) {
        self.left.settles();
        self.left.put_away = false;
        let thread = &mut self.thread;
        (thread.finished, thread.updated, thread.unread) = (Some(now), now, !thread.settled);
        thread.rise(moment());
    }

    /// Let go of the end that is kept back when another turn begins or something went wrong.
    pub fn line_up_left(&mut self) {
        let status = self.thread.status;
        let asks = status == Status::Approval && (self.left.owed || self.left.is_free() && self.left.told);
        if asks {
            self.goes_alone(now());
        }
        let wrong = matches!(status, Status::Approval | Status::Failed) || self.thread.limit.is_some();
        if self.left.put_away && wrong {
            (self.left.put_away, self.thread.settled, self.thread.unread) = (false, false, true);
        }
        if asks {
            let at = now();
            (self.left.acts, self.left.until) = (Some(Act { at, tool: false }), None);
            self.thread.runs.take_if(|r| r.awaited);
            return;
        }
        if status.busy() {
            for job in &mut self.left.jobs {
                (job.older, job.seen) = (true, false);
            }
        }
        if status != Status::Idle {
            self.left.settles();
            self.left.since = 0;
            self.thread.runs.take_if(|r| r.awaited || status.busy());
        }
    }

    /// Note that everything its agent left running was ended with it, as the person wanted.
    pub fn drop_left(&mut self) {
        self.left = Left::default();
        self.thread.runs = None;
    }
}

impl Left {
    fn owes(&mut self, now: u64) {
        self.settles();
        (self.owed, self.since) = (true, now);
    }

    fn waiting(&self) -> Runs {
        Runs {
            since: self.since,
            awaited: true,
            slow: self.slow(),
            ..Runs::default()
        }
    }

    fn slow(&self) -> bool {
        self.jobs.iter().any(|j| j.told)
    }

    /// Whether shed said that no turn runs.
    #[must_use]
    pub const fn is_free(&self) -> bool {
        matches!(self.turns, Some(0))
    }

    fn settles(&mut self) {
        self.waits.clear();
        (self.owed, self.until, self.word, self.acts) = (false, None, None, None);
    }
}

impl World {
    pub(crate) fn begin_wait(&mut self, id: &str, key: u64, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let at = now();
        self.change_left(id, emit, |r| {
            r.goes_alone(at);
            r.acts(false, at);
        })?;
        self.live(id)?.record.left.waits.insert(key);
        Ok(())
    }

    pub(crate) fn end_wait(&mut self, id: &str, key: u64, at: u64) {
        let Ok(live) = self.live(id) else { return };
        let left = &mut live.record.left;
        if !left.waits.remove(&key) {
            return;
        }
        let Some(act) = left.acts.as_mut().filter(|a| !a.tool && a.at < at) else {
            return;
        };
        let elapsed = at - act.at;
        act.at = at;
        live.dirty = true;
        if elapsed >= STEP {
            self.catch_up().ok();
        }
    }

    /// The commands of a thread's project for which the person does not wait.
    pub fn spared(&self, id: &str) -> Spared {
        let project = self.thread(id).ok().and_then(|t| t.project.clone());
        self.spared_in(&project.unwrap_or_default())
    }

    /// The same by the project.
    pub fn spared_in(&self, project: &str) -> Spared {
        let mut all: BTreeMap<String, Spared> = self.db.get(SPARED).ok().flatten().unwrap_or_default();
        all.remove(project).unwrap_or_default()
    }

    /// The same for an event of shed that may say something of them.
    pub fn spared_by(&self, id: &str, kind: &EventKind) -> Option<Spared> {
        let rests = self.thread(id).is_ok_and(|t| t.status == Status::Idle);
        let tells = says(kind) && (!goes_on(kind) || rests);
        tells.then(|| self.spared(id))
    }

    fn change_left(&mut self, id: &str, emit: &dyn Fn(Event), change: impl FnOnce(&mut Record)) -> Result<(), Error> {
        let mut record = self.live(id)?.record.clone();
        let was = record.clone();
        change(&mut record);
        if was.quiet && was.thread.active() && !record.thread.active() {
            let silent = self.fold(id)?.silent();
            record.hush(&was.thread, silent);
        }
        if record.thread != was.thread {
            self.edit(id, emit, |r| *r = record)?;
        } else if record != was {
            self.keep(id, |r| *r = record)?;
        }
        Ok(())
    }
}

fn looks(job: &Job, now: u64) -> bool {
    now.saturating_sub(job.began) < YOUNG || job.listens.is_some() || now % SELDOM < 5
}

impl Hub {
    /// Say of every thread at rest whether a command of it still has to end.
    pub fn mind_left(&self, now: u64) {
        let world = self.world();
        let all = world.threads.iter().filter(|(_, l)| !l.record.thread.status.busy());
        let open = all.filter(|(_, l)| l.record.left.owed || !l.record.left.jobs.is_empty());
        let open: Vec<_> = open
            .map(|(id, l)| (id.clone(), l.record.terminal.clone(), l.sure))
            .collect();
        drop(world);
        for (id, terminal, _) in open.iter().filter(|(.., sure)| !sure) {
            self.ask_left(id, terminal, now).ok();
        }
        let mut world = self.world();
        let known = open.iter().filter_map(|(id, ..)| world.threads.get(id));
        let here = known.filter(|l| l.record.thread.cloud.is_none());
        let all: Vec<&Left> = here.map(|l| &l.record.left).collect();
        let mut awaited = all.iter().filter(|l| l.owed).flat_map(|l| &l.jobs);
        let look = awaited.any(|j| looks(j, now));
        let older = all.iter().flat_map(|l| &l.jobs).filter(|j| j.older);
        let older: Vec<i32> = older.map(|j| j.pid).collect();
        drop(world);
        let alive = alive(&older);
        let listening = look.then(|| ports::listening().ok()).flatten();
        world = self.world();
        for (id, ..) in open {
            let spared = world.spared(&id);
            let weigh = |r: &mut Record| {
                let here = r.thread.cloud.is_none();
                if let Some(alive) = alive.as_ref().filter(|_| here) {
                    r.lives(alive, &spared, now);
                }
                if let Some(listening) = listening.as_ref().filter(|_| here) {
                    r.left.jobs.iter_mut().for_each(|j| j.look(listening, now));
                }
                r.weigh(&spared, now);
            };
            world.change_left(&id, &|e| self.emit(e), weigh).ok();
        }
    }

    fn ask_left(&self, id: &str, terminal: &str, now: u64) -> Result<(), Error> {
        let said = match self.shed().get(terminal) {
            Ok(info) if info.live() => Some(info.reported.unwrap_or_default()),
            Ok(_) => None,
            Err(e) if e.is(ErrorCode::NoSuchTerminal) => None,
            Err(e) => return Err(e.into()),
        };
        let mut world = self.world();
        let live = world.live(id)?;
        if std::mem::replace(&mut live.sure, true) {
            return Ok(());
        }
        let spared = world.spared(id);
        world.change_left(id, &|e| self.emit(e), |r| match &said {
            Some(said) => r.reports(said, &spared, now),
            None => r.left_alone(&spared, now),
        })
    }

    /// Wait no longer for the commands that still run in a thread, now and whenever its project runs them again.
    pub fn dont_wait(&self, id: &str) -> Result<Reply, Error> {
        let mut world = self.world();
        let mut spared = world.spared(id);
        let record = &world.live(id)?.record;
        let left = record.left.jobs.iter().filter(|j| !j.stays(&spared, now()));
        let names: Vec<String> = left.map(|j| j.what.clone()).collect();
        let project = record.thread.project.clone().unwrap_or_default();
        if !names.is_empty() {
            let mut all: BTreeMap<String, Spared> = world.db.get(SPARED)?.unwrap_or_default();
            all.entry(project).or_default().extend(names.iter().cloned());
            world.db.set(SPARED, &all)?;
            spared.extend(names);
            let weigh = |r: &mut Record| {
                r.weigh(&spared, now());
                r.thread.unread = false;
            };
            world.change_left(id, &|e| self.emit(e), weigh)?;
        }
        Ok(Reply::Thread {
            thread: Box::new(world.thread(id)?.clone()),
        })
    }

    /// Wait again for a command that the person did not wait for.
    pub fn wait_again_for(&self, project: &str, command: &str) -> Result<(), Error> {
        let world = self.world();
        let mut all: BTreeMap<String, Spared> = world.db.get(SPARED)?.unwrap_or_default();
        if let Some(of) = all.get_mut(project) {
            of.remove(command);
        }
        all.retain(|_, of| !of.is_empty());
        world.db.set(SPARED, &all)
    }
}
