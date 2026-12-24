use std::path::{Path, PathBuf};
use std::sync::Arc;

use shed_client::Calls as _;
use shed_client::proto::{AcpSession, Policy, RunParams};
use shed_ui_core::call::StartThread;
use shed_ui_core::{Access, Body, Project, Reply, Status, Thread, fmt};

use crate::bridge::THREAD;
use crate::db::{Held, Record};
use crate::hub::{Hub, Live, SOURCE, Seat};
use crate::marks::Marks;
use crate::{Error, fail, now};
use shed_ui_forge::git;

pub(super) const fn policy(access: Access) -> Policy {
    match access {
        Access::Ask => Policy::Ask,
        Access::Full => Policy::Allow,
    }
}

fn asking<'a>(access: Access, picked: Option<&'a String>, modes: &'a [[String; 3]]) -> Option<&'a str> {
    let has = |id: &str| modes.iter().any(|[m, ..]| m == id);
    match (picked, access) {
        (Some(mode), _) => has(mode).then_some(mode),
        (None, Access::Ask) => ["default", "read-only"].into_iter().find(|id| has(id)),
        (None, Access::Full) => None,
    }
}

impl Hub {
    fn seat(&self, thread: &mut Thread, project: &Project, seat: &Seat) -> Result<Option<String>, Error> {
        let repo = PathBuf::from(&project.path);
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
        if !thread.worktree {
            (thread.cwd, thread.branch) = (project.path.clone(), git::branch(&repo));
            return Ok(None);
        }
        if !git::is_repo(&repo) {
            return fail("A worktree needs a git repository");
        }
        let name = format!(
            "{}-{}",
            fmt::slug(&thread.title),
            thread.id.get(..4).unwrap_or(&thread.id)
        );
        let trees = self.config.data.join("worktrees").join(fmt::slug(&project.name));
        thread.cwd = trees.join(&name).display().to_string();
        thread.branch = Some(format!("shed-ui/{name}"));
        if let Seat::Pull { branch, link, .. } = seat {
            (thread.branch, thread.pull_request) = (Some(branch.clone()), Some(link.clone()));
            thread.pull_state = Some("open".into());
        }
        Ok(Some(project.path.clone()))
    }

    fn prepare(&self, thread: &Thread, repo: &str, seat: &Seat, base: Option<&str>) -> Result<(), Error> {
        let (repo, at) = (Path::new(repo), Path::new(&thread.cwd));
        match (seat, &thread.branch) {
            (Seat::Pull { number, branch, .. }, _) => {
                git::add_bare_worktree(repo, at)?;
                self.forge_at(repo)?.check_out(at, *number, branch)?;
            }
            (_, Some(branch)) => git::add_worktree(repo, at, branch, base)?,
            (_, None) => {}
        }
        let project = thread.project.clone().unwrap_or_default();
        let setup = self.world().project(&project)?.setup.clone();
        if setup.trim().is_empty() {
            return Ok(());
        }
        let values = self.world().values_of(Some(&project))?;
        let values: Vec<(&str, &str)> = values.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let (ok, out, err) = git::run_with(at, "/bin/sh", &["-c", &setup], &values)?;
        let said = [out, err].concat();
        let tail: Vec<&str> = said.trim().lines().rev().take(8).collect();
        let tail: String = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
        if ok {
            Ok(())
        } else {
            fail(format!("The project's preparation failed:\n{tail}"))
        }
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
        let project = self.world().project(&start.project)?.clone();
        let mut thread = Thread {
            id: crate::auth::new_id()?,
            project: Some(project.id.clone()),
            title: fmt::title_from(&start.text),
            agent: start.agent,
            model: start.model,
            effort: start.effort,
            access: start.access,
            worktree: start.worktree,
            status: Status::Starting,
            created: now(),
            updated: now(),
            ..Thread::default()
        };
        let repo = self.seat(&mut thread, &project, &seat)?;
        let id = thread.id.clone();
        let mut record = Record {
            terminal: format!("ui-{id}"),
            repo: repo.clone(),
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
        let first = Held {
            text: start.text,
            files: start.files,
        };
        self.begin(&id, &first)?;
        let (hub, made) = (Arc::clone(self), thread.clone());
        std::thread::spawn(move || {
            let ready = match &repo {
                Some(repo) => hub.prepare(&made, repo, &seat, start.base.as_deref()),
                None => Ok(()),
            };
            if let Err(e) = ready.and_then(|()| hub.deliver(&id, &first)) {
                hub.failed(&id, &e);
            }
        });
        Ok(Reply::Thread { thread })
    }

    fn begin(&self, id: &str, prompt: &Held) -> Result<(), Error> {
        let mut world = self.world();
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
            (r.thread.snoozed, r.thread.archived) = (None, false);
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
        if let (Some(item), Ok(dir)) = (said, self.folder(id)) {
            Marks::of(&dir, id).and_then(|m| m.keep(item)).ok();
        }
    }

    fn deliver(self: &Arc<Self>, id: &str, prompt: &Held) -> Result<(), Error> {
        self.mark(id);
        let shed = self.shed();
        if let Some(name) = self.running(id)? {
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
        let labels = [("source", SOURCE), (THREAD, id)];
        let run = RunParams {
            name: Some(name.clone()),
            replace: true,
            labels: labels.map(|(k, v)| (k.to_owned(), v.to_owned())).into_iter().collect(),
            cwd: PathBuf::from(&thread.cwd),
            acp: Some(thread.agent),
            model: thread.model,
            effort: thread.effort.filter(|e| e != "default"),
            policy: Some(policy(thread.access)),
            resume: thread.session,
            env: self.world().values_of(thread.project.as_deref())?,
            tools,
            ..RunParams::default()
        };
        let (session, carry) = self.seated(record, &run)?;
        self.keep_mode(id, &name, &session)?;
        self.give(id, &name, prompt, carry)?;
        self.edit(id, |r| (r.carry, r.tip) = (None, None)).map(drop)
    }

    fn give(&self, id: &str, name: &str, prompt: &Held, carry: Option<String>) -> Result<(), Error> {
        let mut whole = self.brief(prompt)?;
        if let Some(carry) = carry {
            whole.text = format!("{carry}\n\n{}", whole.text);
        }
        self.world().fold(id)?.sent = Some(whole.text.clone());
        self.hand_over(name, &whole)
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
