use std::path::{Path, PathBuf};
use std::sync::Arc;

use shed_client::Calls as _;
use shed_client::proto::{AcpSession, Policy, RunParams};
use shed_ui_core::call::StartThread;
use shed_ui_core::place::parted;
use shed_ui_core::shared::FILE;
use shed_ui_core::{Access, Body, Project, Reply, Status, Thread, fmt};

use crate::bridge::THREAD;
use crate::db::{Held, Record};
use crate::hub::{Hub, Live, SOURCE, Seat};
use crate::repos::of_project;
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

impl Hub {
    pub fn seat(&self, thread: &mut Thread, project: Option<&Project>, seat: &Seat) -> Result<Option<String>, Error> {
        if let Seat::Beside(other) = seat {
            let world = self.world();
            let record = &world
                .threads
                .get(other)
                .ok_or_else(|| Error("That thread is gone".into()))?
                .record;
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
            thread.id.get(..4).unwrap_or(&thread.id)
        );
        let trees = self.trees_folder().join(fmt::slug(&project.name));
        thread.cwd = trees.join(&name).display().to_string();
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
        self.prepared(thread)
    }

    /// Do what a project does in a new worktree.
    pub fn prepared(&self, thread: &Thread) -> Result<(), Error> {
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
        done.map_err(|e| Error(format!("The project's preparation failed:\n{}", e.0)))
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
        if start.text.trim().is_empty() && start.files.is_empty() {
            return fail("Write a message first");
        }
        let project = self.project_for(&start, &seat)?;
        let mut thread = begun(&start)?;
        let repo = self.seat(&mut thread, project.as_ref(), &seat)?;
        let id = thread.id.clone();
        let mut record = Record {
            terminal: format!("ui-{id}"),
            repo: repo.clone(),
            mode: start.mode.clone(),
            thread,
            ..Record::default()
        };
        change(&mut record);
        let mut world = self.world();
        world.db.save(&record, &[])?;
        let live = Live {
            record,
            ..Live::default()
        };
        world.threads.insert(id.clone(), live);
        let thread = world.edit(&id, &|e| self.emit(e), |_| {})?;
        drop(world);
        if start.group.is_some() {
            self.group_up(std::slice::from_ref(&id), start.group.as_deref())?;
        }
        let first = Held {
            text: start.text.clone(),
            files: start.files.clone(),
        };
        self.begin(&id, &first)?;
        if !matches!(seat, Seat::Pull { .. }) {
            self.name_later(&id, &thread.title, &first.text);
        }
        let (hub, made) = (Arc::clone(self), thread.clone());
        std::thread::spawn(move || {
            let ready = repo.map_or(Ok(()), |repo| hub.prepare(&made, &repo, &seat, &start));
            if let Err(e) = ready.and_then(|()| hub.deliver(&id, &first)) {
                hub.failed(&id, &e);
            }
        });
        Ok(Reply::Thread {
            thread: Box::new(thread),
        })
    }

    fn begin(&self, id: &str, prompt: &Held) -> Result<(), Error> {
        let mut world = self.world();
        if let Some(moved) = &world.thread(id)?.moved {
            return fail(format!("This thread goes on on {}", moved.name));
        }
        let emit = |e| self.emit(e);
        let said = Body::User {
            text: prompt.text.clone(),
            files: prompt.files.clone(),
        };
        let item = world.say(id, &emit, said)?;
        let fold = world.fold(id)?;
        fold.said = Some(item);
        (fold.sent, fold.turn_at) = (Some(prompt.text.clone()), Some(now()));
        world.live(id)?.halted = false;
        world.edit(id, &emit, |r| {
            r.thread.status = Status::Starting;
            (r.thread.updated, r.thread.working_since) = (now(), Some(now()));
            (r.thread.settled, r.thread.unread, r.thread.error) = (false, false, None);
            (r.thread.snoozed, r.thread.archived, r.thread.next) = (None, false, None);
            (r.thread.limit, r.resumed, r.quiet) = (None, 0, false);
            r.going = None;
        })?;
        Ok(())
    }

    /// Send a prompt, or hold it until the running turn ends.
    pub fn send(self: &Arc<Self>, id: &str, text: &str, files: Vec<String>) -> Result<(), Error> {
        if text.trim().is_empty() && files.is_empty() {
            return fail("Write a message first");
        }
        let prompt = Held {
            text: text.to_owned(),
            files,
        };
        let world = self.world();
        if world.thread(id)?.status.busy() {
            drop(world);
            return self.hold(id, prompt);
        }
        drop(world);
        self.begin(id, &prompt)?;
        let (hub, id) = (Arc::clone(self), id.to_owned());
        std::thread::spawn(move || {
            if let Err(e) = hub.deliver(&id, &prompt) {
                hub.failed(&id, &e);
            }
        });
        Ok(())
    }

    fn mark(&self, id: &str) {
        let said = self.world().fold(id).ok().and_then(|f| f.said);
        if let Some(item) = said {
            self.each_mark(id, |m, _| m.keep(item)).ok();
        }
    }

    fn deliver(self: &Arc<Self>, id: &str, prompt: &Held) -> Result<(), Error> {
        let folder = self.folder(id)?;
        if !folder.is_dir() && !self.bring_back(id) {
            let at = folder.display();
            return fail(format!(
                "The folder {at} is gone. Bring it back, or move the thread to a project or a new folder from its menu"
            ));
        }
        self.mark(id);
        let shed = self.shed();
        let late = self.is_late(id);
        if let Some(name) = self.running(id)?.filter(|_| !late) {
            if let Some(session) = shed.get(&name)?.session {
                self.keep_mode(id, &name, &session)?;
            }
            return self.give(id, &name, prompt, None);
        }
        let record = self.world().live(id)?.record.clone();
        let (thread, name) = (record.thread.clone(), record.terminal.clone());
        let (tools, left_out) = self.tools_for(&thread);
        if let Some(text) = left_out {
            self.world().say(id, &|e| self.emit(e), Body::Note { text })?;
        }
        let env = self.values_for(thread.project.as_deref())?;
        let env = self.with_account(env, Path::new(&thread.cwd));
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
        self.without_skills(&mut run, record.thread.project.as_deref())?;
        let beside = record.thread.session.is_none().then(|| self.told_beside(id)).flatten();
        let (session, carry) = self.seated(record, &run)?;
        let carry = [carry, beside]
            .into_iter()
            .flatten()
            .reduce(|a, b| format!("{b}\n\n{a}"));
        self.keep_mode(id, &name, &session)?;
        self.give(id, &name, prompt, carry)?;
        self.edit(id, |r| (r.carry, r.tip) = (None, None)).map(drop)
    }

    fn give(&self, id: &str, name: &str, prompt: &Held, carry: Option<String>) -> Result<(), Error> {
        let mut whole = self.brief(prompt)?;
        for carry in [self.views_said(id), carry].into_iter().flatten() {
            whole.text = format!("{carry}\n\n{}", whole.text);
        }
        self.world().fold(id)?.sent = Some(whole.text.clone());
        self.hand_over(name, &whole, false)
    }

    pub(super) fn keep_mode(&self, id: &str, name: &str, session: &AcpSession) -> Result<(), Error> {
        let record = self.world().live(id)?.record.clone();
        if let Some(mode) = asking(record.thread.access, record.mode.as_ref(), &session.modes)
            && session.mode.as_deref() != Some(mode)
        {
            self.shed().mode(name, mode)?;
            self.confirmed(name, session.clone(), |s| s.mode.as_deref() == Some(mode))?;
            self.world().live(id)?.mode = Some(mode.to_owned());
        }
        Ok(())
    }
}
