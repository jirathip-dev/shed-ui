mod devices;
mod held;
mod holds;
mod kept;
mod marks;
mod right;

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Transaction, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use shed_ui_core::shelf::group_name;
use shed_ui_core::{Approval, Body, Item, Limit, Project, Stand, Status, Thread, WorkedIn};

use crate::calls::owner;
use crate::cloud::Vm;
use crate::early::{ROOM, Start};
use crate::far::{Entry, Errand, Ties, Trip, Way, Word};
use crate::left::Left;
use crate::watch::Watch;
use crate::{Error, fail, now};
use held::LAST;
pub use held::{Held, News, Out, Urged, astray, new_key};
pub use marks::End;
pub use right::{Right, Sender, Told, is_calm};

/// A message that went into the running turn, until shed says what became of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(clippy::struct_excessive_bools, reason = "each flag is set on its own")]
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
    /// An older message begins its turn before it.
    pub passed: bool,
    /// Its text brings what the agent had to hear first.
    pub brings: bool,
}

/// The mark that a stop leaves on a thread at the tap. It goes when shed refuses that stop or the turn it is for is over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Asked {
    /// What tells it from every other one. A later one has a higher number.
    pub n: u64,
    pub at: u64,
    /// shed took it, so the turn ends as soon as the agent knows.
    pub taken: bool,
    /// The agent was silent for too long; otherwise the person asked.
    pub silence: bool,
}

/// The finished turn of another thread that a thread goes on from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tip {
    pub thread: String,
    pub item: u64,
}

/// What the agent of a thread has to hear before its next prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Carry {
    Talk,
    #[serde(untagged)]
    Text(String),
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
    /// The start of a conversation from outside, until that is read.
    #[serde(alias = "transcript")]
    pub start: Option<Start>,
    /// Prompts that wait for the running turn to end.
    pub held: Vec<Held>,
    /// The agent mode the user picked, which wins over the one [`shed_ui_core::Access`] asks for.
    pub mode: Option<String>,
    /// Its agent may have full access although the thread does not, since nobody knows whether it took that.
    pub may_full: bool,
    pub told: Told,
    /// A prompt is in its turn whose sender has to ask first.
    pub guest: bool,
    /// The repository a worktree belongs to.
    pub repo: Option<String>,
    /// What a new session has to hear first: all that stands here, or a text from elsewhere.
    pub carry: Option<Carry>,
    /// Where it branched off, until its own session starts.
    pub tip: Option<Tip>,
    /// Its agent got no message since its session is new, so it was not told of the folders beside its own.
    pub untold: bool,
    /// What its agent waits for the user to approve.
    pub approval: Option<Approval>,
    /// The last number given to a request in this thread.
    pub asking: u64,
    /// The card id and number of each open question, by its id on shed.
    pub questions: BTreeMap<String, (String, u64)>,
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
    /// The thread whose agent started it.
    pub starter: Option<String>,
    /// The move that comes when its agent is done.
    pub going: Option<Trip>,
    /// The move of which nobody knows yet how it ended.
    pub way: Option<Way>,
    /// The computer it comes from, until all of it is here.
    pub landing: Option<String>,
    /// The prompt that its agent may not have yet.
    pub out: Option<Out>,
    /// What an older service wrote when all that is held waits for the person.
    #[serde(skip_serializing)]
    pub halted: bool,
    /// The turn ended in a way that lets the first held prompt go.
    pub due: bool,
    /// What the project does in a new worktree was not done yet.
    pub unready: bool,
    /// The names of the prompts it took, its first one and the latest.
    pub took: Vec<String>,
    /// What went into the running turn, until shed says what became of it.
    pub joining: Vec<Joining>,
    /// How the turn ended that is not over yet, because a message that went into it is still open.
    pub end: Option<End>,
    /// Why that turn failed, in the words of the timeline.
    pub why: Option<String>,
    /// Its agent is starting or reading its conversation, and says nothing until that is done.
    pub loading: bool,
    /// The stops that are meant for its turn. Nothing starts by itself and nothing joins by itself while there is one.
    #[serde(deserialize_with = "marks::read")]
    pub asked: Vec<Asked>,
    /// The numbers of the last stops that ended a turn since the service started: of the person, and of any.
    #[serde(skip)]
    pub ended: [u64; 2],
    /// In how many turns its agent is, as of `seq`.
    pub turns: Option<usize>,
    /// When the usage limit resets that ended a turn which is not over yet.
    pub resets: Option<u64>,
    /// The person stopped it, so until the person goes on it does not move, and nothing goes on after a usage limit.
    pub parked: bool,
    /// How often its terminal got a new name, because a message may still have been on its way to the old one.
    pub strays: u32,
    /// A prompt that the agent may have got just before the service stopped.
    pub doubt: Option<Out>,
    /// Its worktree was not made yet, so what lies in its folder is not its own.
    pub unmade: bool,
    /// Which repositories its worktree has to hold, by name, from before it is removed until it is whole again.
    pub trees: BTreeMap<String, Tree>,
    /// Names the turn it is in, or was in last, unlike any other of any thread. 0: none that is known.
    pub began: u64,
    /// The urgent messages of agents that went into it.
    pub urged: Urged,
    /// What only the service knows of its helpers on other computers, by their ids.
    pub errands: BTreeMap<String, Errand>,
    /// What its agent still has to be told of them.
    pub words: Vec<Word>,
    /// What happened to it, for the thread or the computer that started it.
    pub log: Vec<Entry>,
    /// How it stood for that one last.
    pub shown: Option<Stand>,
    pub ties: Ties,
    pub left: Left,
    /// The cloud machine that its agent works on.
    pub vm: Vm,
    /// It reads and judges work, until it changes files itself.
    pub review: bool,
    /// Its agent has changed files.
    pub wrote: bool,
    /// Where it changed files or opened a pull request, always the latest first.
    pub ground: Vec<WorkedIn>,
    /// The requests to the person that were seen last, by what tells each from every other one.
    pub called: Vec<String>,
    /// The id under which shed knows the open request for a permission.
    pub request: Option<String>,
    /// The first request to the person under each id of shed: the id, and a mark of its words.
    pub firsts: Vec<(String, String)>,
}

const TOOK: usize = 300;
const FIRSTS: usize = 40;
const MARK: usize = 16;

impl Record {
    /// Under which id the apps know a request to the person: that of shed, or one of its own when shed used that before for another one, or when it is too late to know. So an answer to a card that is gone never counts for the next.
    pub fn name_request(&mut self, id: &str, words: &impl Serialize) -> String {
        let words = serde_json::to_string(words).unwrap_or_default();
        let mark: String = crate::auth::hash(&words).chars().take(MARK).collect();
        let first = self.firsts.iter().find(|(known, _)| known == id);
        if let Some((_, first)) = first {
            let same = *first == mark;
            return if same { id.to_owned() } else { format!("{id} {mark}") };
        }
        if self.firsts.len() == FIRSTS {
            return format!("{id} {mark}");
        }
        self.firsts.push((id.to_owned(), mark));
        id.to_owned()
    }

    pub fn take(&mut self, prompt: &Held) {
        self.note_name(prompt.once.as_deref());
    }

    /// Remember the name of something that was done here, so that it is not done again.
    pub fn note_name(&mut self, name: Option<&str>) {
        let Some(name) = name.filter(|name| self.took.iter().all(|t| t != name)) else {
            return;
        };
        self.took.push(name.to_owned());
        let from = owner(name);
        let mut same = (1..self.took.len()).filter(|at| self.took.get(*at).is_some_and(|n| owner(n) == from));
        if let Some(oldest) = same.next().filter(|_| same.count() >= TOOK) {
            self.took.remove(oldest);
        }
    }

    /// Have a prompt wait again that was on its way when the service stopped.
    pub fn recovered(&mut self) -> Option<Out> {
        if let Some(passed) = self.turned_back(None) {
            if let Some(end) = self.end.take_if(|_| self.joining.is_empty()) {
                let limit = end.limited.then(|| Limit {
                    since: now(),
                    resets: self.resets,
                    ..Limit::default()
                });
                self.thread.limit = limit.or(self.thread.limit.take());
                self.ends(if end.failed { Status::Failed } else { Status::Idle }, false);
            }
            return Some(passed);
        }
        self.out.take_if(|_| self.thread.status != Status::Starting);
        let out = self.out.take_if(|o| !o.handed)?;
        let first = Out {
            from: Some(0),
            ..out.clone()
        };
        self.doubts(Some(first).filter(|o| o.text.is_some()));
        if out.prompt.news.is_some() {
            if self.thread.status == Status::Starting {
                self.ends(Status::Idle, false);
            }
            self.thread.updated = now();
            return Some(out);
        }
        self.held.insert(0, out.prompt.clone());
        self.hold_all();
        if self.thread.status == Status::Starting {
            self.ends(Status::Failed, false);
            let why = "The service stopped while your message was on its way. The message waits: go on to send it";
            self.thread.error = Some(why.into());
        }
        Some(out)
    }

    /// Settle a thread that was arriving or being prepared as the service stopped. Returns whether it was.
    pub fn cut_short(&mut self) -> bool {
        if let Some(from) = self.landing.take() {
            self.ends(Status::Failed, false);
            let why = format!("This thread did not arrive whole. Look on {from}, and delete it here");
            (self.thread.error, self.due) = (Some(why), false);
            return true;
        }
        let prepared = !self.unready || self.thread.status != Status::Starting;
        if !prepared {
            (self.thread.unread, self.due) = (true, self.is_free());
            self.ends(Status::Idle, false);
        }
        !prepared
    }

    /// Learn from its pull requests in which repository the thread's own one is.
    pub fn place_pull(&mut self) {
        let own = self.thread.pull_request.as_ref();
        let of = self.pulls.iter().find(|(_, link)| Some(*link) == own);
        self.thread.pull_repo = of.map(|(name, _)| name.clone()).filter(|n| !n.is_empty());
    }

    /// Bring what follows from the rest up to date, when the thread was `was` before.
    pub fn line_up(&mut self, was: &Thread, now: u64) {
        self.line_up_left();
        self.settles_access();
        self.bars_all();
        if self.thread.stage() != was.stage() {
            self.thread.stood = Some(now);
        }
        self.mode.take_if(|m| m.trim().is_empty());
        self.mark_merged(was, now);
        self.place_pull();
        self.order_repos();
        let waits = self.thread.status == Status::Idle && self.waits_for_person();
        self.thread.unsent = waits.then(|| was.unsent.unwrap_or(now));
        let works = self.thread.status == Status::Working;
        self.thread.doing.take_if(|_| !works);
        let own = || self.approval.as_ref().map(|card| card.heading().to_owned());
        let asks = self.thread.status == Status::Approval;
        self.thread.asks = own().or(self.thread.asks.take()).filter(|_| asks);
        self.thread.sign_on();
        self.thread.stay_in_control();
    }

    /// Where a prompt waits now.
    pub fn place(&self, prompt: &Held) -> Option<usize> {
        self.held.iter().position(|h| h.is(prompt))
    }
}

const BROKEN: &str = "One entry could not be read";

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

fn entry(id: ValueRef<'_>, json: ValueRef<'_>) -> Option<(u64, Option<Item>)> {
    let id = u64::try_from(id.as_i64().ok()?).ok()?;
    let read = json.as_bytes().ok().and_then(|text| serde_json::from_slice(text).ok());
    Some((id, read.filter(|i: &Item| i.id == id)))
}

/// A thread to save, with the entries that changed and without those that are gone.
#[derive(Clone, Copy)]
pub struct Change<'a> {
    pub record: &'a Record,
    pub items: &'a [Item],
    pub gone: &'a [u64],
}

impl<'a> Change<'a> {
    pub const fn of(record: &'a Record) -> Self {
        Self {
            record,
            items: &[],
            gone: &[],
        }
    }

    fn save(&self, tx: &Transaction<'_>) -> Result<(), Error> {
        keep(tx, self.record)?;
        let thread = &self.record.thread.id;
        for item in self.items {
            let id = i64::try_from(item.id).unwrap_or(i64::MAX);
            tx.prepare_cached("REPLACE INTO items (thread, id, json) VALUES (?1, ?2, ?3)")?
                .execute(params![thread, id, serde_json::to_string(item)?])?;
        }
        for id in self.gone {
            let id = i64::try_from(*id).unwrap_or(i64::MAX);
            tx.execute("DELETE FROM items WHERE thread = ?1 AND id = ?2", params![thread, id])?;
        }
        Ok(())
    }
}

fn set(tx: &Transaction<'_>, kept: Option<(&str, String)>) -> Result<(), Error> {
    if let Some((key, json)) = kept {
        tx.execute("REPLACE INTO kv (key, json) VALUES (?1, ?2)", params![key, json])?;
    }
    Ok(())
}

fn keep(tx: &Transaction<'_>, record: &Record) -> Result<(), Error> {
    let tied = record.thread.helpers.iter().any(|h| h.apart || h.lost.is_some());
    let bare = tied.then(|| {
        let mut bare = record.clone();
        for helper in &mut bare.thread.helpers {
            helper.tie(true, None);
        }
        bare
    });
    let json = serde_json::to_string(bare.as_ref().unwrap_or(record))?;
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
        let mut all: Vec<Record> = self.all("SELECT json FROM threads")?;
        for record in &mut all {
            record.thread.group = record.thread.group.as_deref().and_then(group_name);
            if record.start.is_some() && (record.seq != 0 || self.spoke(&record.thread.id)?) {
                record.start.iter_mut().for_each(Start::goes_on);
            }
        }
        Ok(all)
    }

    fn spoke(&self, thread: &str) -> Result<bool, Error> {
        let own = "SELECT EXISTS (SELECT 1 FROM items WHERE thread = ?1 AND id < ?2)";
        let room = i64::try_from(ROOM).unwrap_or(i64::MAX);
        Ok(self.0.query_row(own, params![thread, room], |r| r.get(0))?)
    }

    /// The entries of a thread. One that makes no sense says so in its place.
    pub fn items(&self, thread: &str) -> Result<Vec<Item>, Error> {
        let mut query = self
            .0
            .prepare_cached("SELECT id, json FROM items WHERE thread = ?1 ORDER BY id")?;
        let mut rows = query.query([thread])?;
        let mut items: Vec<Item> = Vec::new();
        while let Some(row) = rows.next()? {
            let Some((id, read)) = entry(row.get_ref(0)?, row.get_ref(1)?) else {
                continue;
            };
            let at = items.last().map_or(0, |i| i.at);
            items.push(read.unwrap_or_else(|| Item {
                id,
                at,
                body: Body::Note { text: BROKEN.into() },
            }));
        }
        Ok(items)
    }

    /// Every note of a thread that begins with `start`, with the thread, the oldest of each first.
    pub fn notes(&self, start: &str) -> Result<Vec<(String, Item)>, Error> {
        let mut query = self.0.prepare(
            "SELECT thread, id, json FROM items WHERE json LIKE '%\"type\":\"note\",\"text\":\"' || ?1 || '%' ORDER BY thread, id",
        )?;
        let mut rows = query.query([start])?;
        let mut notes = Vec::new();
        while let Some(row) = rows.next()? {
            if let Some((_, Some(item))) = entry(row.get_ref(1)?, row.get_ref(2)?) {
                notes.push((row.get(0)?, item));
            }
        }
        Ok(notes)
    }

    /// Hear every entry that may hold `word`, a thread's oldest first.
    pub fn said(&self, word: &str, mut hear: impl FnMut(&str, &Item)) -> Result<(), Error> {
        let plain = word.split(|c: char| !c.is_ascii_alphanumeric());
        let sure = plain.max_by_key(|p| p.len()).unwrap_or_default();
        let mut query = self
            .0
            .prepare("SELECT thread, id, json FROM items WHERE json LIKE '%' || ?1 || '%' ORDER BY thread, id")?;
        let mut rows = query.query([sure])?;
        while let Some(row) = rows.next()? {
            if let Some((_, Some(item))) = entry(row.get_ref(1)?, row.get_ref(2)?) {
                hear(&row.get::<_, String>(0)?, &item);
            }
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
        self.write(
            &[Change {
                record,
                items,
                gone: &[],
            }],
            None,
        )
    }

    /// Save a thread together with something kept under a key, all or nothing.
    pub fn save_with<T: Serialize>(&mut self, record: &Record, key: &str, value: &T) -> Result<(), Error> {
        let json = serde_json::to_string(value)?;
        self.write(&[Change::of(record)], Some((key, json)))
    }

    /// Save threads together, and something kept under a key, all or nothing.
    pub fn write(&mut self, changes: &[Change<'_>], kept: Option<(&str, String)>) -> Result<(), Error> {
        let tx = self.0.transaction()?;
        for change in changes {
            change.save(&tx)?;
        }
        set(&tx, kept)?;
        Ok(tx.commit()?)
    }

    /// How many timeline entries are kept.
    pub fn count(&self) -> Result<u64, Error> {
        let count: i64 = self.0.query_row("SELECT count(*) FROM items", [], |r| r.get(0))?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    /// Give the space of deleted entries back. It fails when something else holds the old state of the file.
    pub fn compact(&self) -> Result<(), Error> {
        self.0.execute_batch("VACUUM")?;
        let busy: bool = self.0.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        if busy {
            return fail("Something else reads the database now. Try again in a moment");
        }
        Ok(())
    }

    /// Delete a thread, and save something kept under a key with that.
    pub fn remove_thread(&mut self, id: &str, kept: Option<(&str, String)>) -> Result<(), Error> {
        let tx = self.0.transaction()?;
        tx.execute("DELETE FROM items WHERE thread = ?1", [id])?;
        tx.execute("DELETE FROM threads WHERE id = ?1", [id])?;
        tx.execute("DELETE FROM kv WHERE key = 'applets/' || ?1", [id])?;
        set(&tx, kept)?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{FIRSTS, Record};

    #[test]
    fn another_question_never_gets_the_name_of_an_earlier_one() {
        let mut record = Record::default();
        assert_eq!(record.name_request("q1", &"Push it"), "q1");
        for n in 0..FIRSTS * 2 {
            record.name_request(&format!("other-{n}"), &n);
        }
        let new = record.name_request("q1", &"Merge it");
        assert_ne!(new, "q1");
        assert_eq!(record.name_request("q1", &"Push it"), "q1");
        assert_eq!(record.firsts.len(), FIRSTS);
        let late = record.name_request("late", &"Push it");
        assert_eq!(late, record.name_request("late", &"Push it"));
        assert_ne!(late, record.name_request("late", &"Merge it"));
    }
}
