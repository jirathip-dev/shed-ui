use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use shed_client::Calls as _;
use shed_client::proto::{AcpSession, Policy, RunParams};
use shed_ui_core::call::StartThread;
use shed_ui_core::place::parted;
use shed_ui_core::shared::FILE;
use shed_ui_core::{Access, Body, Project, Reply, Status, Thread, fmt};

use super::branch::both;
use super::door::Way;
use super::launch::{Begun, By};
use crate::bridge::THREAD;
use crate::control::Ledger;
use crate::db::{Held, Record, Right, Sender, Told};
use crate::hub::{Hub, Live, SOURCE, Seat, World};
use crate::repos::{beside, of_project};
use crate::uploads::Unsent;
use crate::{Error, fail, now};
use shed_ui_forge::git;

pub(super) const fn policy(access: Access) -> Policy {
    match access {
        Access::Ask => Policy::Ask,
        Access::Full => Policy::Allow,
    }
}

pub(super) fn asking<'a>(access: Access, picked: Option<&'a String>, modes: &'a [[String; 3]]) -> Option<&'a str> {
    let has = |id: &str| modes.iter().any(|[m, ..]| m == id);
    match (picked, access) {
        (Some(mode), _) => has(mode).then_some(mode),
        (None, Access::Ask) => ["default", "read-only"].into_iter().find(|id| has(id)),
        (None, Access::Full) => None,
    }
}

const FAILED: &str = "The project's preparation failed. It runs again before the next message goes out. \
                      You can change or remove it under Settings, Projects";

fn begun(start: &StartThread) -> Result<Thread, Error> {
    Ok(Thread {
        id: crate::auth::new_id()?,
        project: start.project.as_deref().map(|p| parted(p).0.to_owned()),
        title: fmt::title_from(&start.text),
        agent: start.agent.clone(),
        model: start.model.clone(),
        effort: start.effort.clone(),
        access: start.access,
        worktree: start.worktree,
        status: Status::Starting,
        created: now(),
        updated: now(),
        ..Thread::default()
    })
}

fn fresh(thread: Thread, repo: Option<String>, mode: Option<String>) -> Record {
    Record {
        terminal: format!("ui-{}", thread.id),
        mode,
        unready: repo.is_some(),
        unmade: repo.is_some(),
        repo,
        thread,
        ..Record::default()
    }
}

fn first_prompt(start: &StartThread, by: Option<Sender>, record: &Record) -> Held {
    Held {
        text: start.text.clone(),
        files: start.files.clone(),
        once: record.took.first().cloned(),
        right: by.as_ref().map_or(Right::Person, |s| s.right),
        by: by.map(|s| s.name),
        ..Held::default()
    }
}

fn seated(record: &mut Record, seat: &Seat, start: &StartThread) {
    let Seat::Pull { link, .. } = seat else { return };
    let repo = start.project.as_deref().and_then(|p| parted(p).1);
    record.pulls.insert(repo.unwrap_or_default(), link.clone());
    record.review = true;
}

impl Hub {
    pub fn seat(&self, thread: &mut Thread, project: Option<&Project>, seat: &Seat) -> Result<Option<String>, Error> {
        if let Seat::Beside(other) = seat {
            let world = self.world();
            let record = &world
                .threads
                .get(other)
                .ok_or_else(|| Error("That thread is gone".into()))?
                .record;
            if record.unmade {
                return fail("The worktree of that thread is not there, so nothing can work beside it");
            }
            (thread.cwd, thread.branch, thread.worktree) =
                (record.thread.cwd.clone(), record.thread.branch.clone(), false);
            return Ok(None);
        }
        let Some(project) = project else {
            if thread.worktree {
                return fail("A worktree needs a project");
            }
            thread.cwd = self.scratch_for(thread)?.display().to_string();
            return Ok(None);
        };
        let repo = PathBuf::from(&project.path);
        if !thread.worktree {
            (thread.cwd, thread.branch) = (project.path.clone(), git::branch(&repo));
            return Ok(None);
        }
        if of_project(project).is_empty() {
            return fail("A worktree needs a git repository");
        }
        let name = format!(
            "{}-{}",
            fmt::slug(&thread.title),
            thread.id.get(..8).unwrap_or(&thread.id)
        );
        let trees = self.trees_folder().join(fmt::slug(&project.name));
        let at = trees.join(&name);
        if [&at, &beside(&at)].iter().any(|p| p.symlink_metadata().is_ok()) {
            return fail(format!(
                "There is something at {} already, and it was left alone",
                at.display()
            ));
        }
        thread.cwd = at.display().to_string();
        thread.branch = Some(format!("{}{name}", self.writer().prefix()));
        if let Seat::Pull { branch, link, .. } = seat {
            (thread.branch, thread.pull_request) = (Some(branch.clone()), Some(link.clone()));
            thread.pull_state = Some("open".into());
        }
        Ok(Some(project.path.clone()))
    }

    fn prepare(&self, thread: &Thread, repo: &str, seat: &Seat, start: &StartThread) -> Result<(), Error> {
        let (repo, at) = (Path::new(repo), Path::new(&thread.cwd));
        let project = thread.project.clone().unwrap_or_default();
        if let Seat::Pull { number, branch, .. } = seat {
            git::add_bare_worktree(repo, at)?;
            self.forge_at(repo)?.check_out(at, *number, branch)?;
        } else {
            let project = self.world().project(&project)?.clone();
            self.give_worktree(thread, &project, start.base.as_deref(), start.repos.as_deref())?;
        }
        self.world().keep(&thread.id, |r| r.unmade = false)?;
        self.ready(&thread.id)
    }

    /// Do what a project does in a new worktree, until that worked once.
    pub fn ready(&self, id: &str) -> Result<(), Error> {
        let record = self.world().live(id)?.record.clone();
        if !record.unready {
            return Ok(());
        }
        if record.thread.cloud.is_none() {
            self.prepared(&record.thread)?;
        }
        self.world().keep(id, |r| r.unready = false)
    }

    fn prepared(&self, thread: &Thread) -> Result<(), Error> {
        let (project, at) = (thread.project.clone().unwrap_or_default(), Path::new(&thread.cwd));
        let known = self.world().project(&project)?.clone();
        if known.setup.trim().is_empty() && !known.trusts() && known.shared.is_some_and(|s| !s.setup.is_empty()) {
            let text = format!("{FILE} has a command that prepares worktrees. Allow it under Settings, Projects");
            self.world().say(&thread.id, &|e| self.emit(e), Body::Note { text })?;
            return Ok(());
        }
        let setup = self.world().project(&project)?.preparation().to_owned();
        if !setup.trim().is_empty() && self.bounded(&thread.id) {
            let text = "The project's preparation did not run, since another computer started this".to_owned();
            self.world().say(&thread.id, &|e| self.emit(e), Body::Note { text })?;
            return Ok(());
        }
        if setup.trim().is_empty() {
            return Ok(());
        }
        let done = self.run_for(Some(&project), at, &setup, &[]);
        done.map_err(|e| Error(format!("{FAILED}:\n{}", e.0)))
    }

    fn project_for(&self, start: &StartThread, seat: &Seat) -> Result<Option<Project>, Error> {
        let Some(id) = &start.project else { return Ok(None) };
        let id = if matches!(seat, Seat::Pull { .. }) {
            id
        } else {
            parted(id).0
        };
        self.learn_shared(parted(id).0);
        self.project_at(id).map(Some)
    }

    /// Start a thread with its first prompt.
    pub fn start_on(self: &Arc<Self>, start: StartThread, seat: Seat) -> Result<Reply, Error> {
        self.launch_with(start, seat, |_| ())
    }

    /// Start a thread and change what is kept of it before anything else sees it.
    pub fn launch_with(
        self: &Arc<Self>,
        start: StartThread,
        seat: Seat,
        change: impl FnOnce(&mut Record),
    ) -> Result<Reply, Error> {
        self.launch_when(start, seat, None, change, |_| Ok(()))
    }

    /// The same for whoever sends the first prompt by itself, when `may` still allows it at the moment the thread is there.
    pub fn launch_when(
        self: &Arc<Self>,
        start: StartThread,
        seat: Seat,
        by: Option<Sender>,
        change: impl FnOnce(&mut Record),
        may: impl FnOnce(&World) -> Result<(), Error>,
    ) -> Result<Reply, Error> {
        let (thread, _) = self.launch_as(start, seat, by, change, |world| may(world).map(|()| None))?;
        let thread = Box::new(thread);
        Ok(Reply::Thread { thread })
    }

    /// The same, for whoever has to know its first turn too, by the name for [`World::runs`].
    pub fn launch_as(
        self: &Arc<Self>,
        start: StartThread,
        seat: Seat,
        by: Option<Sender>,
        change: impl FnOnce(&mut Record),
        may: impl FnOnce(&World) -> Result<Option<crate::outside::Outsider>, Error>,
    ) -> Result<(Thread, u64), Error> {
        if start.text.trim().is_empty() && start.files.is_empty() {
            return fail("Write a message first");
        }
        super::shelf::named(start.group.as_deref())?;
        let project = self.project_for(&start, &seat)?;
        let mut thread = begun(&start)?;
        let repo = self.seat(&mut thread, project.as_ref(), &seat)?;
        let (id, at) = (thread.id.clone(), thread.cwd.clone());
        let mut record = fresh(thread, repo.clone(), start.mode.clone());
        seated(&mut record, &seat, &start);
        change(&mut record);
        let mut world = self.world();
        let clean = |_: &Error| {
            if project.is_none() && !matches!(seat, Seat::Beside(_)) {
                std::fs::remove_dir(&at).ok();
            }
        };
        let outsider = may(&world).inspect_err(clean)?;
        let shares = |l: &Live| l.record.thread.worktree && l.record.thread.cwd == record.thread.cwd;
        if record.thread.worktree && world.threads.values().any(shares) {
            return fail("Another thread took that folder just now. Try again");
        }
        let live = Live {
            record,
            ..Live::default()
        };
        world.threads.insert(id.clone(), live);
        let mut first = first_prompt(&start, by, &world.live(&id)?.record);
        first.link = outsider.filter(|who| who.id != crate::auth::LOCAL).map(Into::into);
        let begun = world
            .begin(&id, &first, (By::Person, None), &|e| self.emit(e))
            .inspect_err(|e| {
                world.threads.remove(&id);
                clean(e);
            })?;
        let live = world.live(&id)?;
        let (thread, turn) = (live.record.thread.clone(), live.record.began);
        drop(world);
        let group = start.group.clone();
        if !matches!(seat, Seat::Pull { .. }) {
            self.name_later(&id, &thread.title, &first.text);
        }
        let made = thread.clone();
        self.set_off(&id, begun, first, move |hub| {
            repo.map_or(Ok(()), |repo| hub.prepare(&made, &repo, &seat, &start))
        });
        if group.is_some() {
            self.group_up(std::slice::from_ref(&id), group.as_deref()).ok();
        }
        Ok((thread, turn))
    }

    fn mark(&self, id: &str) {
        let said = self.world().fold(id).ok().and_then(|f| f.said);
        let Some(item) = said else { return };
        let keep = |m: &crate::marks::Marks<'_>, name: Option<&str>| {
            let done = m.keep(item);
            if let Err(e) = &done {
                let what = format!(
                    "No copy of the files in {} was kept: {}",
                    name.unwrap_or("a project"),
                    e.0
                );
                self.health.journal.write(crate::health::Level::Bad, &what);
            }
            done
        };
        let _still = crate::files::still();
        self.each_mark(id, keep).ok();
    }

    fn stands(&self, id: &str) -> Result<(), Error> {
        let folder = self.folder(id)?;
        if self.world().live(id)?.record.unmade {
            let there = folder.symlink_metadata().is_ok();
            if there || self.bring_back(id).is_err() {
                return fail("The worktree of this thread was not made. Send this message in a new thread");
            }
            self.world().keep(id, |r| r.unmade = false)?;
        }
        let whole = self.world().live(id)?.record.trees.is_empty();
        if folder.is_dir() && whole {
            return Ok(());
        }
        let Err(why) = self.bring_back(id) else { return Ok(()) };
        if folder.is_dir() {
            return fail(format!("The worktree of this thread is not whole: {}", why.0));
        }
        let why = if self.world().thread(id)?.worktree {
            format!(" ({})", why.0)
        } else {
            String::new()
        };
        let at = folder.display();
        fail(format!(
            "The folder {at} is gone{why}. Bring it back, or move the thread to a project or a new folder from its menu"
        ))
    }

    pub(super) fn deliver(self: &Arc<Self>, id: &str, begun: &Begun, prompt: &Held) -> Result<(), Error> {
        self.may_begin(id, begun.turn)?;
        self.stands(id)?;
        self.ready(id)?;
        self.current(id, begun.turn)?;
        self.mark(id);
        let (late, running) = (self.is_late(id), self.running(id)?);
        let there = self.may_use_cloud(id, running.is_some())?;
        let name = running.filter(|_| !late);
        let stays = self.takes_up(id, name.as_deref(), false)?;
        if let Some(name) = name.filter(|_| stays) {
            let carry = self.at_hand(id, &name, begun.item)?;
            self.may_begin(id, begun.turn)?;
            return self.give(id, &name, (prompt, begun), carry);
        }
        let record = self.world().live(id)?.record.clone();
        let (thread, name) = (record.thread.clone(), record.terminal.clone());
        let (tools, left_out) = if there { (None, None) } else { self.tools_for(&thread) };
        if let Some(text) = left_out {
            self.world().say(id, &|e| self.emit(e), Body::Note { text })?;
        }
        let env = if there {
            BTreeMap::default()
        } else {
            self.with_account(self.values_for(thread.project.as_deref())?, Path::new(&thread.cwd))
        };
        let labels = [("source", SOURCE), (THREAD, id)];
        let mut run = RunParams {
            name: Some(name.clone()),
            replace: true,
            labels: labels.map(|(k, v)| (k.to_owned(), v.to_owned())).into_iter().collect(),
            cwd: PathBuf::from(&thread.cwd),
            acp: Some(thread.agent),
            model: thread.model,
            effort: thread.effort.filter(|e| e != "default"),
            policy: Some(policy(thread.access)),
            questions: true,
            no_default_mcp: true,
            resume: thread.session,
            env,
            tools,
            ..RunParams::default()
        };
        if there {
            self.to_cloud(id, &mut run)?;
        } else {
            self.without_skills(&mut run, record.thread.project.as_deref())?;
        }
        let beside = self.first_told(&record);
        self.current(id, begun.turn)?;
        let (session, carry) = self.seated(&record, &run, begun.item)?;
        self.world()
            .note(id, |r| (r.may_full, r.told) = (false, Told::default()))?;
        self.keep_mode(id, &name, &session)?;
        if let Err(stopped) = self.may_begin(id, begun.turn) {
            self.let_go(&name);
            return Err(stopped);
        }
        self.give(id, &name, (prompt, begun), both(carry, beside))
    }

    pub(super) fn first_told(&self, record: &Record) -> Option<String> {
        record.untold.then(|| self.told_beside(&record.thread.id)).flatten()
    }

    fn give(
        self: &Arc<Self>,
        id: &str,
        name: &str,
        (prompt, begun): (&Held, &Begun),
        carry: Option<String>,
    ) -> Result<(), Error> {
        let mut whole = self.brief(prompt)?;
        let controls = self.world().is_control(id);
        let session = controls.then(|| self.shed().get(name)).transpose()?;
        let session = session.and_then(|info| Some(info.session?.id));
        let views = self.views_said(id);
        {
            let mut world = self.world();
            let there = world.cloud_brief(id);
            let brief = session.and_then(|session| world.control_brief(id, &session));
            let (mark, part) = brief.unzip();
            let carry = carry.filter(|_| world.live(id).is_ok_and(|l| l.record.owing()));
            for carry in [views, part, carry, there].into_iter().flatten() {
                whole.text = format!("{carry}\n\n{}", whole.text);
            }
            world.fold(id)?.sent = Some(whole.text.clone());
            let hands = |ledger: &mut Ledger| ledger.hands_over(id, &whole.text, prompt, mark);
            let sends = |r: &mut Record| {
                r.sends(begun.item, &whole.text);
                r.vm.ends &= r.thread.cloud.is_none();
            };
            world.keep_with(id, sends, hands)?;
        }
        let used = self.world().live(id)?.record.vm.used;
        let way = Way {
            id,
            name,
            item: begun.item,
        };
        let given = self.hand_over(way, begun, (prompt, &whole));
        if let Err(no) = &given {
            let unsure = matches!(no, Unsent::Unsure(_));
            self.world().note(id, |r| {
                r.vm.used &= used || unsure;
                if let Some(ours) = r.out.as_mut().filter(|o| o.item == begun.item) {
                    ours.unsure |= unsure;
                }
            })?;
        }
        given?;
        self.world().note(id, |r| r.vm.told |= r.thread.cloud.is_some())?;
        self.arrived(id, begun.item)?;
        self.takes_up(id, Some(name), true)?;
        self.catch_exit(id);
        Ok(())
    }

    pub(super) fn keep_mode(&self, id: &str, name: &str, session: &AcpSession) -> Result<(), Error> {
        let record = self.world().live(id)?.record.clone();
        self.goes_by(id, name, session, (record.thread.access, record.mode.as_ref()))
    }

    pub(super) fn hears_mode(&self, id: &str, mode: Option<&str>) -> Result<(), Error> {
        let mut world = self.world();
        let live = world.live(id)?;
        let was = live.mode.clone();
        live.hear_mode(mode);
        if live.mode != was {
            self.emit(live.offers(id));
        }
        Ok(())
    }

    pub(super) fn goes_by(
        &self,
        id: &str,
        name: &str,
        session: &AcpSession,
        (access, picked): (Access, Option<&String>),
    ) -> Result<(), Error> {
        self.hears_mode(id, session.mode.as_deref())?;
        let mode = asking(access, picked, &session.modes);
        if let Some(mode) = mode
            && session.mode.as_deref() != Some(mode)
        {
            self.shed().mode(name, mode)?;
            self.confirmed(name, session.clone(), |s| s.mode.as_deref() == Some(mode))?;
            self.hears_mode(id, Some(mode))?;
        }
        Ok(())
    }
}
