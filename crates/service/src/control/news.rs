use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use shed_ui_core::deed::EARLY;
use shed_ui_core::home::plain;
use shed_ui_core::shelf::top;
use shed_ui_core::{Approval, Status, Thread};

use crate::auth::hash;
use crate::db::Record;
use crate::far::Word;
use crate::hub::{Live, World};
use crate::now;

const LONG: usize = 200;
const AT_ONCE: usize = 20;

/// What the control thread can hear of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Fails,
    Limit,
    Done,
    #[serde(other)]
    Asks,
}

impl Kind {
    /// Each with its id and its words on the page.
    pub const ALL: [(Self, &str, &str); 4] = [
        (Self::Fails, "fails", "A thread failed"),
        (Self::Asks, "asks", "A thread needs you"),
        (Self::Limit, "limit", "A thread reached its usage limit"),
        (Self::Done, "done", "A thread is done"),
    ];

    pub fn all() -> BTreeSet<Self> {
        Self::ALL.iter().map(|(kind, ..)| *kind).collect()
    }

    pub fn named(id: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, i, _)| *i == id).map(|(kind, ..)| *kind)
    }
}

/// Something that happened to a thread, until the control thread has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// Its number; 0 until it is saved.
    pub id: u64,
    pub thread: String,
    /// The thread of the lists where that shows.
    pub top: String,
    pub kind: Kind,
    /// Since when the thread stands that way.
    pub at: u64,
    /// The request to the person, by what tells it from every other one.
    pub card: Option<String>,
    pub why: String,
    /// For how many it stands, when a long list was put together; 0 for one.
    #[serde(default)]
    pub times: u32,
    /// What it tells of an agent on another computer that works for the thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub far: Option<Word>,
}

impl Line {
    /// The line for something that happened to an agent elsewhere.
    pub fn from_afar(thread: &str, top: &str, word: Word) -> Option<Self> {
        Some(Self {
            id: 0,
            thread: thread.to_owned(),
            top: top.to_owned(),
            kind: word.entry.what.kind()?,
            at: now(),
            card: None,
            why: String::new(),
            times: 0,
            far: Some(word),
        })
    }
}

fn mark(card: &Approval) -> String {
    hash(&format!("{}\n{}\n{}", card.id, card.tool, card.detail))
}

fn cards<'a>(record: &'a Record, live: Option<&'a Live>) -> impl Iterator<Item = &'a Approval> {
    record.approval.iter().chain(live.into_iter().flat_map(Live::forms))
}

struct Found {
    kind: Kind,
    at: u64,
    card: Option<String>,
    why: String,
}

const fn found(kind: Kind, at: u64, why: String) -> Found {
    Found {
        kind,
        at,
        card: None,
        why,
    }
}

fn asked(record: &Record, open: &[&Approval]) -> Vec<Found> {
    let (thread, known) = (&record.thread, &record.called);
    if thread.status != Status::Approval || thread.archived || thread.moved.is_some() {
        return Vec::new();
    }
    let new = |card: &&Approval| Some((mark(card), card.heading().to_owned())).filter(|(m, _)| !known.contains(m));
    let found = |(card, why)| Found {
        kind: Kind::Asks,
        at: thread.stood.unwrap_or(thread.updated),
        card: Some(card),
        why,
    };
    open.iter().filter_map(new).map(found).collect()
}

fn happened(was: &Thread, record: &Record, open: &[&Approval]) -> Option<Found> {
    let thread = &record.thread;
    if thread.archived || thread.moved.is_some() {
        return None;
    }
    let stood = thread.stood.unwrap_or(thread.updated);
    let turned = |to: Status| thread.status == to && was.status != to;
    if turned(Status::Failed) {
        let why = thread.error.clone().unwrap_or_default();
        return (why != EARLY).then(|| found(Kind::Fails, stood, why));
    }
    if thread.status == Status::Approval {
        let bare = turned(Status::Approval) && open.is_empty();
        return bare.then(|| found(Kind::Asks, stood, String::new()));
    }
    if let Some(limit) = thread.limit.as_ref().filter(|_| was.limit.is_none()) {
        return Some(found(Kind::Limit, limit.since, String::new()));
    }
    if let Some(at) = thread.unsent.filter(|_| was.unsent.is_none()) {
        return Some(found(Kind::Asks, at, "A message waits".into()));
    }
    let ended = was.status.busy() && thread.status == Status::Idle && !thread.settled && thread.parent.is_none();
    let finished = thread.finished.filter(|_| ended);
    finished.map(|at| found(Kind::Done, at, String::new()))
}

fn told(line: &Line, of: &Live, last: bool) -> String {
    let thread = &of.record.thread;
    if let Some(word) = &line.far {
        return word.for_control(&of.record);
    }
    let because = if line.why.is_empty() {
        String::new()
    } else {
        format!(": {}", line.why)
    };
    let open = |card: &String| last && cards(&of.record, Some(of)).any(|c| mark(c) == *card);
    let stands = match &line.card {
        Some(card) => thread.status == Status::Approval && open(card),
        None => thread.unsent == Some(line.at) || (thread.status == Status::Approval && thread.stood == Some(line.at)),
    };
    match line.kind {
        Kind::Fails if thread.status == Status::Failed && thread.stood == Some(line.at) => format!("failed{because}"),
        Kind::Fails => format!("failed, but that is over{because}"),
        Kind::Asks if stands => format!("needs the person{because}"),
        Kind::Asks => format!("needed the person, but that is over{because}"),
        Kind::Limit => match thread.limit.as_ref().filter(|l| l.since == line.at) {
            Some(limit) if limit.resume.is_some() => "reached its usage limit and goes on by itself later".into(),
            Some(_) => "reached its usage limit and waits for the person".into(),
            None => "reached its usage limit, but that is over".into(),
        },
        Kind::Done if thread.finished != Some(line.at) || thread.status != Status::Idle => {
            "was done, and something new came since".into()
        }
        Kind::Done if thread.settled => "is done, and settled already".into(),
        Kind::Done => "is done".into(),
    }
}

impl World {
    pub(crate) fn top_of<'a>(&'a self, thread: &'a Thread) -> &'a Thread {
        top(thread, |id| self.thread(id).ok())
    }

    /// Whether anything that belongs to a thread works, such as a helper.
    pub fn works_under(&self, id: &str) -> bool {
        let threads = self.threads.values().map(|l| &l.record.thread);
        let mut below = threads.filter(|t| t.status.busy() && t.id != id);
        below.any(|t| self.top_of(t).id == id)
    }

    /// The news in what happened to a thread since `was`.
    pub fn notice(&self, was: &Thread, record: &mut Record) -> Vec<Line> {
        let own = self.threads.get(&record.thread.id);
        let open: Vec<&Approval> = cards(record, own).collect();
        let mut all = asked(record, &open);
        all.extend(happened(was, record, &open));
        let asks = all.iter().any(|found| found.kind == Kind::Asks);
        let marks: Vec<String> = open.into_iter().map(mark).collect();
        let thread = &record.thread;
        let other = was.session.as_ref().is_some_and(|s| thread.session.as_ref() != Some(s));
        let answered = was.status == Status::Approval && thread.status != Status::Approval;
        if other || answered || (was.status.busy() && !thread.status.busy()) {
            record.called = marks;
        } else {
            let new = marks.into_iter().filter(|m| !record.called.contains(m));
            let new: Vec<String> = new.collect();
            record.called.extend(new);
        }
        record.logs(asks);
        let (thread, top) = (&record.thread, self.top_of(&record.thread));
        let line = |found: Found| Line {
            id: 0,
            thread: thread.id.clone(),
            top: top.id.clone(),
            kind: found.kind,
            at: found.at,
            card: found.card,
            why: plain(&found.why, LONG),
            times: 0,
            far: None,
        };
        all.into_iter().map(line).collect()
    }

    /// Follow a change that was made to a thread in place. Its line waits until the change itself is saved.
    pub fn notice_on(&mut self, id: &str, was: &Thread) {
        let Some(live) = self.threads.get_mut(id) else { return };
        let mut record = std::mem::take(&mut live.record);
        live.record.thread = record.thread.clone();
        let news = self.notice(was, &mut record);
        let before = self.ledger.charge.clone();
        self.ledger.sees(was, &mut record.thread);
        self.unwritten |= self.ledger.charge != before;
        if let Some(live) = self.threads.get_mut(id) {
            live.record = record;
            live.fresh.extend(news);
        }
    }

    /// Forget the questions that these lines say are over, so that the same one is news when it is open again.
    pub fn closes(&mut self, lines: &[u64]) {
        for line in self.ledger.lines.iter().filter(|l| lines.contains(&l.id)) {
            let Some((card, live)) = line.card.as_ref().zip(self.threads.get_mut(&line.thread)) else {
                continue;
            };
            let open = cards(&live.record, Some(live)).any(|c| mark(c) == *card);
            if !open && live.record.called.contains(card) {
                live.record.called.retain(|m| m != card);
                live.dirty = true;
            }
        }
    }

    /// The oldest news that waits, in words and by number.
    pub fn untold(&self) -> (Vec<String>, Vec<u64>) {
        let again = |at: usize, line: &Line| {
            let mut later = self.ledger.lines.iter().skip(at + 1);
            line.card.is_some() && later.any(|l| l.card == line.card && l.thread == line.thread)
        };
        let words = |(at, line): (usize, &Line)| {
            if line.thread.is_empty() {
                let more = format!("- {} more turns of other threads were done before", line.times);
                return Some((more, line.id));
            }
            let (of, top) = (self.threads.get(&line.thread)?, self.thread(&line.top).ok()?);
            let below = if line.top == line.thread { "" } else { "a thread of it " };
            let times = match line.times {
                0 | 1 => String::new(),
                n => format!(", {n} times by now"),
            };
            Some((
                format!("- {}: {below}{}{times}", top.link(), told(line, of, !again(at, line))),
                line.id,
            ))
        };
        self.ledger
            .lines
            .iter()
            .enumerate()
            .filter_map(words)
            .take(AT_ONCE)
            .unzip()
    }
}
