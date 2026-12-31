mod cli;
mod door;
mod hand;
mod link;
mod machine;
mod tools;

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::header::{AUTHORIZATION, WWW_AUTHENTICATE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shed_ui_core::Event;

pub use cli::{Door, ENDED, SILENT, UNANSWERED, run as cli};
pub use door::{Gate, about, base, enter, given, register, resource, ticket};
pub use link::{Ask, Back, Me, join, part};

use self::hand::ANSWER;
use crate::auth::{LOCAL, hash};
use crate::hub::{Hub, World};
use crate::own::{answer, lacking, talk, text};
use crate::{Error, now, tidings};

const PLACE: &str = "outsiders";
/// The header with which a computer asks for less than it may do.
pub const MOST: &str = "x-shed-ui-most";
/// Stands before the name of a tool when a computer sends the words of an agent that has to ask first. An older service knows no such tool, so it never takes them for the words of somebody who may do more.
pub const ASKING: &str = "asking:";
pub const NO_TOOL: &str = "There is no such tool";
/// The header with which a computer says that its person asks, in an app there, and no agent.
pub const HAND: &str = "x-shed-ui-hand";
const HANDS: [&str; 4] = ["thread_send", "thread_stop", "thread_settle", ANSWER];
/// How long an app may use what it was given, and how long a linked computer may stay away.
pub const LIFE: u64 = 30 * 24 * 60 * 60;

/// What an app from outside may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Read,
    Ask,
    Full,
}

impl Level {
    pub const ALL: [(Self, &str, &str, &str); 3] = [
        (
            Self::Read,
            "read",
            "Read only",
            "See projects, threads and what was said in them",
        ),
        (
            Self::Ask,
            "ask",
            "Work that asks first",
            "Also start, message and stop threads whose agents ask you before they act",
        ),
        (
            Self::Full,
            "full",
            "Full access",
            "Also threads whose agents act without asking. It can then do anything on this computer",
        ),
    ];

    pub fn named(id: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, known, ..)| *known == id).map(|l| l.0)
    }

    pub fn id(self) -> &'static str {
        Self::ALL.iter().find(|l| l.0 == self).map_or("", |l| l.1)
    }

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|l| l.0 == self).map_or("", |l| l.2)
    }
}

/// An app that is no device of the person, such as an agent in a terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outsider {
    pub id: String,
    pub name: String,
    pub level: Level,
    hash: String,
    pub created: u64,
    pub seen: u64,
    /// The id of the computer it is, when it is another shed-ui.
    #[serde(default)]
    pub computer: Option<String>,
    /// Whether what its person does in an app there counts like the person's own hand here.
    #[serde(default)]
    pub trusted: bool,
    /// Whether this is asked by that hand.
    #[serde(skip)]
    pub by_hand: bool,
}

impl Outsider {
    /// When it has to be let in again.
    pub const fn until(&self) -> u64 {
        LIFE + if self.computer.is_some() {
            self.seen
        } else {
            self.created
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StartLink {
    id: String,
    level: Level,
    by_hand: bool,
}

impl From<Outsider> for StartLink {
    fn from(who: Outsider) -> Self {
        Self {
            id: who.id,
            level: who.level,
            by_hand: who.by_hand,
        }
    }
}

impl StartLink {
    pub(crate) fn may_start(&self, world: &World) -> Result<(), Error> {
        let now = world.outsider_named(&self.id).ok_or_else(ended)?;
        let who = Outsider {
            level: self.level,
            by_hand: self.by_hand,
            ..now.clone()
        };
        who.allowed(world, "thread_start", None, &who.limited(now))
    }
}

impl World {
    fn outsider_named(&self, id: &str) -> Option<Outsider> {
        self.outsiders().into_iter().find(|o| o.id == id)
    }

    fn as_of_now(&self, who: &Outsider) -> Option<Outsider> {
        if who.id == LOCAL {
            return Some(who.clone());
        }
        self.outsider_named(&who.id).map(|now| who.limited(now))
    }

    fn outsiders(&self) -> Vec<Outsider> {
        let mut all: Vec<Outsider> = self.db.get(PLACE).ok().flatten().unwrap_or_default();
        all.retain(|o| o.until() > now());
        all
    }

    /// Whether a thread belongs to a computer whose link does not have full access.
    pub fn bounded(&self, thread: &str) -> bool {
        let by = self.threads.get(thread).and_then(|l| l.record.by.clone());
        let full = |o: &Outsider| o.computer == by && o.level == Level::Full;
        by.is_some() && !self.outsiders().iter().any(full)
    }
}

impl Hub {
    /// The apps that may use this service, without the ones whose time is over.
    pub fn outsiders(&self) -> Vec<Outsider> {
        self.world().outsiders()
    }

    /// Whether an app with this id may still use this service.
    pub fn admits(&self, id: &str) -> bool {
        id == LOCAL || self.outsiders().iter().any(|o| o.id == id)
    }

    /// The same as [`World::bounded`].
    pub fn bounded(&self, thread: &str) -> bool {
        self.world().bounded(thread)
    }

    fn change_outsiders(&self, change: impl FnOnce(&mut Vec<Outsider>)) -> Result<(), Error> {
        let world = self.world();
        let mut all: Vec<Outsider> = world.db.get(PLACE)?.unwrap_or_default();
        all.retain(|o| o.until() > now());
        change(&mut all);
        world.db.set(PLACE, &all)
    }

    /// Say whether the person at a linked computer may do in an app there what they may do here.
    pub fn trust(&self, id: &str, trusted: bool) -> Result<(), Error> {
        self.trusts(trusted, |o| o.id == id)
    }

    fn trusts(&self, trusted: bool, which: impl Fn(&Outsider) -> bool) -> Result<(), Error> {
        self.change_outsiders(|all| {
            let one = all.iter_mut().filter(|o| o.computer.is_some() && which(o));
            one.for_each(|o| o.trusted = trusted);
        })?;
        self.emit(Event::Resync);
        Ok(())
    }

    pub fn drop_outsider(&self, id: &str) -> Result<(), Error> {
        self.change_outsiders(|all| all.retain(|o| o.id != id))?;
        self.emit(Event::Resync);
        Ok(())
    }

    fn let_in(&self, name: &str, level: Level, computer: Option<String>) -> Result<(String, String), Error> {
        let (id, token) = (crate::auth::new_id()?, crate::auth::new_token()?);
        let new = Outsider {
            id: id.clone(),
            name: name.to_owned(),
            level,
            hash: hash(&token),
            created: now(),
            seen: now(),
            computer,
            trusted: false,
            by_hand: false,
        };
        self.change_outsiders(|all| {
            all.retain(|o| o.computer.is_none() || o.computer != new.computer);
            all.push(new);
        })?;
        Ok((id, token))
    }

    /// Whoever asked a while ago, with no more than they may do by now. None when they may not get in any more.
    pub fn still(&self, who: &Outsider) -> Option<Outsider> {
        self.world().as_of_now(who)
    }

    pub fn outsider(&self, headers: &HeaderMap) -> Option<Outsider> {
        let pass = headers.get(AUTHORIZATION)?.to_str().ok()?.strip_prefix("Bearer ")?;
        let hash = hash(pass);
        if hash == self.local {
            return Some(Outsider {
                id: LOCAL.to_owned(),
                name: "This computer".into(),
                level: Level::Full,
                hash,
                created: now(),
                seen: now(),
                computer: None,
                trusted: false,
                by_hand: false,
            });
        }
        let mut found = self.outsiders().into_iter().find(|o| o.hash == hash)?;
        if now().saturating_sub(found.seen) > 60 {
            let seen = |all: &mut Vec<Outsider>| {
                let me = all.iter_mut().filter(|o| o.id == found.id);
                me.for_each(|o| o.seen = now());
            };
            self.change_outsiders(seen).ok();
        }
        found.by_hand = found.may_trust() && headers.contains_key(HAND);
        let most = headers.get(MOST).and_then(|m| Level::named(m.to_str().ok()?));
        found.level = most.map_or(found.level, |m| m.min(found.level));
        Some(found)
    }
}

fn offered(who: &Outsider) -> impl Iterator<Item = &'static tools::Tool> + use<> {
    let (level, hand) = (who.level, who.by_hand);
    let fits = move |t: &&tools::Tool| match t.name {
        name if HANDS.contains(&name) && hand => true,
        ANSWER => false,
        _ => t.level <= level,
    };
    tools::TOOLS.iter().filter(fits)
}

fn unavailable() -> Error {
    Error(format!("{NO_TOOL}, or this app may not use it"))
}

fn ended() -> Error {
    Error(format!("{ENDED}. Link that computer again"))
}

impl Outsider {
    fn limited(&self, now: Self) -> Self {
        Self {
            by_hand: self.by_hand && now.may_trust(),
            level: self.level.min(now.level),
            ..now
        }
    }

    fn current(&self, world: &World, tool: &str, id: &str) -> Result<(), Error> {
        self.allowed(world, tool, Some(id), &world.as_of_now(self).ok_or_else(ended)?)
    }

    pub(crate) fn may_start(&self, world: &World) -> Result<(), Error> {
        self.allowed(world, "thread_start", None, &world.as_of_now(self).ok_or_else(ended)?)
    }

    fn allowed(&self, world: &World, tool: &str, id: Option<&str>, now: &Self) -> Result<(), Error> {
        if !offered(now).any(|t| t.name == tool) {
            return Err(unavailable());
        }
        if let Some(id) = id {
            now.reach(world, id)?;
        }
        if now.right() != self.right() {
            return Err(unavailable());
        }
        Ok(())
    }
}

fn run(hub: &Arc<Hub>, who: &Outsider, params: &Value) -> Value {
    let (named, mut who) = (text(params, "name"), who.clone());
    let name = named.strip_prefix(ASKING).unwrap_or(named);
    if name != named {
        (who.level, who.by_hand) = (who.level.min(Level::Ask), false);
    }
    let who = &who;
    let given = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let done = match offered(who).find(|t| t.name == name) {
        None => Err(unavailable().0),
        Some(tool) => match lacking(tool.needs, &given) {
            Some(lacking) => Err(format!("Give {lacking}")),
            None => (tool.run)(hub, who, &given).map_err(|e| e.0),
        },
    };
    match done {
        Ok(said) => {
            json!({"resultType": "complete", "content": [{"type": "text", "text": said.text}], "structuredContent": said.data})
        }
        Err(why) => json!({"resultType": "complete", "content": [{"type": "text", "text": why}], "isError": true}),
    }
}

/// One message of the Model Context Protocol from an app outside.
pub async fn serve(State(hub): State<Arc<Hub>>, headers: HeaderMap, Json(message): Json<Value>) -> Response {
    let (own, seen) = (Arc::clone(&hub), headers.clone());
    let who = tokio::task::spawn_blocking(move || own.outsider(&seen)).await;
    let Ok(Some(who)) = who else {
        let at = format!(
            "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource\"",
            door::base(&headers)
        );
        return (StatusCode::UNAUTHORIZED, [(WWW_AUTHENTICATE, at)]).into_response();
    };
    if let Some(no) = tidings::strange(&headers, &message) {
        return no;
    }
    let can = json!({"tools": {}, "extensions": {tidings::EXTENSION: {}}});
    let method = text(&message, "method");
    if method.starts_with("events/") {
        return tidings::serve(hub, who, &headers, &message).await;
    }
    let all: Vec<Value> = offered(&who)
        .map(|t| crate::own::described(t.name, t.about, &(t.takes)(), t.needs))
        .collect();
    match (method, message.get("id")) {
        ("server/discover", Some(id)) => return tidings::discover(id, &can),
        ("tools/list", Some(id)) => {
            let known = json!({"resultType": "complete", "ttlMs": 0, "cacheScope": "private", "tools": all});
            return Json(answer(id, &known)).into_response();
        }
        _ => {}
    }
    talk(&message, &can, &all, move |params| run(&hub, &who, params))
}
