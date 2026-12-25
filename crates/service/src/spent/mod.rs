mod read;

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufRead as _, BufReader, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use rusqlite::{Connection, OptionalExtension as _, params};
use shed_client::proto::Tokens;

use crate::Error;
use crate::old::files;
use read::{SOURCES, Source, Use};

const FILE: &str = "usage.sqlite";
const DEEP: usize = 5;
const DAY: u64 = 86_400;
const AGAIN_SECS: u64 = 60;
const KEPT_DAYS: u64 = 92;

const TABLES: &str = "
    PRAGMA journal_mode = WAL;
    PRAGMA synchronous = NORMAL;
    CREATE TABLE IF NOT EXISTS used (id TEXT PRIMARY KEY, day TEXT NOT NULL, agent TEXT NOT NULL,
        model TEXT NOT NULL, input INTEGER NOT NULL, cache_read INTEGER NOT NULL,
        cache_write INTEGER NOT NULL, output INTEGER NOT NULL) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS used_day ON used (day);
    CREATE TABLE IF NOT EXISTS files (path TEXT PRIMARY KEY, agent TEXT NOT NULL, done INTEGER NOT NULL)
        WITHOUT ROWID;
";

/// What a model used in one day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spent {
    pub day: String,
    pub agent: String,
    pub model: String,
    pub tokens: Tokens,
}

/// The use of models, read from what agents write down.
pub struct Ledger {
    file: PathBuf,
    busy: AtomicBool,
    read: AtomicU64,
    trouble: Mutex<Option<String>>,
}

fn connect(file: &Path) -> Result<Connection, Error> {
    let db = Connection::open(file)?;
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(db)
}

fn signed(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn day(at: u64) -> String {
    let at = jiff::Timestamp::from_second(signed(at)).unwrap_or_default();
    at.to_zoned(jiff::tz::TimeZone::system()).date().to_string()
}

/// The agents whose use can be counted.
pub fn countable() -> impl Iterator<Item = &'static str> {
    SOURCES.iter().map(|s| s.agent)
}

fn fresh(source: &Source, path: &Path, done: u64, since: u64) -> Result<(u64, Vec<Use>), Error> {
    let mut file = File::open(path)?;
    let mut at = if file.metadata()?.len() < done { 0 } else { done };
    file.seek(SeekFrom::Start(at))?;
    let (mut lines, mut line, mut found) = (BufReader::new(file), Vec::new(), Vec::new());
    loop {
        line.clear();
        let size = lines.read_until(b'\n', &mut line)?;
        if size == 0 || !line.ends_with(b"\n") {
            return Ok((at, found));
        }
        at = at.saturating_add(u64::try_from(size).unwrap_or(0));
        if !line.windows(source.mark.len()).any(|w| w == source.mark) {
            continue;
        }
        let used = serde_json::from_slice(&line).ok().and_then(|v| (source.read)(&v));
        found.extend(used.filter(|u| u.at >= since));
    }
}

impl Ledger {
    pub fn new(data: &Path) -> Result<Self, Error> {
        let file = data.join(FILE);
        connect(&file)?.execute_batch(TABLES)?;
        Ok(Self {
            file,
            busy: AtomicBool::new(false),
            read: AtomicU64::new(0),
            trouble: Mutex::default(),
        })
    }

    pub fn busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }

    /// Why the last reading failed, if it did.
    pub fn trouble(&self) -> Option<String> {
        self.trouble.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn follow(db: &mut Connection, source: &Source, home: &Path, since: u64) -> Result<(), Error> {
        let mut found = Vec::new();
        files(&home.join(source.folder), since, DEEP, "", &mut found);
        for (_, path) in found {
            let name = path.to_string_lossy();
            let done: Option<i64> = db
                .query_row("SELECT done FROM files WHERE path = ?1", [&name], |r| r.get(0))
                .optional()?;
            let done = u64::try_from(done.unwrap_or(0)).unwrap_or(0);
            let Ok((end, used)) = fresh(source, &path, done, since) else {
                continue;
            };
            if end == done {
                continue;
            }
            let tx = db.transaction()?;
            for u in used {
                tx.prepare_cached("REPLACE INTO used VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?
                    .execute(params![
                        u.id,
                        day(u.at),
                        source.agent,
                        u.model,
                        signed(u.tokens.input),
                        signed(u.tokens.cache_read),
                        signed(u.tokens.cache_write),
                        signed(u.tokens.output)
                    ])?;
            }
            tx.execute(
                "REPLACE INTO files VALUES (?1, ?2, ?3)",
                params![name, source.agent, signed(end)],
            )?;
            tx.commit()?;
        }
        Ok(())
    }

    fn catch_up(&self, home: &Path, agents: &BTreeSet<String>, now: u64) -> Result<(), Error> {
        let since = now.saturating_sub(KEPT_DAYS.saturating_mul(DAY));
        let mut db = connect(&self.file)?;
        for source in SOURCES.iter().filter(|s| agents.contains(s.agent)) {
            Self::follow(&mut db, source, home, since)?;
        }
        db.execute("DELETE FROM used WHERE day < ?1", [day(since)])?;
        Ok(())
    }

    /// Claim the next reading when one is due. [`Self::gather`] has to follow.
    pub fn due(&self, now: u64) -> bool {
        let last = self.read.load(Ordering::Acquire);
        now.saturating_sub(last) >= AGAIN_SECS && !self.busy.swap(true, Ordering::AcqRel)
    }

    /// Read again the next time anyone looks.
    pub fn stale(&self) {
        self.read.store(0, Ordering::Release);
    }

    /// Read what `agents` wrote since the last time.
    pub fn gather(&self, home: &Path, agents: &BTreeSet<String>, now: u64) {
        let trouble = self.catch_up(home, agents, now).err().map(|e| e.0);
        *self.trouble.lock().unwrap_or_else(PoisonError::into_inner) = trouble;
        self.read.store(now, Ordering::Release);
        self.busy.store(false, Ordering::Release);
    }

    /// What was used from a day on.
    pub fn since(&self, day: &str) -> Result<Vec<Spent>, Error> {
        let db = connect(&self.file)?;
        let mut query = db.prepare(
            "SELECT day, agent, model, sum(input), sum(cache_read), sum(cache_write), sum(output)
             FROM used WHERE day >= ?1 GROUP BY day, agent, model",
        )?;
        let rows = query.query_map([day], |r| {
            let count = |at| Ok::<_, rusqlite::Error>(u64::try_from(r.get::<_, i64>(at)?).unwrap_or(0));
            Ok(Spent {
                day: r.get(0)?,
                agent: r.get(1)?,
                model: r.get(2)?,
                tokens: Tokens {
                    input: count(3)?,
                    cache_read: count(4)?,
                    cache_write: count(5)?,
                    output: count(6)?,
                },
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Drop everything read from an agent.
    pub fn forget(&self, agent: &str) -> Result<(), Error> {
        let mut db = connect(&self.file)?;
        let tx = db.transaction()?;
        tx.execute("DELETE FROM used WHERE agent = ?1", [agent])?;
        tx.execute("DELETE FROM files WHERE agent = ?1", [agent])?;
        Ok(tx.commit()?)
    }
}
