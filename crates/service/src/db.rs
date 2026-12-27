use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension as _, Transaction, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use shed_ui_core::{Approval, Device, Item, Project, Status, Thread};

use crate::Error;
use crate::far::{Trip, Way};
use crate::watch::Watch;

/// A prompt with what is attached to it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    pub text: String,
    pub files: Vec<String>,
    /// The name its client gave it, by which it knows one that comes twice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub once: Option<String>,
    /// It goes out only when the person sends it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_hand: bool,
    /// It starts a turn of its own and never joins the running one, like the message of a workflow.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alone: bool,
}

impl Held {
    pub fn new(text: String, files: Vec<String>) -> Self {
        Self {
            text,
            files,
            ..Self::default()
        }
    }

    /// Whether it has to wait for the running turn to end.
    pub fn keeps_out(&self) -> bool {
        self.alone || self.text.starts_with('/')
    }
}

/// A prompt on its way to the agent, with its entry in the timeline.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Out {
    pub prompt: Held,
    pub item: u64,
    /// Its place among those that waited, when it did.
    #[serde(default)]
    pub from: Option<usize>,
    /// The whole text as the agent gets it, once that is known.
    #[serde(default)]
    pub text: Option<String>,
    /// The agent has it, but did not start on it yet.
    #[serde(default)]
    pub handed: bool,
}

/// The turn that a named prompt began, with its first and its last entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Span {
    pub name: String,
    pub from: u64,
    pub to: u64,
    /// Why it failed, when it did.
    pub why: Option<String>,
}

/// A message that went into the running turn, until shed says what became of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Joining {
    pub item: u64,
    pub prompt: Held,
    /// The whole text as the agent gets it.
    pub text: String,
    /// Its place among those that waited, when it did.
    pub from: Option<usize>,
    /// shed confirmed that it has it.
    pub handed: bool,
    /// It was too late and begins the next turn.
    pub next: bool,
}

/// How a turn ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct End {
    pub failed: bool,
    pub limited: bool,
}

/// The finished turn of another thread that a thread goes on from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tip {
    pub thread: String,
    pub item: u64,
}

/// One repository of a worktree that was removed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tree {
    pub branch: String,
    /// The first commit of the repository, which tells it from another one.
    pub root: String,
}

/// A thread as it is kept, with what only the service needs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(clippy::struct_excessive_bools, reason = "each flag is set on its own")]
pub struct Record {
    pub thread: Thread,
    /// The name of its terminal on shed.
    pub terminal: String,
    /// The last shed event its saved timeline holds.
    pub seq: u64,
    /// Where a session shed already kept has its transcript, until that is read.
    pub transcript: Option<String>,
    /// Prompts that wait for the running turn to end.
    pub held: Vec<Held>,
    /// The agent mode the user picked, which wins over the one [`shed_ui_core::Access`] asks for.
    pub mode: Option<String>,
    /// The repository a worktree belongs to.
    pub repo: Option<String>,
    /// What a new session has to hear first, after the conversation went back.
    pub carry: Option<String>,
    /// Where it branched off, until its own session starts.
    pub tip: Option<Tip>,
    /// What its agent waits for the user to approve.
    pub approval: Option<Approval>,
    /// How often it went on by itself since a usage limit stopped it.
    pub resumed: u32,
    /// A task started its turn, so it settles when the agent has nothing to say.
    pub quiet: bool,
    /// What a project does when a thread settles was done.
    pub tidied: bool,
    pub watch: Watch,
    /// The pull request of each repository, by name; the folder's own has an empty one.
    pub pulls: BTreeMap<String, String>,
    /// The id of the linked computer that started it.
    pub by: Option<String>,
    /// The move that comes when its agent is done.
    pub going: Option<Trip>,
    /// The move of which nobody knows yet how it ended.
    pub way: Option<Way>,
    /// The computer it comes from, until all of it is here.
    pub landing: Option<String>,
    /// The prompt that its agent may not have yet.
    pub out: Option<Out>,
    /// The person stopped the turn, so nothing held goes out when it ends.
    pub halted: bool,
    /// The turn ended in a way that lets the first held prompt go.
    pub due: bool,
    /// What the project does in a new worktree was not done yet.
    pub unready: bool,
    /// The names of the prompts it took, its first one and the latest.
    pub took: Vec<String>,
    /// The name of the prompt that started the latest turn.
    pub on: Option<String>,
    /// The entry that began that turn.
    pub from: u64,
    /// What went into the running turn, until shed says what became of it.
    pub joining: Vec<Joining>,
    /// How the turn ended that is not over yet, because a message that went into it is still open.
    pub end: Option<End>,
    /// Its agent is starting or reading its conversation, and says nothing until that is done.
    pub loading: bool,
    /// What the thread says once the agent that was told to stop is gone.
    pub farewell: Option<String>,
    /// In how many turns its agent is, as of `seq`.
    pub turns: Option<usize>,
    /// When the usage limit resets that ended a turn which is not over yet.
    pub resets: Option<u64>,
    /// The person stopped it with a message open, so it does not go on by itself when a usage limit resets.
    pub parked: bool,
    /// How often its terminal got a new name, because a message may still have been on its way to the old one.
    pub strays: u32,
    /// The latest turns of named prompts that ended.
    pub spans: Vec<Span>,
    /// It was stopped before its turn began, but its agent could not be told yet.
    pub unstopped: bool,
    /// A prompt that the agent may have got just before the service stopped.
    pub doubt: Option<Out>,
    /// Its worktree was not made yet, so what lies in its folder is not its own.
    pub unmade: bool,
    /// Which repositories its worktree has to hold, by name, from before it is removed until it is whole again.
    pub trees: BTreeMap<String, Tree>,
    /// The names of prompts that the person took back before the agent had them.
    pub back: Vec<String>,
}

const TOOK: usize = 40;

impl Record {
    pub fn take(&mut self, prompt: &Held) {
        self.note_name(prompt.once.as_ref());
    }

    /// Remember the name of something that was done here, so that it is not done again.
    pub fn note_name(&mut self, name: Option<&String>) {
        let new = name.filter(|name| !self.took.contains(name)).cloned();
        self.took.extend(new);
        if self.took.len() > TOOK {
            self.took.remove(1);
        }
    }

    /// Remember that the person took a prompt back.
    pub fn put_back(&mut self, name: Option<String>) {
        self.back.extend(name);
        self.back.drain(..self.back.len().saturating_sub(TOOK));
    }

    /// Remember with which entry the turn of a named prompt ended, and why it failed.
    pub fn close_turn(&mut self, to: u64, why: Option<&str>) {
        let Some(name) = self.on.clone() else { return };
        let (from, why) = (self.from, why.map(str::to_owned));
        self.spans.retain(|s| s.name != name);
        self.spans.push(Span { name, from, to, why });
        self.spans.drain(..self.spans.len().saturating_sub(TOOK));
    }

    /// Give the turn that begins with entry `next` to its prompt, or to nobody when that is not known.
    pub fn begins(&mut self, next: u64) {
        let own = self.out.take().is_some_and(|o| o.item == self.from);
        let limited = self.end.take().map(|e| e.limited);
        self.resets = None;
        if self.unstopped || self.thread.status == Status::Starting {
            self.from = if own { next } else { self.from };
        } else if limited == Some(false) || !self.thread.status.busy() {
            (self.on, self.from) = (None, next);
        }
    }

    /// Have messages wait again that the agent may not have got, until the person sends them.
    pub fn wait_again(&mut self, lost: Vec<Joining>) {
        let by_hand = |j: Joining| Held {
            by_hand: true,
            ..j.prompt
        };
        self.held.splice(0..0, lost.into_iter().map(by_hand));
    }

    /// Have a prompt wait again that was on its way when the service stopped.
    pub fn recovered(&mut self) -> Option<Out> {
        self.out.take_if(|_| self.thread.status != Status::Starting);
        let out = self.out.take_if(|o| !o.handed)?;
        self.held.insert(0, out.prompt.clone());
        self.doubt = Some(out.clone()).filter(|o| o.text.is_some());
        self.halted = true;
        if self.thread.status == Status::Starting {
            (self.thread.status, self.thread.working_since) = (Status::Failed, None);
            let why = "The service stopped while your message was on its way. The message waits: go on to send it";
            self.thread.error = Some(why.into());
        }
        Some(out)
    }

    /// Settle a thread that was arriving or being prepared as the service stopped. Returns whether it was.
    pub fn cut_short(&mut self) -> bool {
        if let Some(from) = self.landing.take() {
            (self.thread.status, self.thread.working_since) = (Status::Failed, None);
            let why = format!("This thread did not arrive whole. Look on {from}, and delete it here");
            (self.thread.error, self.due) = (Some(why), false);
            return true;
        }
        let prepared = !self.unready || self.thread.status != Status::Starting;
        if !prepared {
            (self.thread.status, self.thread.working_since, self.thread.unread) = (Status::Idle, None, true);
            self.due = !self.held.is_empty() && !self.halted;
        }
        !prepared
    }

    /// Have the words wait here that its agent was to go on with elsewhere, until the person sends them.
    pub fn stay_with(&mut self, next: Option<String>) {
        self.halted |= next.is_some();
        self.held.extend(next.map(|text| Held {
            text,
            by_hand: true,
            ..Held::default()
        }));
    }

    /// Which held prompt may go by itself.
    pub fn goes_on(&self) -> Option<usize> {
        self.first_free().filter(|_| self.due && !self.halted)
    }

    /// The first held prompt that does not wait for the person.
    pub fn first_free(&self) -> Option<usize> {
        self.held.iter().position(|h| !h.by_hand)
    }

    pub fn queued(&self) -> Vec<String> {
        self.held.iter().map(|h| h.text.clone()).collect()
    }
}

pub struct Db(Connection);

/// The file that holds everything.
pub const DATABASE: &str = "shed-ui.sqlite";

const TABLES: &str = "
    PRAGMA journal_mode = WAL;
    PRAGMA synchronous = NORMAL;
    CREATE TABLE IF NOT EXISTS projects (id TEXT PRIMARY KEY, json TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS threads (id TEXT PRIMARY KEY, json TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS items (thread TEXT NOT NULL, id INTEGER NOT NULL, json TEXT NOT NULL,
        PRIMARY KEY (thread, id)) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS devices (id TEXT PRIMARY KEY, hash TEXT NOT NULL UNIQUE, json TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, json TEXT NOT NULL);
";

fn keep(tx: &Transaction<'_>, record: &Record) -> Result<(), Error> {
    let json = serde_json::to_string(record)?;
    tx.execute(
        "REPLACE INTO threads (id, json) VALUES (?1, ?2)",
        params![record.thread.id, json],
    )?;
    Ok(())
}

impl Db {
    pub fn open(path: &Path) -> Result<Self, Error> {
        let db = Connection::open(path)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch(TABLES)?;
        Ok(Self(db))
    }

    fn all<T: DeserializeOwned>(&self, sql: &str) -> Result<Vec<T>, Error> {
        let mut query = self.0.prepare(sql)?;
        let rows = query.query_map([], |row| row.get::<_, String>(0))?;
        rows.map(|text| Ok(serde_json::from_str(&text?)?)).collect()
    }

    pub fn projects(&self) -> Result<Vec<Project>, Error> {
        self.all("SELECT json FROM projects")
    }

    pub fn records(&self) -> Result<Vec<Record>, Error> {
        self.all("SELECT json FROM threads")
    }

    pub fn items(&self, thread: &str) -> Result<Vec<Item>, Error> {
        let mut query = self
            .0
            .prepare_cached("SELECT json FROM items WHERE thread = ?1 ORDER BY id")?;
        let rows = query.query_map([thread], |row| row.get::<_, String>(0))?;
        rows.map(|text| Ok(serde_json::from_str(&text?)?)).collect()
    }

    /// Hear every entry that may hold `word`, a thread's oldest first.
    pub fn said(&self, word: &str, mut hear: impl FnMut(&str, &Item)) -> Result<(), Error> {
        let plain = word.split(|c: char| !c.is_ascii_alphanumeric());
        let sure = plain.max_by_key(|p| p.len()).unwrap_or_default();
        let mut query = self
            .0
            .prepare("SELECT thread, json FROM items WHERE json LIKE '%' || ?1 || '%' ORDER BY thread, id")?;
        let mut rows = query.query([sure])?;
        while let Some(row) = rows.next()? {
            let (thread, json): (String, String) = (row.get(0)?, row.get(1)?);
            hear(&thread, &serde_json::from_str(&json)?);
        }
        Ok(())
    }

    pub fn save_project(&self, project: &Project) -> Result<(), Error> {
        let json = serde_json::to_string(project)?;
        self.0.execute(
            "REPLACE INTO projects (id, json) VALUES (?1, ?2)",
            params![project.id, json],
        )?;
        Ok(())
    }

    pub fn remove_project(&self, id: &str) -> Result<(), Error> {
        self.0.execute("DELETE FROM projects WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Save a thread with the items that changed, all or nothing.
    pub fn save(&mut self, record: &Record, items: &[Item]) -> Result<(), Error> {
        self.mend(record, items, &[])
    }

    /// Save a thread together with something kept under a key, all or nothing.
    pub fn save_with<T: Serialize>(&mut self, record: &Record, key: &str, value: &T) -> Result<(), Error> {
        let json = serde_json::to_string(value)?;
        let tx = self.0.transaction()?;
        keep(&tx, record)?;
        tx.execute("REPLACE INTO kv (key, json) VALUES (?1, ?2)", params![key, json])?;
        Ok(tx.commit()?)
    }

    /// Save a thread with the items that changed and without those that are `gone`, all or nothing.
    pub fn mend(&mut self, record: &Record, items: &[Item], gone: &[u64]) -> Result<(), Error> {
        let tx = self.0.transaction()?;
        keep(&tx, record)?;
        for item in items {
            let id = i64::try_from(item.id).unwrap_or(i64::MAX);
            tx.prepare_cached("REPLACE INTO items (thread, id, json) VALUES (?1, ?2, ?3)")?
                .execute(params![record.thread.id, id, serde_json::to_string(item)?])?;
        }
        for id in gone {
            let id = i64::try_from(*id).unwrap_or(i64::MAX);
            tx.execute(
                "DELETE FROM items WHERE thread = ?1 AND id = ?2",
                params![record.thread.id, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Save a thread without its entries `from` to `to`, all or nothing.
    pub fn cut(&mut self, record: &Record, from: u64, to: u64) -> Result<(), Error> {
        let [from, to] = [from, to].map(|id| i64::try_from(id).unwrap_or(i64::MAX));
        let tx = self.0.transaction()?;
        keep(&tx, record)?;
        tx.execute(
            "DELETE FROM items WHERE thread = ?1 AND id BETWEEN ?2 AND ?3",
            params![record.thread.id, from, to],
        )?;
        Ok(tx.commit()?)
    }

    /// How many timeline entries are kept.
    pub fn count(&self) -> Result<u64, Error> {
        let count: i64 = self.0.query_row("SELECT count(*) FROM items", [], |r| r.get(0))?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    /// Give the space of deleted entries back.
    pub fn compact(&self) -> Result<(), Error> {
        Ok(self.0.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?)
    }

    pub fn remove_thread(&mut self, id: &str) -> Result<(), Error> {
        let tx = self.0.transaction()?;
        tx.execute("DELETE FROM items WHERE thread = ?1", [id])?;
        tx.execute("DELETE FROM threads WHERE id = ?1", [id])?;
        tx.execute("DELETE FROM kv WHERE key = 'applets/' || ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, Error> {
        let found = self
            .0
            .query_row("SELECT json FROM kv WHERE key = ?1", [key], |r| r.get::<_, String>(0));
        found
            .optional()?
            .map(|text| Ok(serde_json::from_str(&text)?))
            .transpose()
    }

    pub fn set<T: Serialize>(&self, key: &str, value: &T) -> Result<(), Error> {
        let json = serde_json::to_string(value)?;
        self.0
            .execute("REPLACE INTO kv (key, json) VALUES (?1, ?2)", params![key, json])?;
        Ok(())
    }

    pub fn remove(&self, key: &str) -> Result<(), Error> {
        self.0.execute("DELETE FROM kv WHERE key = ?1", [key])?;
        Ok(())
    }

    pub fn devices(&self) -> Result<Vec<Device>, Error> {
        self.all("SELECT json FROM devices")
    }

    pub fn device(&self, hash: &str) -> Result<Option<Device>, Error> {
        let found = self
            .0
            .query_row("SELECT json FROM devices WHERE hash = ?1", [hash], |r| {
                r.get::<_, String>(0)
            });
        found
            .optional()?
            .map(|text| Ok(serde_json::from_str(&text)?))
            .transpose()
    }

    pub fn save_device(&self, hash: &str, device: &Device) -> Result<(), Error> {
        let json = serde_json::to_string(device)?;
        self.0.execute(
            "REPLACE INTO devices (id, hash, json) VALUES (?1, ?2, ?3)",
            params![device.id, hash, json],
        )?;
        Ok(())
    }

    pub fn remove_device(&self, id: &str) -> Result<bool, Error> {
        Ok(self.0.execute("DELETE FROM devices WHERE id = ?1", [id])? > 0)
    }
}
