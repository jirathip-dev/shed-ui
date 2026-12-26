mod book;
mod drive;
mod node;
mod shape;
mod tend;
mod wake;

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::watch;

pub use book::{Script, sound};
pub use shape::misfit;
pub use wake::choices;

use crate::hub::Hub;
use crate::{Error, fail, now};

const INDEX: &str = "flows";
const KEPT: usize = 300;
const LOGGED: usize = 200;

/// How a run stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Queued,
    Running,
    Paused,
    Done,
    Stopped,
    Cancelled,
}

impl State {
    pub const fn live(self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Paused)
    }
}

/// What a step of a run does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Step,
    Agent,
    Ask,
    Wait,
    Sleep,
    Invoke,
    Pull,
    Pool,
}

/// One step of a run, and what came of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub name: String,
    pub kind: Kind,
    pub wants: Value,
    pub at: u64,
    pub done: bool,
    pub value: Value,
    pub error: Option<String>,
    /// When it goes on by itself: a sleep's end, a time limit or another try.
    pub due: Option<u64>,
    pub tries: usize,
    /// The thread or the run that works on it.
    pub works: Option<String>,
    /// It gave its place in a pool back.
    pub left: bool,
    /// How often a person had it start again.
    #[serde(default)]
    pub round: usize,
    /// The run is over and its agent has still to be stopped.
    #[serde(default)]
    pub stops: bool,
}

impl Mark {
    fn new(name: String, kind: Kind, wants: Value) -> Self {
        Self {
            name,
            kind,
            wants,
            at: now(),
            done: false,
            value: Value::Null,
            error: None,
            due: None,
            tries: 0,
            works: None,
            left: false,
            round: 0,
            stops: false,
        }
    }

    pub fn finish(&mut self, value: Value) {
        (self.done, self.value, self.error, self.due) = (true, value, None, None);
    }

    /// Whether something else than the code of its run brings it on.
    pub fn waits(&self) -> bool {
        !self.done && (self.kind != Kind::Step || self.due.is_some())
    }

    /// What it asks for under `key`, as text.
    pub fn wish(&self, key: &str) -> &str {
        crate::own::text(&self.wants, key)
    }
}

/// One time a workflow file was started.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Flow {
    pub id: String,
    pub name: String,
    pub title: String,
    pub given: Value,
    pub key: Option<String>,
    /// The copy of the file this run goes by.
    pub code: String,
    pub state: State,
    pub why: String,
    pub result: Value,
    pub started: u64,
    pub updated: u64,
    pub parent: Option<String>,
    pub tags: Vec<String>,
    pub subject: Option<String>,
    pub marks: Vec<Mark>,
    pub log: Vec<String>,
    /// Something is new since its code last ran.
    pub fresh: bool,
    /// Its code runs, or did when the service stopped.
    pub runs: bool,
    /// Its cleanup has still to run.
    pub cleans: bool,
}

impl Flow {
    pub fn mark(&mut self, name: &str) -> Option<&mut Mark> {
        self.marks.iter_mut().find(|m| m.name == name)
    }

    /// The questions that wait for the person.
    pub fn asks(&self) -> impl Iterator<Item = &Mark> {
        let on = self.state == State::Running;
        self.marks.iter().filter(move |m| on && m.kind == Kind::Ask && !m.done)
    }

    fn write(&mut self, line: &str) {
        self.log.push(line.chars().take(2_000).collect());
        let over = self.log.len().saturating_sub(LOGGED);
        self.log.drain(..over);
    }
}

/// What a list shows of a run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Brief {
    pub id: String,
    pub name: String,
    pub title: String,
    pub state: State,
    pub key: Option<String>,
    pub why: String,
    pub started: u64,
    pub asks: usize,
    pub tags: Vec<String>,
    pub subject: Option<String>,
    pub cleans: bool,
    pub stops: bool,
}

impl Brief {
    fn of(flow: &Flow) -> Self {
        Self {
            id: flow.id.clone(),
            name: flow.name.clone(),
            title: flow.title.clone(),
            state: flow.state,
            key: flow.key.clone(),
            why: flow.why.clone(),
            started: flow.started,
            asks: flow.asks().count(),
            tags: flow.tags.clone(),
            subject: flow.subject.clone(),
            cleans: flow.cleans,
            stops: flow.marks.iter().any(|m| m.stops),
        }
    }
}

/// What the service holds in memory about workflows.
#[derive(Default)]
pub struct Desk {
    /// Lets one thread at a time move the runs of written steps on.
    pub turn: Mutex<()>,
    busy: Mutex<BTreeMap<String, bool>>,
    live: Mutex<BTreeMap<String, node::Leash>>,
    scripts: Mutex<BTreeMap<String, Script>>,
    bell: watch::Sender<u64>,
}

impl Desk {
    fn ring(&self) {
        self.bell.send_modify(|n| *n += 1);
    }
}

pub fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

fn place(id: &str) -> String {
    format!("flow/{id}")
}

impl Hub {
    /// Rings when a run changed.
    pub fn runs_bell(&self) -> watch::Receiver<u64> {
        self.runs.bell.subscribe()
    }

    /// Every run, the newest first.
    pub fn flows(&self) -> Vec<Brief> {
        self.world().db.get(INDEX).ok().flatten().unwrap_or_default()
    }

    pub fn flow(&self, id: &str) -> Result<Flow, Error> {
        let kept = self.world().db.get(&place(id))?;
        kept.ok_or_else(|| Error("That run is gone".into()))
    }

    /// Change a run as one step.
    pub fn with_flow<T>(&self, id: &str, change: impl FnOnce(&mut Flow) -> Result<T, Error>) -> Result<T, Error> {
        let world = self.world();
        let kept: Option<Flow> = world.db.get(&place(id))?;
        let mut flow = kept.ok_or_else(|| Error("That run is gone".into()))?;
        let out = change(&mut flow)?;
        flow.updated = now();
        world.db.set(&place(id), &flow)?;
        let mut all: Vec<Brief> = world.db.get(INDEX)?.unwrap_or_default();
        let brief = Brief::of(&flow);
        let same = all.iter_mut().find(|b| b.id == id).filter(|b| **b != brief);
        let was = same.map(|b| std::mem::replace(b, brief));
        if let Some(was) = was {
            world.db.set(INDEX, &all)?;
            drop(world);
            self.tell_flow(Some(&was), &flow);
        }
        self.runs.ring();
        Ok(out)
    }

    fn add_flow(&self, flow: &Flow) -> Result<(), Error> {
        let world = self.world();
        let mut all: Vec<Brief> = world.db.get(INDEX)?.unwrap_or_default();
        if flow.key.is_some() && all.iter().any(|b| b.name == flow.name && b.key == flow.key) {
            return fail("That key was used before");
        }
        world.db.set(&place(&flow.id), flow)?;
        all.insert(0, Brief::of(flow));
        let mut over = 0;
        let (stay, old): (Vec<Brief>, Vec<Brief>) = all.into_iter().partition(|b| {
            let stays = b.state.live() || b.cleans || b.stops;
            over += usize::from(!stays);
            stays || over <= KEPT
        });
        for gone in old {
            world.db.remove(&place(&gone.id))?;
        }
        world.db.set(INDEX, &stay)?;
        drop(world);
        self.tell_flow(None, flow);
        self.runs.ring();
        Ok(())
    }

    /// Whether the person lets workflow files run.
    pub fn flows_on(&self) -> bool {
        self.world().db.get("flows-on").ok().flatten().unwrap_or(false)
    }
}
