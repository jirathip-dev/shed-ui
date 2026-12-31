use std::path::{Path, PathBuf};
use std::sync::Arc;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use shed_ui_core::{Access, Body, Hand, Item, Moved, Thread};
use shed_ui_forge::{git, parcel};

use super::after::{Said, moving, new_way, unknown};
use super::{Computer, SLOW, Way, client, repository};
use crate::db::{Held, Record, Right};
use crate::hub::{Hub, World};
use crate::outside::{Level, MOST};
use crate::repos::{Kind, inner};
use crate::{Error, fail, now};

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
    /// The name of this move; none from an older shed-ui.
    #[serde(default)]
    pub id: Option<String>,
    pub title: String,
    pub agent: String,
    /// The agents it had; none from an older shed-ui.
    #[serde(default)]
    pub agents: Vec<Hand>,
    /// The names of the repositories it worked in, the latest first.
    #[serde(default)]
    pub repos: Vec<String>,
    /// Its group; none from an older shed-ui too.
    #[serde(default)]
    pub group: Option<String>,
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
    /// What its agent might do when it wrote that. None from an older shed-ui, so it had to ask first.
    #[serde(default)]
    pub right: Right,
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
    Unsure(String),
}

enum Lost {
    Not(Error),
    Unsure,
}

impl<E: Into<Error>> From<E> for Lost {
    fn from(e: E) -> Self {
        Self::Not(e.into())
    }
}

/// How to move a thread.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trip {
    pub thread: String,
    pub computer: String,
    /// Clone the project there when it is missing.
    pub adding: bool,
    pub next: Option<String>,
    /// What its agent might do when it wrote that.
    #[serde(default)]
    pub right: Right,
}

impl Load {
    fn asks(&self) -> bool {
        self.next.is_some() && self.right == Right::Asks
    }
}

fn stays(why: &str) -> String {
    format!("This thread did not move. {why}")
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

const LATER: &str = "It is not known yet what becomes of a stop, or its agent has news to hear";

fn goes_itself(world: &World, id: &str) -> Result<(), Error> {
    let Some(live) = world.threads.get(id) else {
        return fail("That thread is gone");
    };
    if live.held_back() || live.record.thread.active() || live.record.goes_on().is_some() {
        return fail(LATER);
    }
    if live.record.parked {
        return fail("You stopped its agent. Move it from its menu when you want that");
    }
    if !live.record.words.is_empty() || world.owes_news(id) || world.next_kept(id).is_some() {
        return fail(LATER);
    }
    Ok(())
}

impl Hub {
    fn may_move(&self, id: &str) -> Result<Record, Error> {
        let record = self.world().live(id)?.record.clone();
        let thread = &record.thread;
        let why = if thread.moved.is_some() {
            "This thread has moved already"
        } else if thread.active() {
            "Stop the agent first, or wait until it is done"
        } else if thread.task {
            "This thread works for another one. Move that one"
        } else if !record.held.is_empty() {
            "Messages still wait here. Send or remove them first"
        } else if self.tasks(id).iter().any(Thread::active) {
            "Agents still work for this thread. Wait for them, or stop them"
        } else {
            let world = self.world();
            world.off_cloud(id)?;
            return world.held_by_helpers(id).map(|()| record);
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
        let _still = crate::files::still();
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

    fn carry(
        &self,
        record: &Record,
        trip: &Trip,
        way: &Way,
        (to, code): (&Computer, Option<Code>),
    ) -> Result<Moved, Lost> {
        let thread = &record.thread;
        let (mut items, untold) = {
            let mut world = self.world();
            (world.fold(&thread.id)?.items.clone(), world.not_told(&thread.id))
        };
        let on = self.config.called();
        let untold = (!untold.is_empty()).then(|| {
            let lines = untold.join("\n- ");
            format!("Before the move this was not told of the agents that work for this thread on {on}:\n\n- {lines}")
        });
        items.extend(untold.as_ref().map(|text| Item {
            id: items.last().map_or(1, |i| i.id + 1),
            at: now(),
            body: Body::Note { text: text.clone() },
        }));
        let items = recent(items.into_iter().map(crate::gone::as_text).collect());
        let files = self.attached(&items);
        let mut load = Load {
            key: thread.id.clone(),
            id: Some(way.id.clone()),
            title: thread.title.clone(),
            agent: thread.agent.clone(),
            agents: thread.crew(),
            repos: record.ground.iter().map(|w| w.name.clone()).collect(),
            group: thread.group.clone(),
            model: thread.model.clone(),
            effort: thread.effort.clone(),
            access: thread.access,
            items,
            code,
            bundle: 0,
            files: files.iter().map(|(n, b)| (n.clone(), b.len())).collect(),
            next: trip.next.as_ref().map(|next| match &untold {
                Some(untold) => format!("{next}\n\n{untold}"),
                None => next.clone(),
            }),
            right: way.right,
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
            if let Some(arrived) = to.receive(body, load.asks())? {
                return Ok(to.has(&arrived.thread));
            }
        }
        let why = "cannot get the commits this branch builds on. Push the branch first";
        Err(Lost::Not(Error(format!("{} {why}", to.name))))
    }

    /// Continue a thread on a linked computer. The one here stays, to read.
    pub fn move_out(self: &Arc<Self>, trip: &Trip) -> Result<Went, Error> {
        self.depart(trip, false)
    }

    fn depart(self: &Arc<Self>, trip: &Trip, waited: bool) -> Result<Went, Error> {
        let _alone = self.doing.alone(&moving(&trip.thread));
        if waited {
            goes_itself(&self.world(), &trip.thread)?;
        }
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
        let way = Way {
            id: new_way()?,
            computer: computer.id.clone(),
            asked: 0,
            next: trip.next.clone(),
            right: trip.right,
        };
        let record = self.claim(trip, &way, &computer, waited)?;
        let link = if computer.level < Level::Full {
            Right::Asks
        } else {
            Right::Full
        };
        let way = Way {
            right: way.right.min_of(record.sends_as()).min_of(link),
            ..way
        };
        let id = &trip.thread;
        let lost = match self.carry(&record, trip, &way, (&computer, code)) {
            Ok(moved) => return Ok(self.reached(id, &way, &computer, moved)),
            Err(lost) => lost,
        };
        let why = match lost {
            Lost::Not(why) => why,
            Lost::Unsure => match computer.ask_after(&way.id) {
                Ok(Said::There(thread)) => return Ok(self.reached(id, &way, &computer, computer.has(&thread))),
                Ok(Said::Never) => Error(format!("The thread did not arrive on {}. Try again", computer.name)),
                Ok(Said::Unknown) => {
                    let text = unknown(&computer.name);
                    self.ask_later(id, &way.id, u64::MAX, waited.then(|| text.clone()))?;
                    return Ok(Went::Unsure(text));
                }
                Err(_) => {
                    let text = computer.silent();
                    self.ask_later(id, &way.id, 0, waited.then(|| text.clone()))?;
                    return Ok(Went::Unsure(text));
                }
            },
        };
        self.settle_move(id, &way.id, None, waited.then(|| stays(&why.0)))?;
        Err(why)
    }

    fn reached(&self, id: &str, way: &Way, computer: &Computer, moved: Moved) -> Went {
        match self.settle_move(id, &way.id, Some(moved.clone()), None) {
            Ok(_) => Went::There(moved),
            Err(_) => Went::Unsure(computer.silent()),
        }
    }

    fn claim(&self, trip: &Trip, way: &Way, computer: &Computer, waited: bool) -> Result<Record, Error> {
        let mut world = self.world();
        if waited {
            goes_itself(&world, &trip.thread)?;
        }
        let live = world.live(&trip.thread)?;
        let record = live.record.clone();
        if record.thread.active() || !record.held.is_empty() {
            return fail("A message came in meanwhile, so the thread stays here");
        }
        world.held_by_helpers(&trip.thread)?;
        if world.next_kept(&trip.thread).is_some() {
            return fail("A change of this thread still has to be made. Try again");
        }
        if waited && record.going.as_ref() != Some(trip) {
            return fail("It was to stay here after all");
        }
        let on_the_way = Moved {
            name: computer.name.clone(),
            place: format!("computer/{}", computer.id),
        };
        world.edit(&trip.thread, &|e| self.emit(e), |r| {
            (r.thread.moved, r.going, r.way) = (Some(on_the_way), None, Some(way.clone()));
        })?;
        Ok(record)
    }

    /// Move the threads whose agents are done and that were to move then.
    pub fn mind_moves(self: &Arc<Self>) {
        self.follow_moves(now());
        let due: Vec<Trip> = {
            let world = self.world();
            let ready = world.threads.values().filter(|l| !l.record.thread.active());
            let ready = ready.filter(|l| !l.held_back());
            ready.filter_map(|l| l.record.going.clone()).collect()
        };
        for trip in due {
            let text = match self.depart(&trip, true) {
                Ok(Went::There(_)) => continue,
                Ok(Went::Unsure(why)) => why,
                Ok(Went::Missing(_)) => stays("It does not have this project. Move the thread from its menu to add it"),
                Err(e) if e.0 == LATER => continue,
                Err(e) => stays(&e.0),
            };
            let mut world = self.world();
            if !world
                .live(&trip.thread)
                .is_ok_and(|l| l.record.going.as_ref() == Some(&trip))
            {
                continue;
            }
            let emit = |e| self.emit(e);
            let stay = |r: &mut Record| {
                r.going = None;
                r.stay_with(Held::after_move(trip.next.clone(), trip.right));
            };
            if world.edit(&trip.thread, &emit, stay).is_ok()
                && let Ok(live) = world.live(&trip.thread)
            {
                emit(live.waits(&trip.thread));
            }
            world.say(&trip.thread, &emit, Body::Note { text }).ok();
        }
    }
}

impl Computer {
    fn receive(&self, body: Vec<u8>, asks: bool) -> Result<Option<Arrived>, Lost> {
        let door = if asks { "bring/asking" } else { "bring" };
        let sent = client(SLOW)?.post(format!("{}/outside/{door}", self.url));
        let sent = sent.bearer_auth(&self.token).header(MOST, self.level.id()).body(body);
        let name = &self.name;
        let answer = sent.send().map_err(|e| {
            if e.is_connect() {
                Lost::Not(Error(format!("{name} does not answer")))
            } else {
                Lost::Unsure
            }
        })?;
        let status = answer.status();
        let text = answer.text();
        let why = match status {
            StatusCode::OK => {
                let arrived = text.ok().and_then(|t| serde_json::from_str(&t).ok());
                return arrived.map(Some).ok_or(Lost::Unsure);
            }
            StatusCode::CONFLICT => return Ok(None),
            StatusCode::UNAUTHORIZED => format!("{name} does not know this computer any more. Link it again"),
            StatusCode::UNPROCESSABLE_ENTITY => format!("{name}: {}", text.unwrap_or_default()),
            other if other.is_server_error() => return Err(Lost::Unsure),
            _ => format!("{name} has an older shed-ui. Update it first"),
        };
        Err(Lost::Not(Error(why)))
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
