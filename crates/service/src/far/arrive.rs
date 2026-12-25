use std::path::Path as Folder;
use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use shed_ui_core::{Access, Body, Event, Item, Project, Reply, Status, Thread, fmt};
use shed_ui_forge::parcel::{self, Berth};

use super::repository;
use super::send::{Arrived, Code, Load};
use crate::calls::told;
use crate::config::host;
use crate::db::Record;
use crate::hub::{Hub, Live, Seat};
use crate::outside::{Level, Outsider};
use crate::{Error, fail, moment, now};

const LARGEST: usize = 90 << 20;

enum Why {
    Lacks,
    Wrong(Error),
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
pub async fn given(hub: &Arc<Hub>, request: Request) -> Result<(Outsider, Bytes), Response> {
    let (parts, body) = request.into_parts();
    let own = Arc::clone(hub);
    let who = tokio::task::spawn_blocking(move || own.outsider(&parts.headers)).await;
    let who = who
        .ok()
        .flatten()
        .filter(|o| o.computer.is_some() && o.level > Level::Read);
    let Some(who) = who else {
        return Err(StatusCode::UNAUTHORIZED.into_response());
    };
    match axum::body::to_bytes(body, LARGEST).await {
        Ok(bytes) => Ok((who, bytes)),
        Err(_) => Err((StatusCode::UNPROCESSABLE_ENTITY, "That is too large").into_response()),
    }
}

/// Keep a file for a thread that a linked computer starts next.
pub async fn take_file(State(hub): State<Arc<Hub>>, Path(name): Path<String>, request: Request) -> Response {
    let bytes = match given(&hub, request).await {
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
    let (who, bytes) = match given(&hub, request).await {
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
        items.retain(|i| !matches!(i.body, Body::Applet(_) | Body::Board(_)));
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
                host()
            ));
        };
        let known = |m: &String| agent.models.iter().any(|k| k.id == *m);
        let model = load.model.clone().filter(known);
        let full = who.level == Level::Full;
        Ok(Thread {
            id: crate::auth::new_id()?,
            title: load.title.chars().filter(|c| !c.is_control()).take(200).collect(),
            agent: load.agent.clone(),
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
                shed_ui_forge::extent::put_back(repo, Folder::new(&at), name, &project.extent())?;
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
        parcel::fill(Folder::new(&at), &load.key)?;
        let more = parcel::keep_more(repo, &load.key, &code.more);
        if !more.is_empty() {
            notes.push(format!("Work of its agents came along as {}", more.join(", ")));
        }
        Ok(notes)
    }

    fn insert(&self, record: Record, items: &[Item]) -> Result<(), Error> {
        let id = record.thread.id.clone();
        let mut world = self.world();
        world.db.save(&record, items)?;
        let live = Live {
            record,
            ..Live::default()
        };
        world.threads.insert(id, live);
        Ok(())
    }

    fn land(self: &Arc<Self>, who: &Outsider, bytes: &[u8]) -> Result<String, Why> {
        let (mut load, rest) = parted(bytes)?;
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
            carry: told(&items),
            thread: thread.clone(),
            ..Record::default()
        };
        self.insert(record, &items)?;
        let made = self.placed(&mut thread, (&load, project.as_ref()), (&store, &file));
        std::fs::remove_dir_all(&store).ok();
        if let (Some(repo), true) = (&repo, load.code.is_some()) {
            parcel::tidy(Folder::new(repo), &load.key);
        }
        let notes = match made {
            Ok(notes) => notes,
            Err(why) => {
                if let Some(repo) = &repo {
                    shed_ui_forge::git::drop_worktree(Folder::new(repo), Folder::new(&thread.cwd)).ok();
                }
                self.delete_thread(&thread.id, false).ok();
                return Err(why);
            }
        };
        for text in notes {
            self.world().say(&thread.id, &|e| self.emit(e), Body::Note { text })?;
        }
        self.edit(&thread.id, |r| r.thread.branch.clone_from(&thread.branch))?;
        self.emit(Event::Resync);
        let (hub, id) = (Arc::clone(self), thread.id.clone());
        std::thread::spawn(move || hub.wake_up(&thread, load.next.as_deref()));
        Ok(id)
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

    fn wake_up(self: &Arc<Self>, thread: &Thread, next: Option<&str>) {
        let id = &thread.id;
        if thread.worktree
            && let Err(e) = self.prepared(thread)
        {
            self.failed(id, &e);
            return;
        }
        self.edit(id, |r| (r.thread.status, r.thread.unread) = (Status::Idle, true))
            .ok();
        if let Some(next) = next
            && let Err(e) = self.send(id, next, Vec::new())
        {
            self.failed(id, &e);
        }
    }
}
