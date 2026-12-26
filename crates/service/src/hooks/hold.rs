use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use serde::{Deserialize, Serialize};
use shed_ui_core::{applet, sketch};

use super::No;
use super::fill::Call;
use crate::auth::hash;
use crate::hub::Hub;
use crate::outside::{Level, Outsider};
use crate::{Error, fail, now};

const PLACE: &str = "held";
const A_DAY: u64 = 86_400;
const MOST: usize = 1_000;
const ROOM: u64 = 64 << 20;
const AT_ONCE: usize = 50;
const LOAD: usize = 4 << 20;
const LONGEST: u64 = 10;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Shelf {
    key: String,
    next: u64,
}

/// A call that waits for the computer it is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    #[serde(default)]
    pub id: String,
    pub at: u64,
    pub key: String,
    headers: BTreeMap<String, String>,
    query: BTreeMap<String, String>,
    body: String,
}

/// What a computer asks the one that holds its calls.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Fetch {
    /// The calls it has dealt with.
    pub done: Vec<String>,
    /// How many seconds to wait for a call when there is none.
    pub wait: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Fetched {
    /// The secret part of the address.
    pub key: String,
    pub calls: Vec<Held>,
}

impl Held {
    fn new(key: &str, call: &Call) -> Self {
        Self {
            id: String::new(),
            at: now(),
            key: key.to_owned(),
            headers: call.headers.clone(),
            query: call.query.clone(),
            body: sketch::fold(&call.body),
        }
    }

    /// The call as it came.
    pub fn call(self) -> Call {
        Call {
            headers: self.headers,
            query: self.query,
            body: applet::unfold(&self.body).unwrap_or_default(),
            held: Some(self.at),
        }
    }
}

fn since(name: &str) -> Option<u64> {
    name.split('-').nth(1)?.parse().ok()
}

impl Hub {
    fn held_folder(&self, owner: &str) -> PathBuf {
        self.config.data.join(PLACE).join(hash(owner))
    }

    fn with_shelves<T>(&self, change: impl FnOnce(&mut BTreeMap<String, Shelf>) -> T) -> Result<T, Error> {
        let world = self.world();
        let mut all = world.db.get(PLACE)?.unwrap_or_default();
        let out = change(&mut all);
        world.db.set(PLACE, &all)?;
        Ok(out)
    }

    /// The calls held for a computer, the oldest first.
    pub fn held_for(&self, owner: &str) -> Vec<String> {
        let files = std::fs::read_dir(self.held_folder(owner))
            .into_iter()
            .flatten()
            .flatten();
        let names = files.filter_map(|f| f.file_name().into_string().ok());
        let mut all: Vec<String> = names.filter(|n| since(n).is_some()).collect();
        all.sort();
        all
    }

    /// Take a call for a computer that may be off.
    pub fn hold_call(&self, place: &str, key: &str, call: &Call) -> Result<(), No> {
        let known: BTreeMap<String, Shelf> = self.world().db.get(PLACE)?.unwrap_or_default();
        let found = known.into_iter().find(|(_, s)| hash(&s.key) == hash(place));
        let mut linked = self.outsiders().into_iter().filter(|o| o.level > Level::Read);
        let owner = found
            .map(|(owner, _)| owner)
            .filter(|owner| linked.any(|o| o.computer.as_ref() == Some(owner)))
            .ok_or(No::Unknown)?;
        if self.with_hook_log(&format!("{PLACE}/{owner}"), |log| log.often(now()))? {
            return Err(No::Often);
        }
        let folder = self.held_folder(&owner);
        let names = self.held_for(&owner);
        let sizes = names.iter().filter_map(|n| folder.join(n).metadata().ok());
        if names.len() >= MOST || sizes.map(|m| m.len()).sum::<u64>() >= ROOM {
            return Err(No::Often);
        }
        let place = self.with_shelves(|all| {
            let own = all.get_mut(&owner)?;
            own.next += 1;
            Some(own.next)
        })?;
        let place = place.ok_or(No::Unknown)?;
        let held = Held::new(key, call);
        let name = format!("{place:012}-{}-{}", held.at, crate::auth::new_id()?);
        let text = serde_json::to_vec(&held).map_err(Error::from)?;
        std::fs::create_dir_all(&folder).map_err(Error::from)?;
        let part = folder.join(format!(".{name}"));
        std::fs::write(&part, text).map_err(Error::from)?;
        std::fs::rename(&part, folder.join(&name)).map_err(Error::from)?;
        Ok(())
    }

    fn hand_out(&self, owner: &str, asked: &Fetch) -> Result<Fetched, Error> {
        let folder = self.held_folder(owner);
        for name in self.held_for(owner).iter().filter(|n| asked.done.contains(n)) {
            std::fs::remove_file(folder.join(name))?;
        }
        let fresh = crate::auth::new_token()?;
        let key = self.with_shelves(|all| {
            let new = || Shelf { key: fresh, next: 0 };
            all.entry(owner.to_owned()).or_insert_with(new).key.clone()
        })?;
        for _ in 0..asked.wait.min(LONGEST) {
            if !self.held_for(owner).is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        let mut calls = Vec::new();
        let mut size = 0;
        for name in self.held_for(owner).into_iter().take(AT_ONCE) {
            let Ok(text) = std::fs::read(folder.join(&name)) else {
                continue;
            };
            size += text.len();
            if size > LOAD && !calls.is_empty() {
                break;
            }
            match serde_json::from_slice::<Held>(&text) {
                Ok(held) => calls.push(Held { id: name, ..held }),
                Err(_) => std::fs::remove_file(folder.join(&name))?,
            }
        }
        Ok(Fetched { key, calls })
    }

    fn drop_shelf(&self, owner: &str) -> Result<(), Error> {
        self.with_shelves(|all| all.remove(owner))?;
        self.forget_hook(&format!("{PLACE}/{owner}"))?;
        let folder = self.held_folder(owner);
        if folder.exists() {
            std::fs::remove_dir_all(folder)?;
        }
        Ok(())
    }

    /// Drop the calls nobody fetched for a day, and what is held for computers that are no longer linked.
    pub fn air_held(&self, now: u64) {
        let known: BTreeMap<String, Shelf> = self.world().db.get(PLACE).ok().flatten().unwrap_or_default();
        let linked: Vec<_> = self.outsiders().into_iter().filter_map(|o| o.computer).collect();
        for owner in known.into_keys() {
            if !linked.contains(&owner) {
                self.drop_shelf(&owner).ok();
                continue;
            }
            let old = |n: &String| since(n).is_some_and(|at| now.saturating_sub(at) > A_DAY);
            for name in self.held_for(&owner).into_iter().filter(old) {
                std::fs::remove_file(self.held_folder(&owner).join(name)).ok();
            }
        }
    }
}

fn answer<T: Serialize>(done: Result<Result<T, Error>, tokio::task::JoinError>) -> Response {
    match done {
        Ok(Ok(given)) => Json(given).into_response(),
        Ok(Err(e)) => (StatusCode::UNPROCESSABLE_ENTITY, e.0).into_response(),
        Err(_) => (StatusCode::UNPROCESSABLE_ENTITY, "That did not work").into_response(),
    }
}

fn owner(who: Outsider) -> Result<String, Error> {
    who.computer
        .map_or_else(|| fail("Only a linked computer can do that"), Ok)
}

/// Give a linked computer the calls held for it.
pub async fn fetch(State(hub): State<Arc<Hub>>, request: Request) -> Response {
    let (who, bytes) = match crate::far::given(&hub, request, crate::far::LARGEST).await {
        Ok(given) => given,
        Err(no) => return no,
    };
    let work = move || hub.hand_out(&owner(who)?, &serde_json::from_slice(&bytes)?);
    answer(tokio::task::spawn_blocking(work).await)
}

/// Stop holding calls for a linked computer.
pub async fn release(State(hub): State<Arc<Hub>>, request: Request) -> Response {
    let who = match crate::far::given(&hub, request, crate::far::LARGEST).await {
        Ok((who, _)) => who,
        Err(no) => return no,
    };
    answer(tokio::task::spawn_blocking(move || hub.drop_shelf(&owner(who)?)).await)
}
