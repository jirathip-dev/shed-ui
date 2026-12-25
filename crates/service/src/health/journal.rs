use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

const FILE: &str = "service.log";
const LARGEST: u64 = 1_000_000;
const LONGEST: usize = 500;

/// How much a line matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Note,
    Bad,
}

/// What the service did and what went wrong, in a file of its own.
pub struct Journal {
    file: PathBuf,
    writing: Mutex<()>,
}

/// One line of it.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub at: u64,
    pub level: Level,
    pub text: String,
}

fn entry(line: &str) -> Option<Entry> {
    let mut parts = line.splitn(3, ' ');
    let at: jiff::Timestamp = parts.next()?.parse().ok()?;
    let level = match parts.next()? {
        "bad" => Level::Bad,
        _ => Level::Note,
    };
    Some(Entry {
        at: u64::try_from(at.as_second()).ok()?,
        level,
        text: parts.next()?.to_owned(),
    })
}

impl Journal {
    pub fn new(data: &Path) -> Self {
        Self {
            file: data.join(FILE),
            writing: Mutex::default(),
        }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    fn older(&self) -> PathBuf {
        self.file.with_extension("log.1")
    }

    pub fn write(&self, level: Level, text: &str) {
        let one_line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let text: String = one_line.chars().take(LONGEST).collect();
        let level = if level == Level::Bad { "bad" } else { "note" };
        let at = jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ");
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        if std::fs::metadata(&self.file).is_ok_and(|m| m.len() > LARGEST) {
            std::fs::rename(&self.file, self.older()).ok();
        }
        let file = OpenOptions::new().create(true).append(true).open(&self.file);
        file.and_then(|mut f| writeln!(f, "{at} {level} {text}")).ok();
    }

    /// The latest lines, the newest first.
    pub fn latest(&self, most: usize, only_bad: bool) -> Vec<Entry> {
        let read = |path: &Path| std::fs::read_to_string(path).unwrap_or_default();
        let (older, newer) = (read(&self.older()), read(&self.file));
        let all = newer.lines().rev().chain(older.lines().rev()).filter_map(entry);
        all.filter(|e| !only_bad || e.level == Level::Bad).take(most).collect()
    }

    pub fn clear(&self) {
        std::fs::remove_file(&self.file).ok();
        std::fs::remove_file(self.older()).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_line_comes_first_and_an_old_file_still_counts() {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::new(dir.path());
        journal.write(Level::Note, "Started");
        journal.write(Level::Bad, "Two\nlines");
        std::fs::rename(journal.file(), journal.older()).unwrap();
        journal.write(Level::Note, "Third");
        let texts = |bad| -> Vec<String> { journal.latest(9, bad).into_iter().map(|e| e.text).collect() };
        assert_eq!(texts(false), ["Third", "Two lines", "Started"]);
        assert_eq!(texts(true), ["Two lines"]);
        std::fs::write(journal.file(), "x".repeat(1_000_001)).unwrap();
        journal.write(Level::Note, "Fourth");
        assert_eq!(texts(false), ["Fourth"]);
        journal.clear();
        assert_eq!(texts(false), Vec::<String>::new());
    }
}
