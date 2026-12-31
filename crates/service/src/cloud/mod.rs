mod left;

use std::collections::BTreeSet;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use shed_client::Calls as _;
use shed_client::proto::{CloudPlace, CloudRun, ErrorCode, EventKind, RunParams, TerminalInfo};
use shed_ui_core::call::StartThread;
use shed_ui_core::cloud::takes;
use shed_ui_core::{Body, Cloud, Reply, Stage, Status};

use crate::calls::never_went;
use crate::db::{Carry, Record, new_key};
use crate::hub::{Hub, Seat, World};
use crate::{Error, fail, now};

use left::Left;

const ALLOWED: &str = "cloud projects";
const LATE: u64 = 20 * 60;
const SLOW: u64 = 120;
/// How long shed may take to make or to end a cloud machine.
pub const PATIENCE: Duration = Duration::from_mins(15);
const CHOOSE: &str = "The cloud machine of this thread has ended. Choose where it goes on: on this computer, or on a new \
                      cloud machine";
const ALLOW: &str = "Allow first that the code of this project goes to cloud machines";
const HERE: &str = "shed did not start the agent on a cloud machine, so it was ended";
const ENDS: &str = "The cloud machine of this thread is being ended. Send the message again when that is done";
const UNSEEN: &str = "shed-ui cannot see a command that the agent leaves running on the cloud machine. This thread is done when \
                      its reply ends";
const STAYS: &str = "This thread is on a cloud machine. End the machine first";
const TOLD: &str = "You work on a cloud machine that was made for this work and is deleted after it. Only what you commit \
                    comes back, so commit your work before you end a turn. The tools of shed-ui, the ports and the \
                    secrets of the person's own computer are not here.";

/// What only the service knows of the cloud machine of a thread.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vm {
    /// The name under which shed starts one machine, however often it is asked.
    pub run: String,
    /// The terminal it is behind.
    pub terminal: String,
    /// The branch its commits come back to.
    pub branch: String,
    /// Since when shed was asked for it and did not say yet that it is there.
    pub coming: Option<u64>,
    /// Why it is not deleted yet, as the person was told.
    pub stuck: Option<String>,
    /// A message was on its way to its agent, so there may be work on it.
    pub used: bool,
    /// Its agent knows what is different there.
    pub told: bool,
    /// It has to end.
    pub ends: bool,
}

impl Record {
    /// What the end of an agent means here. The machine of an agent that rests ends with it, and what became of the work there is told apart from it.
    pub fn meant<'a>(&self, kind: &'a EventKind) -> &'a EventKind {
        let ending = self.thread.cloud.as_ref().is_some_and(|c| c.stage == Stage::Ending);
        let rests = self.thread.cloud.is_some() && (ending || !self.thread.active());
        match kind {
            EventKind::Exited { .. } if rests => &EventKind::Killed,
            _ => kind,
        }
    }

    fn works_there(&self) -> bool {
        self.thread.status.busy() || self.thread.active() && !self.vm.ends
    }

    fn needs(&mut self, why: Option<String>) {
        let thread = &mut self.thread;
        (thread.status, thread.error) = (Status::Failed, why);
        (thread.settled, thread.archived, thread.unread) = (false, false, true);
    }

    fn is_unstuck(&mut self) {
        let stuck = self.vm.stuck.take();
        if self.thread.status == Status::Failed && stuck.is_some() && self.thread.error == stuck {
            (self.thread.status, self.thread.error) = (Status::Idle, None);
        }
    }
}

impl World {
    /// Whether the thread is on no cloud machine, for what would end that by the way.
    pub fn off_cloud(&self, id: &str) -> Result<(), Error> {
        let cloud = self.thread(id)?.cloud.as_ref();
        if cloud.is_some_and(Cloud::is_up) {
            fail(STAYS)
        } else {
            Ok(())
        }
    }

    /// What the agent of a cloud machine has to know with its first message.
    pub fn cloud_brief(&self, id: &str) -> Option<String> {
        let record = &self.threads.get(id)?.record;
        let new = record.thread.cloud.is_some() && !record.vm.told;
        new.then(|| TOLD.to_owned())
    }
}

fn stage(record: &mut Record, to: Stage) {
    if let Some(cloud) = record.thread.cloud.as_mut().filter(|c| c.stage != to) {
        (cloud.stage, cloud.since) = (to, now());
    }
}

fn anew(record: &mut Record) {
    (record.vm, record.thread.cloud) = (Vm::default(), Some(Cloud::default()));
}

impl Hub {
    fn may_leave(&self, project: Option<&str>) -> Result<(), Error> {
        let all: BTreeSet<String> = self.world().db.get(ALLOWED)?.unwrap_or_default();
        if project.is_some_and(|p| all.contains(p)) {
            Ok(())
        } else {
            fail(ALLOW)
        }
    }

    /// Let the code of a project go to cloud machines, or not any more.
    pub fn allow_cloud(&self, project: &str, allowed: bool) -> Result<(), Error> {
        let world = self.world();
        world.project(project)?;
        let mut all: BTreeSet<String> = world.db.get(ALLOWED)?.unwrap_or_default();
        if allowed {
            all.insert(project.to_owned());
        } else {
            all.remove(project);
        }
        world.db.set(ALLOWED, &all)
    }

    /// Start a thread on a cloud machine that is made for it.
    pub fn start_in_cloud(self: &Arc<Self>, start: StartThread, once: Option<String>) -> Result<Reply, Error> {
        let Some(project) = &start.project else {
            return fail("A cloud machine needs a project with a git repository");
        };
        if !start.also.is_empty() {
            return fail("Only one model at a time can start on a cloud machine");
        }
        if !takes(&start.agent) {
            return fail("Only Claude and Codex can work on a cloud machine");
        }
        self.may_leave(Some(project))?;
        let start = StartThread {
            worktree: true,
            on: None,
            ..start
        };
        self.launch_with(start, Seat::New, |record| {
            record.took.extend(once);
            anew(record);
        })
    }

    /// Whether a thread may give its agent a message, as far as its cloud machine goes. Returns whether that is where the agent works. The caller holds the launch of this thread.
    pub fn may_use_cloud(&self, id: &str, runs: bool) -> Result<bool, Error> {
        let stage = |hub: &Self| Ok::<_, Error>(hub.world().thread(id)?.cloud.as_ref().map(|c| c.stage));
        if !runs && matches!(stage(self)?, Some(Stage::Runs | Stage::Ending)) {
            self.follow_cloud(id, true)?;
        }
        match stage(self)? {
            None => Ok(false),
            Some(Stage::Ended) => fail(CHOOSE),
            Some(Stage::Ending) => fail(ENDS),
            Some(Stage::Runs) if !runs => fail(ENDS),
            Some(_) if runs => Ok(true),
            Some(_) => {
                let project = self.world().thread(id)?.project.clone();
                self.may_leave(project.as_deref()).map(|()| true)
            }
        }
    }

    /// Have an agent start on the cloud machine of its thread. A start that was asked for before is found again.
    pub fn to_cloud(&self, id: &str, run: &mut RunParams) -> Result<(), Error> {
        let known = self.world().live(id)?.record.vm.run.clone();
        let name = if known.is_empty() {
            format!("{id}-{}", new_key())
        } else {
            known
        };
        self.edit(id, |r| {
            stage(r, Stage::Starting);
            if r.vm.run.is_empty() {
                r.vm.branch = r.thread.branch.clone().unwrap_or_default();
            }
            (r.vm.run, r.vm.terminal) = (name.clone(), r.terminal.clone());
            r.vm.coming = Some(now());
        })?;
        run.id = Some(name);
        run.resume = None;
        run.cloud = Some(CloudRun {
            fallback_local: Some(false),
            ..CloudRun::default()
        });
        Ok(())
    }

    /// Ask shed for the terminal of a run, on a cloud machine with the time that takes.
    pub fn run_there(&self, id: &str, run: &RunParams) -> Result<TerminalInfo, Error> {
        if run.cloud.is_none() {
            return Ok(self.shed().run(run)?);
        }
        let info = match self.shed().timeout(Some(PATIENCE)).run(run) {
            Ok(info) => info,
            Err(why) => {
                if never_went(&why) {
                    self.edit(id, anew)?;
                }
                return Err(why.into());
            }
        };
        if info.cloud.as_ref().is_none_or(|c| c.place != CloudPlace::Cloud) {
            self.shed().close(&info.name)?;
            self.edit(id, anew)?;
            return fail(HERE);
        }
        self.runs_there(id, &info)?;
        Ok(info)
    }

    fn runs_there(&self, id: &str, info: &TerminalInfo) -> Result<(), Error> {
        let name = info.cloud.as_ref().map_or_default(|c| c.name.clone());
        let (known, new) = {
            let mut world = self.world();
            let record = &world.live(id)?.record;
            let runs = record.thread.cloud.as_ref().filter(|c| c.stage == Stage::Runs);
            let known = record.vm.coming.is_none() && runs.is_some_and(|c| c.name == name);
            (known, runs.is_none())
        };
        if !known {
            self.edit(id, |r| {
                stage(r, Stage::Runs);
                r.vm.coming = None;
                if let Some(cloud) = &mut r.thread.cloud {
                    cloud.name = name;
                }
            })?;
        }
        if new {
            let text = UNSEEN.to_owned();
            self.world().say(id, &|e| self.emit(e), Body::Note { text })?;
        }
        Ok(())
    }

    /// Follow every cloud machine until it is deleted, and end those whose thread needs them no more.
    pub fn mind_clouds(self: &Arc<Self>) {
        let up: Vec<String> = {
            let world = self.world();
            let all = world.threads.iter().filter(|(_, l)| {
                let up = l.record.thread.cloud.as_ref().is_some_and(Cloud::is_up);
                up && !l.record.works_there()
            });
            all.map(|(id, _)| id.clone()).collect()
        };
        for id in up {
            let hub = Arc::clone(self);
            std::thread::spawn(move || {
                let launching = hub.world().live(&id).map(|l| Arc::clone(&l.launching));
                if let Ok(launching) = launching
                    && let Ok(_alone) = launching.try_lock()
                {
                    hub.follow_cloud(&id, false).ok();
                }
            });
        }
    }

    fn at_shed(&self, vm: &Vm) -> Result<Option<TerminalInfo>, Error> {
        match self.shed().get(&vm.terminal) {
            Ok(info) => Ok(Some(info).filter(|i| i.id == vm.run)),
            Err(e) if e.is(ErrorCode::NoSuchTerminal) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Take in how the cloud machine of a thread stands, and end it when it has to. `ours` is set by the turn that asks. The caller holds the launch of this thread.
    pub fn follow_cloud(&self, id: &str, ours: bool) -> Result<(), Error> {
        let record = self.world().live(id)?.record.clone();
        let (thread, vm) = (&record.thread, &record.vm);
        if !thread.cloud.as_ref().is_some_and(Cloud::is_up) {
            return Ok(());
        }
        if record.works_there() && !ours {
            return Ok(());
        }
        let Some(mut info) = self.at_shed(vm)? else {
            let coming = vm.coming.is_some_and(|since| now().saturating_sub(since) < LATE);
            return if coming {
                Ok(())
            } else {
                self.cloud_is_over(&record, None, false)
            };
        };
        let live = info.live();
        if live {
            if !(vm.ends || !vm.used || thread.settled || thread.archived) {
                return self.runs_there(id, &info);
            }
            self.edit(id, |r| {
                stage(r, Stage::Ending);
                (r.vm.ends, r.vm.coming) = (true, None);
            })?;
            info = self.shed().timeout(Some(PATIENCE)).kill(&vm.terminal)?;
        }
        self.cloud_is_over(&record, Some(&info), live)
    }

    fn stays_up(&self, record: &Record, note: Option<&str>, asked: bool) -> Result<(), Error> {
        let Some(cloud) = &record.thread.cloud else {
            return Ok(());
        };
        let ending = cloud.stage == Stage::Ending;
        let long = ending && now().saturating_sub(cloud.since) >= SLOW;
        let why = (asked || long).then(|| {
            let note = note.map(str::trim).filter(|n| !n.is_empty());
            let note = note.map_or_default(|n| format!(". shed says: {n}"));
            format!("The cloud machine is not deleted yet, and shed tries again{note}")
        });
        if ending && (why.is_none() || why == record.vm.stuck) {
            return Ok(());
        }
        let change = |r: &mut Record| {
            stage(r, Stage::Ending);
            (r.vm.ends, r.vm.coming) = (true, None);
            if why.is_some() && !r.thread.status.busy() {
                r.needs(why.clone());
                r.vm.stuck = why;
            }
        };
        self.edit(&record.thread.id, change).map(drop)
    }

    fn cloud_is_over(&self, record: &Record, info: Option<&TerminalInfo>, asked: bool) -> Result<(), Error> {
        let id = &record.thread.id;
        let ended = info.and_then(|i| i.cloud.as_ref()?.ended.as_ref());
        let note = info.and_then(|i| i.reported.as_ref()?.note.as_deref());
        if info.is_some() && ended.is_none_or(|e| !e.deleted) {
            return self.stays_up(record, note, asked);
        }
        if !record.vm.used {
            return self
                .edit(id, |r| {
                    r.is_unstuck();
                    anew(r);
                })
                .map(drop);
        }
        let branch = Some(record.vm.branch.as_str()).filter(|b| !b.is_empty());
        let branch = branch.or(record.thread.branch.as_deref()).unwrap_or("the branch");
        let left = Left::of(ended, branch, note);
        let text = left.text.clone();
        self.edit(id, |r| {
            stage(r, Stage::Ended);
            r.is_unstuck();
            r.vm = Vm::default();
            if let Some(cloud) = &mut r.thread.cloud {
                cloud.left = Some(left.text.clone());
            }
            if !left.whole && !r.thread.status.busy() {
                r.needs(Some(left.text));
            }
        })?;
        self.world().say(id, &|e| self.emit(e), Body::Note { text })?;
        self.shed().close(&record.vm.terminal).ok();
        Ok(())
    }

    /// Give up an agent that did not start as it should. One on a cloud machine ends with that, once its commits are back.
    pub fn let_go(&self, name: &str) {
        let there = {
            let world = self.world();
            let mut all = world.threads.iter();
            let on = |r: &Record| r.vm.terminal == name && r.thread.cloud.as_ref().is_some_and(Cloud::is_up);
            all.find(|(_, l)| on(&l.record)).map(|(id, _)| id.clone())
        };
        match there {
            Some(id) => drop(self.world().keep(&id, |r| r.vm.ends = true)),
            None => drop(self.shed().close(name)),
        }
    }

    /// End the cloud machine of a thread as soon as its commits are back.
    pub fn end_cloud(&self, id: &str) -> Result<(), Error> {
        let mut world = self.world();
        let thread = world.thread(id)?;
        if !thread.cloud.as_ref().is_some_and(Cloud::is_up) {
            return fail("This thread has no cloud machine now");
        }
        if thread.active() {
            return fail("Stop the agent first, then end the machine");
        }
        world
            .edit(id, &|e| self.emit(e), |r| {
                r.vm.ends = true;
                stage(r, Stage::Ending);
            })
            .map(drop)
    }

    /// End the cloud machine of a thread before that is deleted, and wait for its commits. When not all of its work is on the branch, the person is told first and nothing is deleted.
    pub fn leave_cloud(&self, id: &str) -> Result<(), Error> {
        if self.world().off_cloud(id).is_ok() {
            return Ok(());
        }
        self.end_cloud(id)?;
        let launching = Arc::clone(&self.world().live(id)?.launching);
        let _alone = launching.lock().unwrap_or_else(PoisonError::into_inner);
        self.follow_cloud(id, false)?;
        let thread = self.world().thread(id)?.clone();
        if thread.cloud.as_ref().is_some_and(Cloud::is_up) {
            return fail("The cloud machine of this thread is not deleted yet, so the thread stays. Try again later");
        }
        let failed = thread.status == Status::Failed;
        let left = thread.cloud.and_then(|c| c.left);
        match left.filter(|l| l.contains("refs/") || failed && thread.error.as_ref() == Some(l)) {
            Some(why) => fail(format!("{why}. Nothing was deleted. Delete the thread again to go on")),
            None => Ok(()),
        }
    }

    /// Go on with a thread whose cloud machine has ended, on this computer or on a new machine. A message that waits goes out, but not one that the agent may have got already.
    pub fn go_on_from_cloud(self: &Arc<Self>, id: &str, again: bool) -> Result<(), Error> {
        let mut world = self.world();
        let thread = world.thread(id)?.clone();
        if thread.cloud.is_none_or(|c| c.stage != Stage::Ended) || thread.status.busy() {
            return fail("The cloud machine of this thread has not ended");
        }
        if again {
            drop(world);
            self.may_leave(thread.project.as_deref())?;
            world = self.world();
        }
        let emit = |e| self.emit(e);
        world.hide(thread.session)?;
        let text = if again {
            "Goes on on a new cloud machine"
        } else {
            "Goes on on this computer"
        };
        world.say(id, &emit, Body::Note { text: text.into() })?;
        world.edit(id, &emit, |r| {
            r.owes(Some(Carry::Talk), None);
            r.vm = Vm::default();
            r.unready = !again && r.repo.is_some();
            let doubt = r.doubt.as_ref().map(|o| &o.prompt);
            let unsure = r.held.iter_mut().filter(|h| doubt.is_some_and(|d| d.is(h)));
            unsure.for_each(|h| h.by_hand = true);
            let t = &mut r.thread;
            t.cloud = again.then(Cloud::default);
            (t.session, t.used, t.window) = (None, 0, 0);
            if t.status == Status::Failed {
                (t.status, t.error) = (Status::Idle, None);
            }
        })?;
        drop(world);
        self.send_first(id)
    }
}
