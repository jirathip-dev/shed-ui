use std::sync::{Arc, PoisonError};

use shed_client::Calls as _;
use shed_client::proto::{Applied, Method, SetParams, Setting};
use shed_ui_core::{Access, Change, Defaults, Event, Reply, Status, Thread, ThreadCall};

use super::access::LATE;
use super::later::replaces;
use super::never_went;
use crate::db::{Held, Record, Told, is_calm};
use crate::hub::{Hub, World};
use crate::marks::Trace;
use crate::own::OVER;
use crate::repos::Wish;
use crate::{Error, fail};
use shed_ui_forge::git;

const STAYS: &str = "The control thread stays in the list. Take that part from it first";
const GUEST: &str =
    "A message is in this turn whose sender has to ask first. Wait for the turn to end, then change the mode";
const WAIT: &str = "Wait for the turn to end, then change this";

impl World {
    pub fn rename(&mut self, thread: &str, title: &str, emit: &dyn Fn(Event)) -> Result<Thread, Error> {
        let title = title.trim();
        if title.is_empty() {
            return fail("A thread needs a title");
        }
        self.edit(thread, emit, |r| title.clone_into(&mut r.thread.title))
    }

    pub fn put_away(&mut self, thread: &str, settled: bool, emit: &dyn Fn(Event)) -> Result<Thread, Error> {
        if settled && self.is_control(thread) {
            return fail(STAYS);
        }
        self.edit(thread, emit, |r| {
            r.thread.settled = settled;
            r.left.put_away = settled && r.thread.awaits().is_some();
            r.thread.unread &= !settled;
        })
    }
}

impl Hub {
    pub(super) fn thread_call(self: &Arc<Self>, call: ThreadCall) -> Result<Reply, Error> {
        match replaces(&call) {
            Some((id, kind)) => self.instead(&id, kind, || self.do_call(call)),
            None => self.do_call(call),
        }
    }

    fn do_call(self: &Arc<Self>, call: ThreadCall) -> Result<Reply, Error> {
        match call {
            ThreadCall::Start(start) => self.start_call(start, None),
            ThreadCall::Open { thread } => self.open_thread(&thread),
            ThreadCall::Unread { thread } => self.edit(&thread, |r| r.thread.unread = !r.thread.settled),
            ThreadCall::Seen { thread } => self.edit(&thread, |r| r.thread.unread = false),
            ThreadCall::Send {
                thread,
                text,
                files,
                now,
            } => self.send_call(&thread, Held::of_person(text, files), now),
            ThreadCall::Hurry { thread, index, key } => self.hurry(&thread, (index, key)),
            ThreadCall::Resume { thread } => self.resume(&thread),
            ThreadCall::Unqueue { thread, index, key } => self.unqueue(&thread, (index, key)),
            ThreadCall::Stop { thread } => self.stop(&thread).map(|()| Reply::Done),
            ThreadCall::Answer {
                thread,
                approval,
                asking,
                choice,
            } => self.answer(&thread, (&approval, asking), &choice),
            ThreadCall::SetAgent { thread, agent, model } => self.set_agent(&thread, agent, model),
            ThreadCall::SetModel { thread, model } => self.set_model(&thread, model),
            ThreadCall::SetEffort { thread, effort } => self.set_effort(&thread, effort),
            ThreadCall::SetMode { thread, mode } => self.set_mode(&thread, mode),
            ThreadCall::SetAccess { thread, access } => self.set_access(&thread, access),
            ThreadCall::Fork { thread, item } => self.fork(&thread, item),
            ThreadCall::Clear { thread } => self.clear(&thread),
            ThreadCall::Restart { thread } => self.rest(&thread),
            ThreadCall::Rename { thread, title } => {
                let thread = self.world().rename(&thread, &title, &|e| self.emit(e))?;
                Ok(Reply::Thread {
                    thread: Box::new(thread),
                })
            }
            ThreadCall::Retitle { thread } => self.retitle(&thread),
            ThreadCall::Settle { thread, settled } => {
                let thread = self.world().put_away(&thread, settled, &|e| self.emit(e))?;
                Ok(Reply::Thread {
                    thread: Box::new(thread),
                })
            }
            ThreadCall::Pin { thread, pinned } => self.edit(&thread, |r| r.thread.pinned = pinned),
            ThreadCall::Snooze { thread, until } => self.snooze(&thread, until, None),
            ThreadCall::SnoozeTill { thread, when } => self.snooze_till(&thread, &when, None),
            ThreadCall::Relocate { thread, project } => self.relocate(&thread, project.as_deref()),
            ThreadCall::Archive { thread, archived } => self.archive_call(&thread, archived),
            ThreadCall::Delete {
                thread,
                remove_worktree,
            } => self.delete_call(&thread, remove_worktree),
            ThreadCall::SetDefaults { defaults } => self.set_defaults(defaults),
            ThreadCall::DontWait { thread } => self.dont_wait(&thread),
            ThreadCall::Change { thread, change } => self.change(&thread, change),
            ThreadCall::TakeBack { thread, kind } => self.take_back(&thread, &kind),
        }
    }

    pub(super) fn archive_call(&self, id: &str, archived: bool) -> Result<Reply, Error> {
        if archived && self.world().thread(id)?.active() {
            return fail("Stop the agent first, then archive the thread");
        }
        for aside in self.asides(id) {
            self.archive(&aside, archived)?;
        }
        if archived {
            self.archive(id, true)
        } else {
            self.unarchive(id)
        }
    }

    fn delete_call(&self, id: &str, remove_worktree: bool) -> Result<Reply, Error> {
        let ids: Vec<String> = std::iter::once(id.to_owned()).chain(self.asides(id)).collect();
        ids.iter().try_for_each(|id| self.leave_cloud(id))?;
        let mut trees: Vec<Record> = Vec::new();
        for id in &ids {
            trees.push(self.world().live(id)?.record.clone());
        }
        trees.retain(|r| remove_worktree && r.thread.worktree);
        trees.iter().try_for_each(|r| self.may_go(r))?;
        let marks: Vec<Vec<Trace>> = ids.iter().map(|id| self.traces(id)).collect();
        trees.iter().try_for_each(|r| self.take_down(r, Wish::Person("")))?;
        for (id, marks) in ids.iter().zip(&marks).rev() {
            self.drop_thread(id, marks)?;
        }
        Ok(Reply::Done)
    }

    fn traces(&self, id: &str) -> Vec<Trace> {
        self.each_mark(id, |m, _| m.trace()).unwrap_or_default()
    }

    pub(super) fn snooze_till(&self, thread: &str, when: &str, once: Option<&str>) -> Result<Reply, Error> {
        let until = crate::moment::read(when, &jiff::Zoned::now())?;
        self.snooze(thread, Some(until), once)
    }

    /// Answer what the agent of a thread asks. The number is that of the asking on the card. None when the app does not say it.
    pub fn answer(
        self: &Arc<Self>,
        thread: &str,
        (approval, asking): (&str, Option<u64>),
        choice: &str,
    ) -> Result<Reply, Error> {
        let may = |world: &World| world.still_asks(thread, approval, asking);
        self.answer_when(thread, approval, choice, &may)
    }

    pub(crate) fn answer_when(
        self: &Arc<Self>,
        thread: &str,
        approval: &str,
        choice: &str,
        may: &dyn Fn(&World) -> Result<(), Error>,
    ) -> Result<Reply, Error> {
        if let Some(reply) = self.answer_ask(thread, approval, choice, may)? {
            return Ok(reply);
        }
        let request = {
            let mut world = self.world();
            may(&world)?;
            let record = &world.live(thread)?.record;
            let asked = record.approval.as_ref().filter(|asked| asked.id == approval);
            asked.map(|asked| {
                (
                    record.terminal.clone(),
                    record.request.clone().unwrap_or_else(|| asked.id.clone()),
                )
            })
        };
        let Some((name, request)) = request else {
            return fail(OVER);
        };
        self.shed().approve(&name, choice, Some(&request))?;
        Ok(Reply::Done)
    }

    fn set_model(&self, thread: &str, model: String) -> Result<Reply, Error> {
        if let Some(name) = self.running(thread)? {
            self.shed().model(&name, &model)?;
        }
        self.edit(thread, |r| r.thread.model = Some(model))
    }

    pub(super) fn set_effort(&self, thread: &str, effort: String) -> Result<Reply, Error> {
        let to = Setting {
            effort: Some(effort.clone()),
            policy: None,
        };
        self.apply(thread, to)?;
        self.edit(thread, |r| r.thread.effort = Some(effort))
    }

    fn set_mode(&self, thread: &str, mode: String) -> Result<Reply, Error> {
        let setting = Arc::clone(&self.world().live(thread)?.setting);
        let _one = setting.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(name) = self.running(thread)? else {
            return fail("Send a message first, then change the mode");
        };
        let was = self.world().live(thread)?.record.clone();
        if !is_calm(&mode) && was.told.awaits_any() {
            return fail(LATE);
        }
        if !is_calm(&mode) && was.guest && was.thread.active() {
            return fail(GUEST);
        }
        let before = Told {
            access: None,
            mode: was.told.mode.clone().filter(|m| *m != mode),
            ..Told::default()
        };
        self.hears_of(&name, &before)?;
        self.world().keep(thread, |r| {
            r.told.mode = Some(mode.clone());
            if !is_calm(&mode) {
                r.mode = Some(mode.clone());
            }
        })?;
        match self.shed().mode(&name, &mode) {
            Err(e) if never_went(&e) => {
                self.world().keep(thread, |r| {
                    r.never_told(&was);
                    r.mode.clone_from(&was.mode);
                })?;
                return Err(e.into());
            }
            said => said?,
        }
        let session = self.shed().get(&name)?.session.unwrap_or_default();
        self.confirmed(&name, session, |s| s.mode.as_ref() == Some(&mode))?;
        self.world().live(thread)?.hear_mode(Some(&mode));
        self.edit(thread, |r| {
            r.never_told(&was);
            (r.told.mode, r.told.found, r.mode) = (None, None, Some(mode));
        })
    }

    fn set_access(self: &Arc<Self>, id: &str, access: Access) -> Result<Reply, Error> {
        let later = access == Access::Ask && self.world().off_cloud(id).is_err();
        if !later && self.world().thread(id)?.status.busy() && self.running(id)?.is_some() {
            return fail(WAIT);
        }
        self.change(id, Change::Access { access })
    }

    fn apply(&self, id: &str, to: Setting) -> Result<(), Error> {
        let Some(name) = self.running(id)? else { return Ok(()) };
        if self.world().thread(id)?.status.busy() {
            return fail(WAIT);
        }
        let waits = self.world().thread(id)?.active();
        let params = serde_json::to_value(SetParams {
            name,
            to,
            confirm: !waits,
        })?;
        let applied: Applied = serde_json::from_value(self.shed().call_raw(Method::Set, params)?)?;
        if applied == Applied::RestartNeeded && waits {
            fail(
                "The agent must restart to change this, and a command of it still runs. Wait for that, or stop the agent",
            )
        } else if applied == Applied::RestartNeeded {
            fail("The agent must restart to change this")
        } else {
            Ok(())
        }
    }

    pub(super) fn snooze(&self, thread: &str, until: Option<u64>, once: Option<&str>) -> Result<Reply, Error> {
        if self.world().thread(thread)?.status == Status::Approval {
            return fail("It waits for your answer, so it cannot be snoozed");
        }
        if until.is_some() && self.world().is_control(thread) {
            return fail(STAYS);
        }
        self.edit(thread, |r| {
            (r.thread.snoozed, r.thread.unread) = (until, false);
            r.note_name(once);
        })
    }

    fn set_defaults(&self, defaults: Defaults) -> Result<Reply, Error> {
        let mut world = self.world();
        world.db.set("defaults", &defaults)?;
        world.defaults = defaults.clone();
        self.emit(Event::Defaults { defaults });
        Ok(Reply::Done)
    }

    fn open_thread(&self, id: &str) -> Result<Reply, Error> {
        let at = self.checkout(id)?.path;
        let branch = self.still_on(id, || git::branch(&at))?;
        let mut world = self.world();
        let thread = world.thread(id)?;
        if thread.unread || thread.branch != branch {
            world.edit(id, &|e| self.emit(e), |r| {
                (r.thread.unread, r.thread.branch) = (false, branch);
            })?;
        }
        let mut detail = Box::new(world.detail(id)?);
        if world.live(id)?.found.take().is_some() {
            self.emit(Event::Resync);
        }
        detail.at = *self.told();
        Ok(Reply::Detail { detail })
    }

    pub fn delete_thread(&self, id: &str, remove_worktree: bool) -> Result<Reply, Error> {
        self.leave_cloud(id)?;
        let record = self.world().live(id)?.record.clone();
        let marks = self.traces(id);
        if remove_worktree && record.thread.worktree {
            self.take_down(&record, Wish::Person(""))?;
        }
        self.drop_thread(id, &marks)?;
        let world = self.world();
        let under = world.threads.values().map(|l| &l.record.thread);
        let under = under.filter(|t| !t.archived && t.parent.as_deref() == Some(id));
        let under: Vec<String> = under.map(|t| t.id.clone()).collect();
        drop(world);
        for id in under {
            self.edit(&id, |r| r.thread.stand_alone())?;
        }
        Ok(Reply::Done)
    }

    fn drop_thread(&self, id: &str, marks: &[Trace]) -> Result<(), Error> {
        let mut world = self.world();
        let live = world.live(id)?;
        let (record, shells) = (live.record.clone(), live.shells.clone());
        drop(world);
        let shed = self.shed();
        for name in shells.iter().chain([&record.terminal]) {
            shed.close(name).ok();
        }
        std::fs::remove_file(self.transcript(id)).ok();
        self.forget_secrets(id);
        self.unbind(id)?;
        let mut world = self.world();
        world.outlive(&record)?;
        world.hide(record.thread.session)?;
        world.delete(id)?;
        world.threads.remove(id);
        drop(world);
        self.emit(Event::ThreadRemoved { id: id.to_owned() });
        for left in marks {
            left.forget().ok();
        }
        Ok(())
    }
}
