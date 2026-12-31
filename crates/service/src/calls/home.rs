use std::path::{Path, PathBuf};
use std::sync::Arc;

use shed_ui_core::call::StartThread;
use shed_ui_core::cloud::CLOUD;
use shed_ui_core::{Body, Reply, Thread, fmt};

use crate::cloud::Vm;
use crate::db::Carry;
use crate::hub::{Hub, Seat};
use crate::{Error, fail};
use shed_ui_forge::git;

impl Hub {
    pub(super) fn start_call(self: &Arc<Self>, mut start: StartThread, once: Option<String>) -> Result<Reply, Error> {
        if let Some(parent) = start.beside.clone() {
            return self.aside(&parent, start, once);
        }
        if start.on.as_deref() == Some(CLOUD) {
            return self.start_in_cloud(start, once);
        }
        if let Some(gone) = self.start_far(&start, once.as_deref())? {
            return Ok(gone);
        }
        let also = std::mem::take(&mut start.also);
        if also.is_empty() {
            return self.launch_with(start, Seat::New, |r| r.took.extend(once));
        }
        let Some(project) = &start.project else {
            return fail("Several models need a project, so each gets a worktree of its own");
        };
        if self.checkouts(project)?.is_empty() {
            return fail("Several models need a git repository, so each gets a worktree of its own");
        }
        start.worktree = true;
        for (at, picked) in also.into_iter().enumerate() {
            let name = once.as_ref().map(|once| format!("{once} and {at}"));
            if name.as_ref().is_some_and(|n| self.taker(n).is_some()) {
                continue;
            }
            let same = picked.agent == start.agent;
            let next = StartThread {
                effort: start.effort.clone().filter(|_| same),
                mode: start.mode.clone().filter(|_| same),
                agent: picked.agent,
                model: picked.model,
                ..start.clone()
            };
            self.launch_with(next, Seat::New, |r| r.took.extend(name))?;
        }
        self.launch_with(start, Seat::New, |r| r.took.extend(once))
    }

    /// Where threads without a project have their folders.
    pub fn scratch(&self) -> PathBuf {
        let at = self.config.data.join("scratch");
        at.canonicalize().unwrap_or(at)
    }

    pub(super) fn scratch_for(&self, thread: &Thread) -> Result<PathBuf, Error> {
        if git::is_repo(&self.config.data) {
            return fail("shed-ui keeps its data inside a git repository, so a thread needs a project here");
        }
        let id = thread.id.get(..8).unwrap_or(&thread.id);
        let day = jiff::Zoned::now().date();
        let at = self.scratch().join(format!("{day}-{}-{id}", fmt::slug(&thread.title)));
        std::fs::create_dir_all(&at)?;
        Ok(at.canonicalize()?)
    }

    pub(super) fn relocate(&self, id: &str, project: Option<&str>) -> Result<Reply, Error> {
        let thread = self.world().thread(id)?.clone();
        if thread.active() {
            return fail("Stop the agent first, then move the thread");
        }
        let (at, name) = match project {
            Some(project) => {
                let project = self.world().project(project)?.clone();
                (PathBuf::from(project.path), project.name)
            }
            None => (self.scratch_for(&thread)?, "a new folder".to_owned()),
        };
        if !at.is_dir() {
            return fail(format!("{} is not there", at.display()));
        }
        if at == Path::new(&thread.cwd) {
            return self.edit(id, |r| r.thread.project = project.map(str::to_owned));
        }
        let here = if thread.cloud.is_some() {
            " It works on this computer now."
        } else {
            ""
        };
        let text = format!("Moved to {name}. The files stay where they were.{here}");
        self.reseat(id, project, &at, text)
    }

    pub(super) fn reseat(&self, id: &str, project: Option<&str>, at: &Path, text: String) -> Result<Reply, Error> {
        self.rest(id)?;
        self.each_mark(id, |m, _| m.forget()).ok();
        let branch = git::branch(at);
        let mut world = self.world();
        let emit = |e| self.emit(e);
        let old = world.live(id)?.record.thread.session.clone();
        world.hide(old)?;
        world.say(id, &emit, Body::Note { text })?;
        let thread = world.edit(id, &emit, |r| {
            (r.repo, r.vm, r.thread.cloud) = (None, Vm::default(), None);
            r.owes(Some(Carry::Talk), None);
            (r.unready, r.unmade) = (false, false);
            r.pulls.clear();
            r.trees.clear();
            r.ground.clear();
            let t = &mut r.thread;
            t.session = None;
            (t.project, t.cwd) = (project.map(str::to_owned), at.display().to_string());
            (t.branch, t.worktree) = (branch, false);
            (t.pull_request, t.pull_state, t.error) = (None, None, None);
            (t.used, t.window, t.next) = (0, 0, None);
        })?;
        Ok(Reply::Thread {
            thread: Box::new(thread),
        })
    }
}
