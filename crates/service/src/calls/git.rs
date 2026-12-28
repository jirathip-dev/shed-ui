use std::sync::{Arc, PoisonError};

use shed_client::Calls as _;
use shed_ui_core::place::parted;
use shed_ui_core::{Body, Event, GitCall, Linked, Reply, Tie};

use crate::db::{Carry, Change};
use crate::ground::holder;
use crate::hub::Hub;
use crate::repos::{Kind, inner};
use crate::{Error, fail};
use shed_ui_forge::{changes, git, history};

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
            GitCall::Diff { thread, scope, path } => {
                let (all, at) = (self.checkouts(&thread)?, self.checkout(&thread)?);
                Ok(text(changes::diff(
                    &at.path,
                    scope,
                    &inner(&all, &at),
                    path.as_deref(),
                )?))
            }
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
                let _still = crate::files::still();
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
        let pull = |link: &String, title: &str| Linked {
            link: link.clone(),
            place: self.place_of(link),
            kind: Tie::Pull,
            title: title.to_owned(),
            state: Some("open".into()),
            merged: None,
        };
        let was = self.world().thread(parted(thread).0)?.pull_request.clone();
        let ground = holder(&at.path, &self.world().projects);
        let own = at.kind == Kind::Own || was.is_none();
        let other = if own {
            was.filter(|w| *w != link)
        } else {
            Some(link.clone())
        };
        let other = other.map(|other| pull(&other, if own { "Pull request" } else { title }));
        let (mut world, id) = (self.world(), parted(thread).0);
        world.work_in(id, ground.as_slice(), &mut |e| self.emit(e));
        world.edit(id, &|e| self.emit(e), |r| {
            if let Some(other) = other
                && !r.thread.linked.iter().any(|l| l.link == other.link)
                && (!own || r.thread.pull_state.as_deref() == Some("open"))
            {
                r.thread.linked.push(other);
            }
            if own {
                r.thread.pull_request = Some(link.clone());
                r.thread.pull_state = Some("open".into());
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
        self.at_rest(id)?;
        let launching = Arc::clone(&self.world().live(id)?.launching);
        let _alone = launching.lock().unwrap_or_else(PoisonError::into_inner);
        self.at_rest(id)?;
        if let Some(folder) = self.out_of_reach(id)? {
            return fail(format!(
                "{folder} cannot be reached, so nothing went back. Bring it back, or take it out of the project"
            ));
        }
        let rest = || if forget { self.forget(id, item) } else { Ok(()) };
        let left = if forget && self.checkouts(id)?.is_empty() {
            rest()?;
            Vec::new()
        } else {
            self.go_back(id, item, rest)?
        };
        let mut notes = Vec::new();
        if !forget {
            notes.push("The files went back to before a message. The agent still remembers what it did since.".into());
        }
        if !left.is_empty() {
            let left = left.join(", ");
            notes.push(format!(
                "{left}: left as it is, since no copy of its files from then was kept"
            ));
        }
        for text in notes {
            self.world().say(id, &|e| self.emit(e), Body::Note { text })?;
        }
        self.git(id)
    }

    fn at_rest(&self, id: &str) -> Result<(), Error> {
        if self.world().thread(id)?.status.busy() {
            return fail("Stop the agent first");
        }
        Ok(())
    }

    fn forget(&self, id: &str, item: u64) -> Result<(), Error> {
        if let Some(name) = self.running(id)? {
            self.shed().close(&name)?;
        }
        let mut world = self.world();
        if world.thread(id)?.status.busy() {
            return fail("A message started the agent again, so nothing went back");
        }
        world.fold(id)?;
        world.catch_up()?;
        world.show_missed(id)?;
        let mut record = world.live(id)?.record.clone();
        let old = record.thread.session.take();
        (record.approval, record.carry, record.tip) = (None, Some(Carry::Talk), None);
        (record.thread.used, record.thread.window) = (0, 0);
        world.hide(old)?;
        let items = world.fold(id)?.items.iter().map(|i| i.id);
        let gone: Vec<u64> = items.filter(|i| *i >= item).collect();
        let mut ledger = world.ledger.clone();
        let was = world.thread(id)?.clone();
        ledger.sees(&was, &mut record.thread);
        let change = Change {
            record: &record,
            items: &[],
            gone: &gone,
        };
        world.write(&[change], ledger)?;
        let live = world.live(id)?;
        (live.fold, live.record) = (None, record);
        self.emit(Event::Resync);
        Ok(())
    }
}
