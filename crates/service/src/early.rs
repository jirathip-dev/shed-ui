use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shed_client::proto::EventKind;
use shed_ui_core::{Body, Item};

use crate::auth::hash_bytes;
use crate::fold::Fold;
use crate::hub::Live;
use crate::now;

/// The number that what is said here goes on from while the start is away.
pub const ROOM: u64 = 1_000_000;
const LAST: u64 = 4 << 10;
const MISSING: &str =
    "The start of this conversation cannot be read right now. It is shown here again once its file is back";

fn marked(bytes: &[u8]) -> String {
    hash_bytes(bytes).chars().take(16).collect()
}

/// The start of a conversation from outside: its file, how far it goes and whether it went on here since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Known")]
pub struct Start {
    file: String,
    until: Option<Until>,
    went_on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Until {
    length: u64,
    mark: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Known {
    File(String),
    Start {
        file: String,
        until: Option<Until>,
        went_on: bool,
    },
}

impl From<Known> for Start {
    fn from(known: Known) -> Self {
        let (file, until, went_on) = match known {
            Known::File(file) => (file, None, false),
            Known::Start { file, until, went_on } => (file, until, went_on),
        };
        Self { file, until, went_on }
    }
}

impl Start {
    /// All that a file holds now.
    pub fn of(file: &Path) -> Self {
        Self {
            file: file.display().to_string(),
            until: ends(file),
            went_on: false,
        }
    }

    /// Note that a turn began here.
    pub const fn goes_on(&mut self) {
        self.went_on = true;
    }

    fn read(&self, at: u64, newer: Option<u64>) -> Option<Vec<Item>> {
        let bytes = std::fs::read(&self.file).ok()?;
        if let Some(until) = &self.until {
            return read(first_part(&bytes, until)?, at);
        }
        let mut early = read(&bytes, at)?;
        if !self.went_on {
            return Some(early);
        }
        let newer = newer?;
        early.retain(|i| i.id < newer);
        Some(early).filter(|e| e.last().is_some_and(|last| last.id + 1 == newer))
    }
}

fn ends(file: &Path) -> Option<Until> {
    let mut file = File::open(file).ok()?;
    let length = file.metadata().ok().map(|m| m.len()).filter(|length| *length > 0)?;
    let mut last = Vec::new();
    file.seek(SeekFrom::Start(length.saturating_sub(LAST))).ok()?;
    file.take(length.min(LAST)).read_to_end(&mut last).ok()?;
    let mark = marked(&last);
    Some(Until { length, mark })
}

fn first_part<'a>(bytes: &'a [u8], until: &Until) -> Option<&'a [u8]> {
    let length = usize::try_from(until.length).ok()?;
    let (part, rest) = bytes.split_at_checked(length)?;
    let last = part.get(length.saturating_sub(usize::try_from(LAST).ok()?)..)?;
    let more = if part.ends_with(b"\n") {
        0
    } else {
        rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len())
    };
    (marked(last) == until.mark).then(|| bytes.get(..length + more))?
}

fn read(bytes: &[u8], at: u64) -> Option<Vec<Item>> {
    let mut fold = Fold::new(Vec::new(), None);
    for line in bytes.split(|b| *b == b'\n').filter(|l| !l.trim_ascii().is_empty()) {
        let value: Value = serde_json::from_slice(line).ok()?;
        if let Ok(kind) = serde_json::from_value::<EventKind>(value) {
            fold.apply(&kind, at);
        }
    }
    Some(fold.items).filter(|items| !items.is_empty())
}

fn missing(item: &Item) -> bool {
    matches!(&item.body, Body::Note { text } if text == MISSING)
}

impl Live {
    /// Forget what is loaded when the start is still away, to look for it again. Not while something is under way.
    pub fn look_again(&mut self) {
        if self.record.start.is_some() && !self.dirty && !self.record.thread.status.busy() {
            self.fold = None;
        }
    }

    /// Put the start of a conversation from outside before its entries, or say that its file cannot be read now.
    pub fn bring_in(&mut self, items: &mut Vec<Item>) {
        let newer = items.iter().find(|i| !missing(i)).map(|i| i.id);
        let start = self.record.start.as_ref();
        let Some(early) = start.and_then(|s| s.read(self.record.thread.created, newer)) else {
            let at = items.first().map_or(ROOM, |first| first.id.saturating_sub(1));
            if at > 0 && !items.first().is_some_and(missing) {
                let body = Body::Note { text: MISSING.into() };
                let note = Item {
                    id: at,
                    at: now(),
                    body,
                };
                items.insert(0, note.clone());
                self.owe(vec![note]);
            }
            return;
        };
        let told = items.first().filter(|i| missing(i)).map(|i| i.id);
        items.retain(|i| Some(i.id) != told);
        self.found = told;
        self.gone.extend(told.filter(|id| !early.iter().any(|i| i.id == *id)));
        self.record.start = None;
        self.owe(early.clone());
        items.splice(0..0, early);
    }
}
