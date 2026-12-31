use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use shed_client::Calls as _;
use shed_client::proto::{AcpSession, Applied, ErrorCode, Method, SetParams, Setting};
use shed_ui_core::{Access, Body, Change, Event, Kept, Reply, Thread, ThreadCall, fmt};

use super::access::{FULL, LATE, named};
use super::door::soon;
use super::open::may_try;
use super::queue::never_went;
use super::turn::policy;
use crate::db::{Record, Told};
use crate::hub::{Hub, World};
use crate::{Error, fail, now};

const AGAIN: usize = 3;
const TRIES: u64 = 60;
const MODE: &str = "mode";
const DEAF: &str = "The agent could not be told to ask first, so it was ended. Send the message again";
const UNKNOWN: &str = "This version does not know that change";
const STAYS: &str = "The control thread stays in the list. Take that part from it first";
const NOT_ONE: &str = "Only a thread of the list can be the control thread";

fn setting(change: &Change) -> Option<Setting> {
    let (effort, policy) = match change {
        Change::Effort { effort } => (Some(effort.clone()), None),
        Change::Access { access } => (None, Some(policy(*access))),
        _ => return None,
    };
    Some(Setting { effort, policy })
}

pub(super) fn replaces(call: &ThreadCall) -> Option<(String, &'static str)> {
    let (thread, kind) = match call {
        ThreadCall::SetAgent { thread, .. } => (thread, "agent"),
        ThreadCall::SetEffort { thread, .. } => (thread, "effort"),
        ThreadCall::SetMode { thread, .. } => (thread, MODE),
        ThreadCall::Clear { thread } => (thread, "session"),
        ThreadCall::Restart { thread } => (thread, "restart"),
        ThreadCall::Relocate { thread, .. } => (thread, "project"),
        ThreadCall::Archive { thread, .. } => (thread, "archive"),
        _ => return None,
    };
    Some((thread.clone(), kind))
}

fn upper(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

impl Record {
    pub(super) fn becomes(&mut self, kept: &Kept) {
        match &kept.change {
            Change::Effort { effort } => self.thread.effort = Some(effort.clone()),
            Change::Access { access } => {
                (self.thread.access, self.may_full) = (*access, false);
                self.told.settle();
                self.mode.take_if(|_| !kept.keeps_mode);
                self.thread.kept.retain(|k| k.change != FULL && k.change != kept.change);
            }
            _ => {}
        }
    }

    pub(super) fn is_so(&self, kept: &Kept) -> bool {
        let free = self.mode.is_some() || self.told.found.is_some();
        let open = self.unsure() || free && !kept.keeps_mode;
        kept.change.is_so(&self.thread) && !(open && matches!(kept.change, Change::Access { .. }))
    }

    pub(super) fn kept_settings(&self) -> Vec<Kept> {
        let thread = &self.thread;
        let kept = thread
            .kept
            .iter()
            .filter(|k| fits(&k.change, thread) && self.may_get(&k.change));
        kept.cloned().collect()
    }

    fn picks_mode(&mut self) {
        self.thread.kept.retain(|k| k.change != FULL);
        for kept in self.thread.kept.iter_mut().filter(|k| is_less(&k.change)) {
            kept.keeps_mode = true;
        }
    }
}

fn fits(change: &Change, thread: &Thread) -> bool {
    match change {
        Change::Effort { .. } => thread.next_agent() == thread.agent,
        Change::Access { .. } => true,
        _ => false,
    }
}

pub(super) const fn is_less(change: &Change) -> bool {
    matches!(change, Change::Access { access: Access::Ask })
}

fn refused(error: &shed_client::Error) -> bool {
    error.is(ErrorCode::InvalidParams)
}

impl World {
    fn in_words(&self, change: &Change) -> Result<String, Error> {
        Ok(match change {
            Change::Effort { effort } => upper(effort),
            Change::Access { access } => named(*access).to_owned(),
            Change::Agent { agent, .. } => fmt::agent_name(agent),
            Change::Project { project: Some(id) } => self.project(id)?.name.clone(),
            Change::Project { project: None } => "a new folder".to_owned(),
            _ => String::new(),
        })
    }

    fn may_change(&self, id: &str, change: &Change) -> Result<(), Error> {
        let thread = self.thread(id)?;
        if let Some(moved) = &thread.moved {
            return fail(format!("This thread goes on on {}", moved.name));
        }
        if matches!(
            change,
            Change::Agent { .. } | Change::Session | Change::Restart | Change::Project { .. }
        ) {
            self.off_cloud(id)?;
        }
        match change {
            Change::Control { .. } if thread.parent.is_some() || thread.archived => fail(NOT_ONE),
            Change::Archive if self.is_control(id) || thread.kept.iter().any(|k| k.change.kind() == "control") => {
                fail(STAYS)
            }
            Change::Agent { agent, .. } if !self.agents.iter().any(|a| a.id == *agent && a.installed) => {
                fail("That agent is not installed")
            }
            Change::Other => fail(UNKNOWN),
            _ => Ok(()),
        }
    }

    fn keep_for_later(&mut self, id: &str, change: Change, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let kept = Kept {
            name: self.in_words(&change)?,
            change,
            at: now(),
            ..Kept::default()
        };
        self.live(id)?.tried = None;
        self.edit(id, emit, |r| {
            let so = r.is_so(&kept) && (fits(&kept.change, &r.thread) || setting(&kept.change).is_none());
            if matches!(kept.change, Change::Control { .. }) {
                r.thread.take_back("archive");
            }
            if so {
                r.thread.take_back(kept.change.kind());
            } else {
                r.thread.keep(kept);
            }
        })
        .map(drop)
    }

    /// Whether nothing starts in a thread now: it was archived, or a change has to be made first and the person sends no message anyway.
    pub fn stays(&self, id: &str) -> bool {
        let late = self.next_kept(id).is_some() || self.is_open(id);
        (late && self.next_anyway(id).is_none()) || self.thread(id).is_ok_and(|t| t.archived)
    }

    /// The change that has to be made before anything else starts in a thread.
    pub fn next_kept(&self, id: &str) -> Option<Kept> {
        let thread = self.thread(id).ok().filter(|t| !t.active())?;
        thread.kept.first().cloned()
    }
}

fn told(thread: &Thread) -> Reply {
    Reply::Thread {
        thread: Box::new(thread.clone()),
    }
}

impl Hub {
    fn one_by_one(&self, id: &str) -> Result<Arc<Mutex<()>>, Error> {
        Ok(Arc::clone(&self.world().live(id)?.making))
    }

    pub(super) fn changes(self: &Arc<Self>, id: &str, change: Change) -> Result<Reply, Error> {
        let making = self.one_by_one(id)?;
        let one = making.lock().unwrap_or_else(PoisonError::into_inner);
        self.world().may_change(id, &change)?;
        if let Some(thread) = self.changes_now(id, &change)? {
            drop(one);
            self.world().says_barred(id, &|e| self.emit(e)).ok();
            self.release(id, false);
            return Ok(told(&thread));
        }
        let kept = Kept {
            change: change.clone(),
            ..Kept::default()
        };
        let setting = Arc::clone(&self.world().live(id)?.setting);
        let set = setting.lock().unwrap_or_else(PoisonError::into_inner);
        let emit = |e| self.emit(e);
        let mut world = self.world();
        let coming = world.live(id)?.coming();
        world.keep_for_later(id, change, &emit)?;
        drop(world);
        let live = !coming && self.takes_now(id, &kept).unwrap_or(false);
        let mut world = self.world();
        if live {
            world.edit(id, &emit, |r| r.thread.take_back(kept.change.kind()))?;
        } else if !coming {
            world.says_open(id, false, &emit).ok();
        }
        world.says_barred(id, &emit).ok();
        let missed = coming && !world.live(id)?.coming();
        drop(world);
        drop((set, one));
        if missed {
            self.takes_late(id);
        }
        self.make_kept(id);
        Ok(told(self.world().thread(id)?))
    }

    fn changes_now(self: &Arc<Self>, id: &str, change: &Change) -> Result<Option<Thread>, Error> {
        let emit = |e| self.emit(e);
        let was = {
            let mut world = self.world();
            if world.thread(id)?.active() {
                return Ok(None);
            }
            if is_less(change) {
                world.edit(id, &emit, |r| r.thread.kept.retain(|k| k.change != FULL))?;
            }
            world.live(id)?.record.clone()
        };
        let kept = Kept {
            change: change.clone(),
            ..Kept::default()
        };
        let made = self.make(id, &kept);
        if made.is_err() {
            let mut world = self.world();
            if world.thread(id)?.active() || is_less(change) && world.off_cloud(id).is_err() {
                return Ok(None);
            }
            if matches!(change, Change::Access { .. }) {
                world.edit(id, &emit, |r| r.had_access(&was))?;
            }
        }
        made.inspect_err(|_| self.release(id, false))?;
        let mut world = self.world();
        world.live(id)?.tried = None;
        let over = |r: &mut Record| {
            r.thread.take_back(change.kind());
            r.thread.had_agent(was.thread.next_agent());
        };
        world.edit(id, &emit, over).map(Some)
    }

    /// Let go of a change that was not made yet.
    pub fn take_back(self: &Arc<Self>, id: &str, kind: &str) -> Result<Reply, Error> {
        let is_kept = |world: &World| {
            world
                .thread(id)
                .is_ok_and(|t| t.kept.iter().any(|k| k.change.kind() == kind))
        };
        let was = is_kept(&self.world());
        let making = self.one_by_one(id)?;
        let one = making.lock().unwrap_or_else(PoisonError::into_inner);
        let setting = Arc::clone(&self.world().live(id)?.setting);
        let set = setting.lock().unwrap_or_else(PoisonError::into_inner);
        let mut world = self.world();
        if was && !is_kept(&world) {
            return fail("Too late to take that back: it was done, or could not be done");
        }
        world.live(id)?.tried = None;
        world.edit(id, &|e| self.emit(e), |r| r.thread.take_back(kind))?;
        drop(world);
        drop((set, one));
        self.takes_late(id);
        self.release(id, false);
        Ok(told(self.world().thread(id)?))
    }

    pub(super) fn instead(
        self: &Arc<Self>,
        id: &str,
        kind: &str,
        act: impl FnOnce() -> Result<Reply, Error>,
    ) -> Result<Reply, Error> {
        let making = self.one_by_one(id)?;
        let _one = making.lock().unwrap_or_else(PoisonError::into_inner);
        let was = self.world().thread(id)?.next_agent().to_owned();
        let reply = act()?;
        let mut world = self.world();
        if world.thread(id)?.kept.is_empty() {
            return Ok(reply);
        }
        world.live(id)?.tried = None;
        let shown = world.edit(id, &|e| self.emit(e), |r| {
            if kind == MODE {
                r.picks_mode();
            } else {
                r.thread.take_back(kind);
            }
            r.thread.had_agent(&was);
        })?;
        drop(world);
        self.release(id, false);
        Ok(if matches!(reply, Reply::Thread { .. }) {
            told(&shown)
        } else {
            reply
        })
    }

    fn takes_now(&self, id: &str, kept: &Kept) -> Result<bool, Error> {
        {
            let mut world = self.world();
            let record = &world.live(id)?.record;
            if !fits(&kept.change, &record.thread) || !record.may_get(&kept.change) || record.is_so(kept) {
                return Ok(false);
            }
        }
        let Some(name) = self.running(id)? else {
            return Ok(false);
        };
        self.sets(id, &name, kept, false)
    }

    pub(crate) fn takes_late(&self, id: &str) {
        let name = {
            let mut world = self.world();
            let live = world.live(id).ok();
            live.filter(|l| l.record.thread.active() && !l.record.kept_settings().is_empty())
                .map(|l| l.record.terminal.clone())
        };
        if let Some(name) = name {
            self.takes_up(id, Some(&name), true).ok();
        }
    }

    pub(super) fn takes_first(&self, id: &str, name: Option<&str>) -> Result<(), Error> {
        if let Some(name) = name {
            self.owns_up(id, name)?;
        }
        if !self.takes_up(id, name, false)? {
            return fail(DEAF);
        }
        Ok(())
    }

    pub(super) fn takes_up(&self, id: &str, name: Option<&str>, given: bool) -> Result<bool, Error> {
        let setting = Arc::clone(&self.world().live(id)?.setting);
        let _one = if given {
            setting.lock().unwrap_or_else(PoisonError::into_inner)
        } else {
            soon(&setting)?
        };
        let record = self.world().live(id)?.record.clone();
        let free = !given && record.left.jobs.is_empty();
        let ends = free && record.thread.cloud.is_none();
        let mut there = true;
        for kept in record.kept_settings() {
            let took = match name.filter(|_| there) {
                Some(name) => self.sets(id, name, &kept, free).unwrap_or(false),
                None => false,
            };
            if let Some(name) = name.filter(|_| !took && ends && is_less(&kept.change)) {
                self.shed().close(name)?;
                there = false;
            }
            if !took && (name.is_none() || !there) {
                self.edit(id, |r| r.becomes(&kept))?;
            }
            if took || name.is_none() || !there {
                self.edit(id, |r| r.thread.kept.retain(|k| k.change != kept.change))?;
            }
        }
        Ok(there)
    }

    fn sets(&self, id: &str, name: &str, kept: &Kept, confirm: bool) -> Result<bool, Error> {
        let Some(to) = setting(&kept.change) else {
            return Ok(false);
        };
        let params = serde_json::to_value(SetParams {
            name: name.to_owned(),
            to,
            confirm,
        })?;
        let was = self.world().live(id)?.record.clone();
        if let Change::Access { access } = kept.change {
            let before = Told {
                access: was.told.access.filter(|a| *a != access),
                ..was.told.clone()
            };
            self.hears_of(name, &before)?;
            self.world().keep(id, |r| r.tells(access, kept.keeps_mode))?;
        }
        let undo = || self.world().keep(id, |r| r.never_told(&was));
        let applied = match self.shed().call_raw(Method::Set, params) {
            Ok(said) => serde_json::from_value(said)?,
            Err(e) if refused(&e) => return undo().and_then(|()| fail(e.to_string())),
            Err(e) if never_went(&e) => return undo().and_then(|()| Err(e.into())),
            Err(e) => return Err(e.into()),
        };
        if applied == Applied::RestartNeeded {
            return undo().map(|()| false);
        }
        if let Change::Access { access } = kept.change {
            self.goes_on_with(id, name, applied, (access, kept.keeps_mode))?;
        }
        self.edit(id, |r| r.becomes(kept))?;
        Ok(true)
    }

    fn goes_on_with(
        &self,
        id: &str,
        name: &str,
        applied: Applied,
        (access, keeps_mode): (Access, bool),
    ) -> Result<(), Error> {
        let session = if applied == Applied::Restarted {
            self.settled(name, access == Access::Ask)?
        } else {
            self.shed().get(name)?.session.unwrap_or_default()
        };
        let session = self.confirmed(name, session, |s| s.policy == Some(policy(access)))?;
        let mode = self.world().live(id)?.record.mode.clone().filter(|_| keeps_mode);
        self.goes_by(id, name, &session, (access, mode.as_ref()))
    }

    pub(super) fn hears_of(&self, name: &str, before: &Told) -> Result<(), Error> {
        if before.access.is_none() && before.mode.is_none() {
            return Ok(());
        }
        let session = self.shed().get(name)?.session.unwrap_or_default();
        let heard = |s: &AcpSession| {
            let access = before.access.is_none_or(|a| s.policy == Some(policy(a)));
            access && (before.mode.is_none() || s.mode == before.mode)
        };
        self.confirmed(name, session, heard).map(drop)
    }

    fn make(self: &Arc<Self>, id: &str, kept: &Kept) -> Result<(), Error> {
        match &kept.change {
            Change::Effort { .. } | Change::Access { .. } => self.make_setting(id, kept),
            Change::Control { from } => self.set_control(id, from),
            Change::Session => self.clear(id).map(drop),
            Change::Restart => self.rest(id).map(drop),
            Change::Agent { agent, model } => self.set_agent(id, agent.clone(), model.clone()).map(drop),
            Change::Project { project } => self.relocate(id, project.as_deref()).map(drop),
            Change::Archive => self.archive_call(id, true).map(drop),
            Change::Other => fail(UNKNOWN),
        }
    }

    fn make_setting(&self, id: &str, kept: &Kept) -> Result<(), Error> {
        let setting = Arc::clone(&self.world().live(id)?.setting);
        let _one = setting.lock().unwrap_or_else(PoisonError::into_inner);
        let name = self.running(id)?;
        self.world().live(id)?.record.settles(&kept.change, name.is_some())?;
        match name {
            Some(name) if !self.sets(id, &name, kept, true)? => fail("The agent must restart to change this"),
            Some(_) => Ok(()),
            None => self.edit(id, |r| r.becomes(kept)).map(drop),
        }
    }

    /// Make the changes that waited for the end of the turn, before anything else starts. Without shed they wait on.
    pub fn make_kept(self: &Arc<Self>, id: &str) {
        if self.world().next_kept(id).is_none() {
            return;
        }
        let Ok(making) = self.one_by_one(id) else { return };
        let _one = making.lock().unwrap_or_else(PoisonError::into_inner);
        let mut open = false;
        loop {
            let world = self.world();
            let after = |t: &Thread| t.kept.iter().find(|k| !is_less(&k.change)).cloned();
            let next = world.next_kept(id).and_then(|kept| {
                if open {
                    after(world.thread(id).ok()?)
                } else {
                    Some(kept)
                }
            });
            drop(world);
            let Some(kept) = next else { return };
            if self.running(id).is_err() {
                return;
            }
            if !self.makes(id, &kept) {
                if open || !is_less(&kept.change) || !self.world().is_open(id) {
                    return;
                }
                open = true;
            }
        }
    }

    pub(super) fn after_kept(self: &Arc<Self>, id: &str) -> (MutexGuard<'_, World>, bool) {
        for _ in 0..AGAIN {
            self.make_kept(id);
            let world = self.world();
            if world.next_kept(id).is_none() {
                let open = world.is_open(id);
                return (world, open);
            }
        }
        let world = self.world();
        let late = world.next_kept(id).is_some() || world.is_open(id);
        (world, late)
    }

    fn makes(self: &Arc<Self>, id: &str, kept: &Kept) -> bool {
        let so = self.world().live(id).is_ok_and(|l| l.record.is_so(kept));
        let made = if so { Ok(()) } else { self.make(id, kept) };
        let mut why = made.err();
        if why.is_some() && self.stays_open(id, kept) {
            return false;
        }
        if why.as_ref().is_some_and(|why| self.waits_on(id, why)) {
            return false;
        }
        let unsure = self.world().live(id).is_ok_and(|l| l.record.unsure());
        let sets = matches!(kept.change, Change::Access { .. });
        if why.as_ref().is_some_and(|w| w.0 != LATE) && (is_less(&kept.change) || unsure && sets) {
            let ended = self.rest(id).and_then(|_| self.edit(id, |r| r.becomes(kept)));
            if ended.is_err() {
                return false;
            }
            why = None;
        }
        let mut world = self.world();
        if let Ok(live) = world.live(id) {
            live.tried = None;
        }
        let emit = |e| self.emit(e);
        let gone = world.edit(id, &emit, |r| {
            let next = r.thread.next_agent().to_owned();
            r.thread.kept.retain(|k| k != kept);
            r.thread.had_agent(&next);
        });
        if let Some(why) = why {
            let text = format!("\u{201c}{}\u{201d} was not done: {}", kept.line(), why.0);
            world.say(id, &emit, Body::Note { text }).ok();
        }
        gone.is_ok()
    }

    fn stays_open(&self, id: &str, kept: &Kept) -> bool {
        let mut world = self.world();
        let open = is_less(&kept.change) && world.is_open(id);
        if open && world.next_kept(id).is_some() {
            world.says_open(id, true, &|e| self.emit(e)).ok();
        }
        open
    }

    fn waits_on(&self, id: &str, why: &Error) -> bool {
        let mut world = self.world();
        let Ok(live) = world.live(id) else { return true };
        let shed = why.0.starts_with("shed: ") || why.is_own();
        live.record.thread.active() || shed && now().saturating_sub(*live.tried.get_or_insert(now())) < TRIES
    }

    /// The same for every thread at rest, such as after a restart of the service, and for less access also while its agent works. What waited for that goes on then.
    pub fn mind_kept(self: &Arc<Self>) {
        let world = self.world();
        let all = world.threads.iter().filter(|(id, _)| may_try(&world, id));
        let free = all.filter(|(_, l)| l.making.try_lock().is_ok() && l.setting.try_lock().is_ok());
        let ids: Vec<String> = free.map(|(id, _)| id.clone()).collect();
        drop(world);
        for id in ids {
            let hub = Arc::clone(self);
            std::thread::spawn(move || {
                hub.takes_late(&id);
                hub.make_kept(&id);
                let world = hub.world();
                let rests = |t: &Thread| !t.status.busy() && (!t.settled || t.cloud.is_none());
                let goes = !world.stays(&id) && world.thread(&id).is_ok_and(rests);
                drop(world);
                if goes {
                    hub.go_further(&id, true);
                }
            });
        }
    }
}
