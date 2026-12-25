use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension as _, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use shed_ui_core::{Approval, Device, Item, Project, Thread};

use crate::Error;
use crate::far::Trip;
use crate::watch::Watch;

/// A prompt with what is attached to it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    pub text: String,
    pub files: Vec<String>,
}

/// The finished turn of another thread that a thread goes on from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tip {
    pub thread: String,
    pub item: u64,
}

/// A thread as it is kept, with what only the service needs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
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
}

impl Record {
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
        let tx = self.0.transaction()?;
        let json = serde_json::to_string(record)?;
        tx.execute(
            "REPLACE INTO threads (id, json) VALUES (?1, ?2)",
            params![record.thread.id, json],
        )?;
        for item in items {
            let id = i64::try_from(item.id).unwrap_or(i64::MAX);
            tx.prepare_cached("REPLACE INTO items (thread, id, json) VALUES (?1, ?2, ?3)")?
                .execute(params![record.thread.id, id, serde_json::to_string(item)?])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Drop a thread's entries from `item` on.
    pub fn cut(&self, thread: &str, item: u64) -> Result<(), Error> {
        let from = i64::try_from(item).unwrap_or(i64::MAX);
        self.0.execute(
            "DELETE FROM items WHERE thread = ?1 AND id >= ?2",
            params![thread, from],
        )?;
        Ok(())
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
