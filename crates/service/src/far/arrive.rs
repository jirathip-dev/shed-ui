use std::path::Path as Folder;
use std::sync::{Arc, PoisonError};

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use shed_ui_core::shelf::group_name;
use shed_ui_core::{Access, Body, Event, Item, Project, Reply, Status, Thread, fmt};
use shed_ui_forge::parcel::{self, Berth};

use super::after::{fresh, receipt};
use super::repository;
use super::send::{Arrived, Code, Load};
use crate::db::{Carry, Held, Record};
use crate::hub::{Hub, Live, Seat};
use crate::outside::{Level, Outsider};
use crate::{Error, crew, fail, ground, moment, now};

/// The most that a linked computer sends at once.
pub const LARGEST: usize = 90 << 20;

enum Why {
    Lacks,
    Wrong(Error),
}

impl Why {
    fn beside(self, at: &str) -> Self {
        match self {
            Self::Wrong(why) => Self::Wrong(Error(format!("{}. What arrived stays there at {at}", why.0))),
            Self::Lacks => self,
        }
    }
}

impl<E: Into<Error>> From<E> for Why {
    fn from(e: E) -> Self {
        Self::Wrong(e.into())
    }
}

fn parted(bytes: &[u8]) -> Result<(Load, &[u8]), Error> {
    let end = bytes.iter().position(|b| *b == b'\n').unwrap_or(bytes.len());
    let (head, rest) = bytes.split_at(end);
    let load: Load = serde_json::from_slice(head)?;
    if load.key.is_empty() || !load.key.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return fail("That is no thread");
    }
    Ok((load, rest.get(1..).unwrap_or_default()))
}

fn split(bytes: &[u8], at: usize) -> Result<(&[u8], &[u8]), Error> {
    bytes
        .split_at_checked(at)
        .ok_or_else(|| Error("The thread did not arrive whole".into()))
}

/// The linked computer that asks, when it may do more than read, and what it sent.
pub async fn given(hub: &Arc<Hub>, request: Request, most: usize) -> Result<(Outsider, Bytes), Response> {
    let (who, bytes) = asked(hub, request, most).await?;
    if who.level > Level::Read {
        return Ok((who, bytes));
    }
    Err(StatusCode::UNAUTHORIZED.into_response())
}

/// The linked computer that asks, whatever it may do, and what it sent.
pub async fn asked(hub: &Arc<Hub>, request: Request, most: usize) -> Result<(Outsider, Bytes), Response> {
    let (parts, body) = request.into_parts();
    let own = Arc::clone(hub);
    let who = tokio::task::spawn_blocking(move || own.outsider(&parts.headers)).await;
    let Some(who) = who.ok().flatten().filter(|o| o.computer.is_some()) else {
        return Err(StatusCode::UNAUTHORIZED.into_response());
    };
    match axum::body::to_bytes(body, most).await {
        Ok(bytes) => Ok((who, bytes)),
        Err(_) => Err((StatusCode::UNPROCESSABLE_ENTITY, "That is too large").into_response()),
    }
}

/// Keep a file for a thread that a linked computer starts next.
pub async fn take_file(State(hub): State<Arc<Hub>>, Path(name): Path<String>, request: Request) -> Response {
    let bytes = match given(&hub, request, LARGEST).await {
        Ok((_, bytes)) => bytes,
        Err(no) => return no,
    };
    match tokio::task::spawn_blocking(move || hub.keep_upload(&name, &bytes)).await {
        Ok(Ok(upload)) => upload.into_response(),
        Ok(Err(e)) => (StatusCode::UNPROCESSABLE_ENTITY, e.0).into_response(),
        Err(_) => (StatusCode::UNPROCESSABLE_ENTITY, "That did not work").into_response(),
    }
}

/// Take in a thread that continues here.
pub async fn bring(State(hub): State<Arc<Hub>>, request: Request) -> Response {
    let (who, bytes) = match given(&hub, request, LARGEST).await {
        Ok(given) => given,
        Err(no) => return no,
    };
    let done = tokio::task::spawn_blocking(move || hub.land(&who, &bytes)).await;
    match done {
        Ok(Ok(thread)) => Json(Arrived { thread }).into_response(),
        Ok(Err(Why::Lacks)) => StatusCode::CONFLICT.into_response(),
        Ok(Err(Why::Wrong(e))) => (StatusCode::UNPROCESSABLE_ENTITY, e.0).into_response(),
        Err(_) => (StatusCode::UNPROCESSABLE_ENTITY, "That did not work").into_response(),
    }
}

impl Hub {
    fn home_of(&self, who: &Outsider, code: &Code) -> Result<Project, Error> {
        if let Some(id) = &code.project {
            return self.world().project(id).cloned();
        }
        let address = code.address.as_deref().unwrap_or_default();
        if who.level < Level::Full && self.project_of(address).is_none() {
            return fail("This link may not add projects. Add the project there first");
        }
        self.project_from(address)
    }

    fn project_of(&self, address: &str) -> Option<Project> {
        let wanted = shed_ui_forge::place(address).to_lowercase();
        let mut known = self.world().projects.clone().into_iter();
        known.find(|p| repository(Folder::new(&p.path)).as_ref() == Some(&wanted))
    }

    /// The project of a repository, cloned beside the others when it is missing.
    pub fn project_from(&self, address: &str) -> Result<Project, Error> {
        if let Some(project) = self.project_of(address) {
            return Ok(project);
        }
        let near = self.world().projects.iter().rfind(|p| !p.archived).cloned();
        let near = near.and_then(|p| Some(Folder::new(&p.path).parent()?.to_owned()));
        let parent = near.unwrap_or_else(|| crate::calls::expand("~/Projects"));
        let at = shed_ui_forge::git::clone(address, &parent)?;
        match self.add_project(&at)? {
            Reply::Project { project } => Ok(*project),
            _ => fail("The project was not added"),
        }
    }

    fn unpack(&self, who: &Outsider, load: &mut Load, rest: &[u8]) -> Result<Vec<Item>, Error> {
        let mut rest = rest;
        let mut names = Vec::new();
        for (name, size) in &load.files {
            let (bytes, left) = split(rest, *size)?;
            rest = left;
            names.push((name.clone(), self.keep_upload(fmt::upload_name(name), bytes)?));
        }
        let mut items = std::mem::take(&mut load.items);
        items.retain(|i| !matches!(i.body, Body::Applet(_)));
        for item in &mut items {
            if let Body::User { files, .. } = &mut item.body {
                let new = |f: &String| names.iter().find(|(old, _)| old == f).map(|(_, new)| new.clone());
                *files = files.iter().filter_map(new).collect();
            }
        }
        let id = items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        let text = format!("Continued here from {}", who.name);
        items.push(Item {
            id,
            at: now(),
            body: Body::Note { text },
        });
        Ok(items)
    }

    fn guest_thread(&self, who: &Outsider, load: &Load) -> Result<Thread, Error> {
        let world = self.world();
        let agent = world.agents.iter().find(|a| a.id == load.agent && a.installed);
        let Some(agent) = agent else {
            return fail(format!(
                "{} is not installed on {}",
                fmt::agent_name(&load.agent),
                self.config.called()
            ));
        };
        let known = |m: &String| agent.models.iter().any(|k| k.id == *m);
        let model = load.model.clone().filter(known);
        let full = who.level == Level::Full;
        Ok(Thread {
            id: crate::auth::new_id()?,
            title: load.title.chars().filter(|c| !c.is_control()).take(200).collect(),
            agent: load.agent.clone(),
            agents: crew::from_afar(&load.agents, &load.items),
            effort: load.effort.clone().filter(|_| model.is_some()),
            model,
            access: if full { load.access } else { Access::Ask },
            worktree: load.code.is_some(),
            status: Status::Starting,
            created: now(),
            updated: now(),
            working_since: None,
            rank: Some(moment()),
            ..Thread::default()
        })
    }

    fn settle_in(
        &self,
        thread: &mut Thread,
        repo: &Folder,
        (load, code, project): (&Load, &Code, &Project),
    ) -> Result<Vec<String>, Error> {
        let at = thread.cwd.clone();
        let berth = match &code.branch {
            Some(name) => (parcel::berth(repo, name, &code.head)?, name),
            None => (Berth::Taken, &load.title),
        };
        let mut notes = Vec::new();
        match berth {
            (Berth::There, name) => {
                thread.branch = Some(name.clone());
                let missing = shed_ui_forge::extent::put_back(repo, Folder::new(&at), name, &project.extent())?;
                notes.extend(missing.map(|why| format!("The submodules are not there: {why}")));
            }
            (kind, name) => {
                if kind == Berth::New {
                    thread.branch = Some(name.clone());
                } else if code.branch.is_some() {
                    let own = thread.branch.clone().unwrap_or_default();
                    notes.push(format!("The branch {name} is in use here, so this goes on on {own}"));
                }
                self.give_worktree(thread, project, Some(&code.head), None)?;
            }
        }
        self.world().keep(&thread.id, |r| r.unmade = false)?;
        parcel::fill(Folder::new(&at), &load.key)?;
        let more = parcel::keep_more(repo, &load.key, &code.more);
        if !more.is_empty() {
            notes.push(format!("Work of its agents came along as {}", more.join(", ")));
        }
        Ok(notes)
    }

    fn insert(&self, record: Record, items: &[Item]) -> Result<u64, Error> {
        let id = record.thread.id.clone();
        let mut world = self.world();
        world.db.save(&record, items)?;
        let live = Live {
            record,
            ..Live::default()
        };
        let turn = live.turn;
        world.threads.insert(id, live);
        Ok(turn)
    }

    fn land(self: &Arc<Self>, who: &Outsider, bytes: &[u8]) -> Result<String, Why> {
        let (load, rest) = parted(bytes)?;
        let name = load.id.as_ref().filter(|id| id.len() <= 64).map(|id| receipt(who, id));
        let Some(name) = name else {
            return self.bring_in(who, load, rest, None);
        };
        let _alone = self.doing.alone(&name);
        if let Some(there) = self.received(&name)? {
            return Ok(there);
        }
        if !fresh(&name) {
            return Err(Why::Wrong(Error(
                "This move is too old to arrive. Start it again".into(),
            )));
        }
        if self.gave_up(&name)? {
            return Err(Why::Wrong(Error("This move was given up before it arrived".into())));
        }
        self.bring_in(who, load, rest, Some(name))
    }

    fn bring_in(
        self: &Arc<Self>,
        who: &Outsider,
        mut load: Load,
        rest: &[u8],
        name: Option<String>,
    ) -> Result<String, Why> {
        let (bundle, rest) = split(rest, load.bundle)?;
        let mut thread = self.guest_thread(who, &load)?;
        let project = load.code.as_ref().map(|c| self.home_of(who, c)).transpose()?;
        thread.project = project.as_ref().map(|p| p.id.clone());
        let repo = self.seat(&mut thread, project.as_ref(), &Seat::New)?;
        let store = self.config.data.join("moving").join(&thread.id);
        std::fs::create_dir_all(&store)?;
        let file = store.join("bundle");
        std::fs::write(&file, bundle)?;
        let items = self.unpack(who, &mut load, rest)?;
        let record = Record {
            terminal: format!("ui-{}", thread.id),
            repo: repo.clone(),
            by: who.computer.clone(),
            ground: ground::from_afar(&load.repos),
            carry: Some(Carry::Talk),
            landing: Some(who.name.clone()),
            unready: thread.worktree,
            unmade: thread.worktree,
            thread: thread.clone(),
            ..Record::default()
        };
        let turn = self.insert(record, &items)?;
        let made = self.placed(&mut thread, (&load, project.as_ref()), (&store, &file));
        std::fs::remove_dir_all(&store).ok();
        if let (Some(repo), true) = (&repo, load.code.is_some()) {
            parcel::tidy(Folder::new(repo), &load.key);
        }
        let group = load.group.as_deref().and_then(group_name);
        let right = load.right.min_of(who.right());
        let next = Held::after_move(load.next, right);
        let made = made.and_then(|notes| {
            if group.is_some() {
                self.group_up(std::slice::from_ref(&thread.id), group.as_deref())?;
            }
            Ok(self.landed(&thread, notes, (name, next))?)
        });
        if let Err(why) = made {
            let left = repo.is_some_and(|repo| self.leaves(&thread, Folder::new(&repo)));
            self.delete_thread(&thread.id, false).ok();
            return Err(if left { why.beside(&thread.cwd) } else { why });
        }
        self.emit(Event::Resync);
        let (hub, id) = (Arc::clone(self), thread.id);
        let own = id.clone();
        std::thread::spawn(move || hub.wake_up(&own, turn));
        Ok(id)
    }

    fn leaves(&self, thread: &Thread, repo: &Folder) -> bool {
        let at = Folder::new(&thread.cwd);
        let own = self.world().live(&thread.id).is_ok_and(|l| !l.record.unmade);
        at.exists() && !(own && shed_ui_forge::git::remove_worktree(repo, at).is_ok())
    }

    fn landed(
        &self,
        thread: &Thread,
        notes: Vec<String>,
        (name, next): (Option<String>, Option<Held>),
    ) -> Result<(), Error> {
        for text in notes {
            self.world().say(&thread.id, &|e| self.emit(e), Body::Note { text })?;
        }
        let change = |r: &mut Record| {
            r.thread.branch.clone_from(&thread.branch);
            r.landing = None;
            r.took.extend(name.clone());
            r.held.extend(next);
        };
        match &name {
            Some(name) => self.edit_with_receipt(&thread.id, name, change),
            None => self.edit(&thread.id, change).map(drop),
        }
    }

    fn placed(
        &self,
        thread: &mut Thread,
        (load, project): (&Load, Option<&Project>),
        (store, file): (&Folder, &Folder),
    ) -> Result<Vec<String>, Why> {
        let (Some(code), Some(project)) = (&load.code, project) else {
            parcel::open_folder(Folder::new(&thread.cwd), &load.key, &store.join("git"), file)?;
            return Ok(Vec::new());
        };
        let repo = Folder::new(&project.path);
        if !parcel::open(repo, &load.key, file)? {
            return Err(Why::Lacks);
        }
        Ok(self.settle_in(thread, repo, (load, code, project))?)
    }

    fn wake_up(self: &Arc<Self>, id: &str, turn: u64) {
        let Ok(launching) = self.world().live(id).map(|l| Arc::clone(&l.launching)) else {
            return;
        };
        let alone = launching.lock().unwrap_or_else(PoisonError::into_inner);
        let done = self.ready(id);
        drop(alone);
        let mut world = self.world();
        if world.live(id).map_or(true, |l| l.turn != turn) {
            return;
        }
        let up = done.and_then(|()| {
            let awaits = !world.live(id)?.flying.is_empty();
            world.edit(id, &|e| self.emit(e), |r| {
                (r.thread.unread, r.due) = (true, r.is_free());
                r.ends(Status::Idle, awaits);
            })
        });
        drop(world);
        let sent = up.and_then(|_| self.send_due(id));
        if let Err(e) = sent {
            self.failed(id, turn, &e);
        }
    }
}
