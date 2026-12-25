use std::path::{Path, PathBuf};
use std::sync::Arc;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use shed_ui_core::{Access, Body, Item, Moved};
use shed_ui_forge::{git, parcel};

use super::{Computer, SLOW, client, repository};
use crate::db::Record;
use crate::hub::Hub;
use crate::outside::{Level, MOST};
use crate::repos::{Kind, inner};
use crate::{Error, fail};

const WORDS: usize = 8 << 20;
const FILES: usize = 20 << 20;

/// What travels with the code of a thread.
#[derive(Debug, Serialize, Deserialize)]
pub struct Code {
    /// Its project over there; none: clone `address` first.
    pub project: Option<String>,
    pub address: Option<String>,
    pub head: String,
    pub branch: Option<String>,
    pub more: Vec<String>,
}

/// A thread on its way to another computer. The bundle and the files follow it.
#[derive(Debug, Serialize, Deserialize)]
pub struct Load {
    pub key: String,
    pub title: String,
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub access: Access,
    pub items: Vec<Item>,
    /// None: a folder of its own.
    pub code: Option<Code>,
    pub bundle: usize,
    /// Its attachments, with their sizes.
    pub files: Vec<(String, usize)>,
    /// What its agent goes on with over there.
    pub next: Option<String>,
}

/// Where a thread arrived.
#[derive(Debug, Serialize, Deserialize)]
pub struct Arrived {
    pub thread: String,
}

/// How a move went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Went {
    There(Moved),
    Missing(String),
}

/// How to move a thread.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trip {
    pub thread: String,
    pub computer: String,
    /// Clone the project there when it is missing.
    pub adding: bool,
    pub next: Option<String>,
}

fn recent(mut items: Vec<Item>) -> Vec<Item> {
    let mut room = WORDS;
    let fits = |i: &&Item| {
        let size = serde_json::to_string(i).map_or(WORDS, |t| t.len());
        let left = room.checked_sub(size);
        room = left.unwrap_or(0);
        left.is_some()
    };
    let keep = items.iter().rev().take_while(fits).count();
    items.drain(..items.len() - keep);
    items
}

enum Cargo {
    Folder,
    Code(Code),
    Missing(String),
}

impl Hub {
    fn may_move(&self, id: &str) -> Result<Record, Error> {
        let record = self.world().live(id)?.record.clone();
        let thread = &record.thread;
        let why = if thread.moved.is_some() {
            "This thread has moved already"
        } else if thread.status.busy() {
            "Stop the agent first, or wait until it is done"
        } else if thread.task {
            "This thread works for another one. Move that one"
        } else if !record.held.is_empty() {
            "Messages still wait here. Send or remove them first"
        } else if self.tasks(id).iter().any(|t| t.status.busy()) {
            "Agents still work for this thread. Wait for them, or stop them"
        } else {
            return Ok(record);
        };
        fail(why)
    }

    fn attached(&self, items: &[Item]) -> Vec<(String, Vec<u8>)> {
        let mut room = FILES;
        let mut out: Vec<(String, Vec<u8>)> = Vec::new();
        let files = items.iter().rev().filter_map(|i| match &i.body {
            Body::User { files, .. } => Some(files),
            _ => None,
        });
        for name in files.flatten() {
            let Ok(bytes) = self.read_upload(name) else { continue };
            if out.iter().any(|(n, _)| n == name) || bytes.len() > room {
                continue;
            }
            room -= bytes.len();
            out.push((name.clone(), bytes));
        }
        out
    }

    fn alone(&self, id: &str) -> Result<Vec<String>, Error> {
        let all = self.checkouts(id)?;
        for at in all
            .iter()
            .filter(|c| !c.missing && c.kind != Kind::Own && c.kind != Kind::Module)
        {
            let name = at.name.clone().unwrap_or_default();
            if git::changed(&at.path) > 0 || git::ahead(&at.path) {
                return fail(format!("{name} has work that was not pushed. Commit and push it first"));
            }
        }
        let own = all.iter().find(|c| c.kind == Kind::Own);
        Ok(own.map_or_default(|own| inner(&all, own)))
    }

    fn whither(record: &Record, computer: &Computer, adding: bool) -> Result<Cargo, Error> {
        let at = Path::new(&record.thread.cwd);
        if !at.is_dir() {
            return fail(format!("The folder {} is gone", at.display()));
        }
        if !git::is_repo(at) {
            return if record.thread.project.is_none() {
                Ok(Cargo::Folder)
            } else {
                fail("Only a project that is a git repository can move with its thread")
            };
        }
        let Some(address) = git::remote(at) else {
            return fail("This repository has no remote, so the other computer cannot have it");
        };
        let project = computer.copy_of(computer.level, &repository(at).unwrap_or_default())?;
        if project.is_none() && !adding {
            return Ok(Cargo::Missing(git::plain(&address)));
        }
        Ok(Cargo::Code(Code {
            address: project.is_none().then(|| git::plain(&address)),
            project,
            head: String::new(),
            branch: None,
            more: Vec::new(),
        }))
    }

    fn pack(&self, record: &Record, load: &mut Load, store: &Path, whole: bool) -> Result<Vec<u8>, Error> {
        let (at, to) = (Path::new(&record.thread.cwd), store.join("bundle"));
        if let Some(code) = &mut load.code {
            let own = |t: &shed_ui_core::Thread| t.worktree && t.cwd != record.thread.cwd && Path::new(&t.cwd).is_dir();
            let tasks = self.tasks(&record.thread.id).into_iter().filter(own);
            let name = |t: &shed_ui_core::Thread| t.branch.as_deref().unwrap_or(&t.id).replace('/', "-");
            let tasks: Vec<(String, PathBuf)> = tasks.map(|t| (name(&t), PathBuf::from(&t.cwd))).collect();
            let leave = self.alone(&record.thread.id)?;
            let parcel = parcel::pack(at, &load.key, &to, (&tasks, &leave), whole)?;
            (code.head, code.branch, code.more) = (parcel.head, parcel.branch, parcel.more);
        } else {
            parcel::pack_folder(at, &load.key, &store.join("git"), &to)?;
        }
        let bytes = std::fs::read(&to)?;
        load.bundle = bytes.len();
        Ok(bytes)
    }

    fn carry(&self, record: &Record, trip: &Trip, (computer, code): (&Computer, Option<Code>)) -> Result<Moved, Error> {
        let thread = &record.thread;
        let items = recent(self.world().fold(&thread.id)?.items.clone());
        let files = self.attached(&items);
        let mut load = Load {
            key: thread.id.clone(),
            title: thread.title.clone(),
            agent: thread.agent.clone(),
            model: thread.model.clone(),
            effort: thread.effort.clone(),
            access: thread.access,
            items,
            code,
            bundle: 0,
            files: files.iter().map(|(n, b)| (n.clone(), b.len())).collect(),
            next: trip.next.clone(),
        };
        let files: Vec<u8> = files.into_iter().flat_map(|(_, b)| b).collect();
        for whole in [false, true] {
            let store = self.config.data.join("moving").join(&thread.id);
            std::fs::remove_dir_all(&store).ok();
            std::fs::create_dir_all(&store)?;
            let bundle = self.pack(record, &mut load, &store, whole);
            std::fs::remove_dir_all(&store).ok();
            let mut body = serde_json::to_vec(&load)?;
            body.push(b'\n');
            body.extend(bundle?);
            body.extend(&files);
            if let Some(arrived) = computer.receive(body)? {
                return Ok(Moved {
                    name: computer.name.clone(),
                    place: format!("far/{}/{}", computer.id, arrived.thread),
                });
            }
        }
        fail(format!(
            "{} cannot get the commits this branch builds on. Push the branch first",
            computer.name
        ))
    }

    /// Continue a thread on a linked computer. The one here stays, to read.
    pub fn move_out(self: &Arc<Self>, trip: &Trip) -> Result<Went, Error> {
        let record = self.may_move(&trip.thread)?;
        let computer = self.computer(&trip.computer)?;
        if computer.level == Level::Read {
            return fail(format!("The link to {} is only for reading", computer.name));
        }
        let code = match Self::whither(&record, &computer, trip.adding)? {
            Cargo::Missing(address) => return Ok(Went::Missing(address)),
            Cargo::Folder => None,
            Cargo::Code(code) => Some(code),
        };
        self.rest(&trip.thread)?;
        let on_the_way = Moved {
            name: computer.name.clone(),
            place: format!("computer/{}", computer.id),
        };
        self.edit(&trip.thread, |r| (r.thread.moved, r.going) = (Some(on_the_way), None))?;
        let done = self.carry(&record, trip, (&computer, code));
        let moved = done.as_ref().ok().cloned();
        self.edit(&trip.thread, |r| {
            r.thread.settled |= moved.is_some();
            r.thread.unread &= moved.is_none();
            r.thread.moved = moved;
        })?;
        done.map(Went::There)
    }

    /// Move the threads whose agents are done and that were to move then.
    pub fn mind_moves(self: &Arc<Self>) {
        let due: Vec<Trip> = {
            let world = self.world();
            let records = world.threads.values().map(|l| &l.record);
            let ready = records.filter(|r| !r.thread.status.busy());
            ready.filter_map(|r| r.going.clone()).collect()
        };
        for trip in due {
            let why = match self.move_out(&trip) {
                Ok(Went::There(_)) => continue,
                Ok(Went::Missing(_)) => "It does not have this project. Move the thread from its menu to add it".into(),
                Err(e) => e.0,
            };
            self.edit(&trip.thread, |r| r.going = None).ok();
            let text = format!("This thread did not move. {why}");
            self.world()
                .say(&trip.thread, &|e| self.emit(e), Body::Note { text })
                .ok();
        }
    }
}

impl Computer {
    fn receive(&self, body: Vec<u8>) -> Result<Option<Arrived>, Error> {
        let sent = client(SLOW)?.post(format!("{}/outside/bring", self.url));
        let sent = sent.bearer_auth(&self.token).header(MOST, self.level.id()).body(body);
        let answer = sent.send().map_err(|e| {
            let name = &self.name;
            Error(if e.is_connect() {
                format!("{name} does not answer")
            } else {
                format!("{name} did not say whether the thread arrived. Look there before you go on here")
            })
        })?;
        let status = answer.status();
        let text = answer.text().unwrap_or_default();
        match status {
            StatusCode::OK => Ok(Some(serde_json::from_str(&text)?)),
            StatusCode::CONFLICT => Ok(None),
            StatusCode::UNAUTHORIZED => fail(format!(
                "{} does not know this computer any more. Link it again",
                self.name
            )),
            StatusCode::UNPROCESSABLE_ENTITY => fail(format!("{}: {text}", self.name)),
            _ => fail(format!("{} has an older shed-ui. Update it first", self.name)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_conversation_goes_with_its_latest_messages() {
        let item = |id| Item {
            id,
            at: 0,
            body: Body::Note {
                text: "x".repeat(WORDS / 3),
            },
        };
        let kept: Vec<u64> = recent((1..=5).map(item).collect()).iter().map(|i| i.id).collect();
        assert_eq!(kept, [4, 5]);
    }
}
