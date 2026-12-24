use std::path::Path;

use shed_client::Calls as _;
use shed_ui_core::{Body, Event, GitCall, Reply};

use super::branch::told;
use crate::hub::Hub;
use crate::marks::Marks;
use crate::{Error, fail};
use shed_ui_forge::git;

impl Hub {
    pub(super) fn git_call(&self, call: GitCall) -> Result<Reply, Error> {
        let text = |text| Reply::Text { text };
        match call {
            GitCall::Status { thread } => self.git(&thread),
            GitCall::Diff { thread, scope } => Ok(text(git::diff(&self.folder(&thread)?, scope)?)),
            GitCall::TurnDiff { thread, item } => Marks::of(&self.folder(&thread)?, &thread)?.diff(item).map(text),
            GitCall::Rewind { thread, item, forget } => self.rewind(&thread, item, forget),
            GitCall::Branches { project } => {
                let path = self.world().project(&project)?.path.clone();
                Ok(Reply::Names {
                    names: git::branches(Path::new(&path))?,
                })
            }
            GitCall::Commit { thread, message } => {
                git::commit(&self.folder(&thread)?, &message)?;
                self.git(&thread)
            }
            GitCall::Push { thread } => {
                git::push(&self.folder(&thread)?)?;
                self.git(&thread)
            }
            GitCall::PullRequest { thread, title, body } => {
                let link = self.propose(&self.folder(&thread)?, &title, &body)?;
                self.edit(&thread, |r| r.thread.pull_request = Some(link.clone()))?;
                Ok(text(link))
            }
        }
    }

    fn git(&self, id: &str) -> Result<Reply, Error> {
        let git = git::status(&self.folder(id)?);
        let branch = Some(git.branch.clone()).filter(|b| !b.is_empty());
        if self.world().thread(id)?.branch != branch {
            self.edit(id, |r| r.thread.branch = branch)?;
        }
        Ok(Reply::Git { git })
    }

    fn rewind(&self, id: &str, item: u64, forget: bool) -> Result<Reply, Error> {
        if self.world().thread(id)?.status.busy() {
            return fail("Stop the agent first");
        }
        let folder = self.folder(id)?;
        if !forget || git::is_repo(&folder) {
            Marks::of(&folder, id)?.rewind(item)?;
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
