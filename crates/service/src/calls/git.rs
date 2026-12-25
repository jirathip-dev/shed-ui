use shed_client::Calls as _;
use shed_ui_core::place::parted;
use shed_ui_core::{Body, Event, GitCall, Reply};

use super::branch::told;
use crate::hub::Hub;
use crate::repos::{Kind, inner};
use crate::{Error, fail};
use shed_ui_forge::{git, history};

fn pulled(count: u32) -> String {
    match count {
        0 => "Nothing new to pull".into(),
        1 => "Pulled 1 commit".into(),
        n => format!("Pulled {n} commits"),
    }
}

impl Hub {
    pub(super) fn git_call(&self, call: GitCall) -> Result<Reply, Error> {
        let text = |text| Reply::Text { text };
        match call {
            GitCall::Status { thread } => self.git(&thread),
            GitCall::Diff { thread, scope } => Ok(text(git::diff(&self.checkout(&thread)?.path, scope)?)),
            GitCall::TurnDiff { thread, item } => {
                let all = self.each_mark(&thread, |m, name| m.diff(item, name))?;
                Ok(text(all.join("\n")))
            }
            GitCall::Repos { project } => Ok(Reply::Names {
                names: self.beside_own(&project)?,
            }),
            GitCall::Join { thread } => self.add_repo(&thread),
            GitCall::Rewind { thread, item, forget } => self.rewind(&thread, item, forget),
            GitCall::Branches { project } => {
                let mut names: Vec<String> = Vec::new();
                for at in self.checkouts(&project)? {
                    let more = git::branches(&at.path)?.into_iter();
                    let new: Vec<String> = more.filter(|b| !names.contains(b)).collect();
                    names.extend(new);
                }
                if names.is_empty() {
                    return fail("There is no git repository here");
                }
                Ok(Reply::Names { names })
            }
            GitCall::Draft { thread } => self.draft(&thread),
            GitCall::Commit { thread, message } => {
                let (all, at) = (self.checkouts(&thread)?, self.checkout(&thread)?);
                git::commit(&at.path, &message, &inner(&all, &at))?;
                self.git(&thread)
            }
            GitCall::Push { thread } => {
                git::push(&self.checkout(&thread)?.path)?;
                self.git(&thread)
            }
            GitCall::Commits { thread } => Ok(Reply::Commits {
                commits: history::commits(&self.checkout(&thread)?.path)?,
            }),
            GitCall::CommitDiff { thread, commit } => {
                Ok(text(history::commit_diff(&self.checkout(&thread)?.path, &commit)?))
            }
            GitCall::Pull { thread } => Ok(text(pulled(history::pull(&self.checkout(&thread)?.path)?))),
            GitCall::Watch { thread, on } => self.watch(&thread, on),
            GitCall::Link { thread, item } => {
                let found = self.tie(&thread, &item)?;
                Ok(text(format!("Linked to {}", found.called())))
            }
            GitCall::Unlink { thread, link } => self.untie(&thread, &link),
            GitCall::PullRequest { thread, title, body } => Ok(text(self.open_pull(&thread, &title, &body)?)),
        }
    }

    /// Push a thread's branch, open a pull request for it and tie the two together. Returns the link.
    pub fn open_pull(&self, thread: &str, title: &str, body: &str) -> Result<String, Error> {
        let at = self.checkout(thread)?;
        let link = self.propose(&at.path, title, body)?;
        self.edit(parted(thread).0, |r| {
            if at.kind == Kind::Own || r.thread.pull_request.is_none() {
                r.thread.pull_request = Some(link.clone());
            }
            r.pulls.insert(at.name.unwrap_or_default(), link.clone());
        })?;
        Ok(link)
    }

    fn beside_own(&self, project: &str) -> Result<Vec<String>, Error> {
        let all = self.checkouts(project)?.into_iter();
        let more = all.filter(|c| c.kind != Kind::Module);
        Ok(more.filter_map(|c| c.name).collect())
    }

    fn rewind(&self, id: &str, item: u64, forget: bool) -> Result<Reply, Error> {
        if self.world().thread(id)?.status.busy() {
            return fail("Stop the agent first");
        }
        if !forget || !self.checkouts(id)?.is_empty() {
            self.each_mark(id, |m, _| m.rewind(item))?;
        }
        if forget {
            self.forget(id, item)?;
            return self.git(id);
        }
        let text = "The files went back to before a message. The agent still remembers what it did since.";
        self.world()
            .say(id, &|e| self.emit(e), Body::Note { text: text.into() })?;
        self.git(id)
    }

    fn forget(&self, id: &str, item: u64) -> Result<(), Error> {
        if let Some(name) = self.running(id)? {
            self.shed().close(&name)?;
        }
        let mut world = self.world();
        let fold = world.fold(id)?;
        fold.items.retain(|i| i.id < item);
        let left = std::mem::take(&mut fold.items);
        let carry = told(&left);
        world.db.cut(id, item)?;
        let old = world.live(id)?.record.thread.session.take();
        world.hide(old)?;
        let live = world.live(id)?;
        (live.fold, live.record.approval) = (None, None);
        (live.record.carry, live.record.transcript, live.record.tip) = (carry, None, None);
        world.edit(id, &|e| self.emit(e), |r| (r.thread.used, r.thread.window) = (0, 0))?;
        self.emit(Event::Resync);
        Ok(())
    }
}
