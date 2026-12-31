use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use shed_ui_core::{Status, Thread};

use super::news::{Kind, Line};
use crate::db::{Held, News};
use crate::now;

const MOST: usize = 200;
const TOGETHER: usize = 50;

/// Everything the service keeps for the control thread, in one place. It is saved whole, together with what else changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ledger {
    pub wishes: Wishes,
    /// Which thread is in charge, and what it knows as such.
    pub charge: Option<Charge>,
    /// The news that no control thread has yet, the oldest first. A copy of the record shares it.
    #[serde(serialize_with = "write", deserialize_with = "read")]
    pub lines: Arc<Vec<Line>>,
    last: u64,
    keeps: bool,
}

fn write<S: Serializer>(lines: &Arc<Vec<Line>>, to: S) -> Result<S::Ok, S::Error> {
    lines.as_slice().serialize(to)
}

fn read<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<Vec<Line>>, D::Error> {
    Vec::deserialize(from).map(Arc::new)
}

/// What the person wants of the control thread, whichever that is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wishes {
    /// In their words.
    pub rules: String,
    /// The news it may have.
    pub news: BTreeSet<Kind>,
    /// How many minutes lie between two messages with news, at least.
    pub every: u64,
}

impl Default for Wishes {
    fn default() -> Self {
        Self {
            rules: String::new(),
            news: Kind::all(),
            every: 5,
        }
    }
}

/// The thread in charge.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Charge {
    pub thread: String,
    /// What it wrote down for itself.
    pub note: String,
    /// The news it wants of those it may have; none: all of them.
    pub wants: Option<BTreeSet<Kind>>,
    /// The threads it wants no news of.
    pub muted: BTreeSet<String>,
    pub(super) last: u64,
    pub(super) told: bool,
    pub(super) briefed: String,
    /// Until when the person is taken to write to it.
    pub writes: u64,
    pub(super) closing: Closing,
    chosen: Vec<u64>,
    sent: Option<Sent>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Sent {
    text: String,
    lines: Vec<u64>,
    briefed: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Closing {
    pub asked: Option<u64>,
    pub noted: bool,
    /// How the turn ended that was asked for the note.
    pub ended: Option<bool>,
    /// Something else was said since.
    pub talked: bool,
    pub missed: u8,
    pub again: u64,
}

impl Charge {
    const TRIES: u8 = 2;

    /// Whether it did not write its note in time, so that only the person can start it over.
    pub const fn gave_up(&self) -> bool {
        self.closing.missed >= Self::TRIES
    }

    /// Keep what it wrote down. In the turn that was asked for it, that is what a full session waits for.
    pub fn write(&mut self, note: String) {
        self.note = note;
        self.closing.noted |= self.closing.asked.is_some() && self.closing.ended.is_none();
    }
}

impl Ledger {
    /// An empty one whose numbers were never used, for when the old one cannot be read.
    pub fn anew() -> Self {
        Self {
            last: crate::moment(),
            keeps: true,
            ..Self::default()
        }
    }

    pub fn in_charge(&self, thread: &str) -> bool {
        self.charge.as_ref().is_some_and(|c| c.thread == thread)
    }

    fn of(&mut self, thread: &str) -> Option<&mut Charge> {
        self.charge.as_mut().filter(|c| c.thread == thread)
    }

    fn wants(&self, line: &Line) -> bool {
        let suits = |charge: &Charge| {
            let wants = charge.wants.as_ref().is_none_or(|w| w.contains(&line.kind));
            wants && !charge.muted.contains(&line.top) && line.top != charge.thread
        };
        let keeps = self.keeps || self.charge.is_some();
        keeps && self.wishes.news.contains(&line.kind) && self.charge.as_ref().is_none_or(suits)
    }

    /// Put a line on the list, under a number that no other line ever had or gets.
    pub fn add(&mut self, line: Line) {
        if self.wants(&line) {
            self.last += 1;
            Arc::make_mut(&mut self.lines).push(Line { id: self.last, ..line });
            while self.lines.len() > MOST && self.shorten() {}
        }
    }

    fn shorten(&mut self) -> bool {
        let charge = self.charge.as_ref();
        let chosen: &[u64] = charge.map_or(&[], |c| &c.chosen);
        let sent = charge.and_then(|c| c.sent.as_ref());
        let sent: &[u64] = sent.map_or(&[], |s| &s.lines);
        let free = |l: &&Line| !sent.contains(&l.id) && !chosen.contains(&l.id);
        let done = self.lines.iter().filter(free).filter(|l| l.kind == Kind::Done);
        let done: Vec<u64> = done.map(|l| l.id).take(TOGETHER).collect();
        if done.len() > 1 {
            self.together(&done, |last| Line {
                thread: String::new(),
                top: String::new(),
                ..last
            });
            return true;
        }
        let mut same: BTreeMap<(&str, Option<&String>, Kind), Vec<u64>> = BTreeMap::new();
        let again = self.lines.iter().filter(free);
        for line in again.filter(|l| matches!(l.kind, Kind::Fails | Kind::Limit)) {
            same.entry((&line.thread, line.far.as_ref().map(|n| &n.helper), line.kind))
                .or_default()
                .push(line.id);
        }
        let most = same.into_values().max_by_key(Vec::len).filter(|ids| ids.len() > 1);
        most.is_some_and(|ids| {
            self.together(&ids, |last| last);
            true
        })
    }

    fn together(&mut self, ids: &[u64], shape: impl FnOnce(Line) -> Line) {
        let mut lines = Arc::unwrap_or_clone(std::mem::take(&mut self.lines));
        let at = lines.iter().position(|l| ids.contains(&l.id)).unwrap_or(0);
        let gone: Vec<Line> = lines.extract_if(.., |l| ids.contains(&l.id)).collect();
        let times = gone.iter().map(|l| l.times.max(1)).sum();
        if let Some(last) = gone.into_iter().next_back() {
            self.last += 1;
            let whole = Line {
                id: self.last,
                times,
                ..shape(last)
            };
            lines.insert(at, whole);
        }
        self.lines = Arc::new(lines);
    }

    /// Leave nothing on the list that is not wanted any more, so that it does not come later either.
    pub fn tidy(&mut self) {
        if self.lines.iter().any(|l| !self.wants(l)) {
            let lines = self.lines.iter().filter(|l| self.wants(l));
            self.lines = Arc::new(lines.cloned().collect());
        }
    }

    /// Put a thread in charge, or none. It gets the news that nobody has yet.
    pub fn appoint(&mut self, thread: Option<&str>) {
        self.keeps |= thread.is_some();
        self.charge = thread.map(|id| Charge {
            thread: id.to_owned(),
            ..Charge::default()
        });
        self.tidy();
    }

    /// Follow a change of a thread: one that left the list is not in charge any more, a turn that was asked for the note ends once, and another session has to hear and write everything again.
    pub fn sees(&mut self, was: &Thread, now: &mut Thread) {
        if self.in_charge(&now.id) && !now.control {
            self.charge = None;
        }
        now.control = self.in_charge(&now.id);
        if was.session.is_some()
            && was.session != now.session
            && let Some(charge) = self.of(&now.id)
        {
            charge.closing = Closing::default();
            if now.session.is_none() {
                charge.briefed.clear();
            }
        }
        if was.active()
            && !now.active()
            && let Some(charge) = self.of(&now.id).filter(|c| c.closing.asked.is_some())
        {
            let well = now.status == Status::Idle && now.finished.is_some();
            charge.closing.ended.get_or_insert(well);
        }
    }

    /// Let go of all that is about a thread that is deleted.
    pub fn forget(&mut self, thread: &str) {
        self.charge.take_if(|c| c.thread == thread);
        if self.lines.iter().any(|l| l.thread == thread) {
            Arc::make_mut(&mut self.lines).retain(|l| l.thread != thread);
        }
    }

    /// Let go of all that agents did on computers that may not be watched any more.
    pub fn follow_links(&mut self, watched: &BTreeSet<String>) {
        let gone = |l: &Line| l.far.as_ref().is_some_and(|w| !watched.contains(&w.computer));
        if self.lines.iter().any(gone) {
            Arc::make_mut(&mut self.lines).retain(|l| !gone(l));
        }
    }

    /// Note that a turn begins, and whether it is one for news, whatever goes into it later.
    pub fn starts(&mut self, thread: &str, prompt: &Held) {
        if let Some(charge) = self.of(thread) {
            charge.told = prompt.news.is_some() || prompt.wakes();
        }
        self.begins(thread, prompt);
    }

    /// Note that a turn begins, or that something goes into the one that runs.
    pub fn begins(&mut self, thread: &str, prompt: &Held) {
        let Some(charge) = self.of(thread) else { return };
        if prompt.news == Some(News::Closing) {
            let Closing { missed, again, .. } = charge.closing;
            charge.closing = Closing {
                asked: Some(now()),
                missed,
                again,
                ..Closing::default()
            };
            return;
        }
        charge.closing.talked = true;
        if let Some(News::Lines(lines)) = &prompt.news {
            charge.chosen.clone_from(lines);
            charge.last = now();
        }
    }

    /// Note what is about to be handed to its agent.
    pub fn hands_over(&mut self, thread: &str, text: &str, prompt: &Held, briefed: Option<String>) {
        if let Some(charge) = self.of(thread) {
            charge.sent = Some(Sent {
                text: text.to_owned(),
                lines: match &prompt.news {
                    Some(News::Lines(lines)) => lines.clone(),
                    _ => Vec::new(),
                },
                briefed,
            });
        }
    }

    /// Take off the list what its agent surely has: shed confirmed that message, or a turn began with it. Returns whether that changed something.
    pub fn got(&mut self, thread: &str, text: &str) -> bool {
        let sent = self
            .of(thread)
            .and_then(|c| c.sent.take_if(|s| s.text.trim() == text.trim()));
        let Some(sent) = sent else { return false };
        if !sent.lines.is_empty() {
            Arc::make_mut(&mut self.lines).retain(|l| !sent.lines.contains(&l.id));
        }
        if let (Some(charge), Some(briefed)) = (&mut self.charge, sent.briefed) {
            charge.briefed = briefed;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(thread: &str, kind: Kind, why: &str) -> Line {
        Line {
            id: 0,
            thread: thread.into(),
            top: thread.into(),
            kind,
            at: 0,
            card: None,
            why: why.into(),
            times: 0,
            far: None,
        }
    }

    fn counted(ledger: &Ledger, kind: Kind) -> Vec<u32> {
        let all = ledger.lines.iter().filter(|l| l.kind == kind);
        all.map(|l| l.times.max(1)).collect()
    }

    #[test]
    fn a_message_under_way_keeps_its_lines_when_a_long_list_is_put_together() {
        let mut ledger = Ledger::default();
        ledger.appoint(Some("c"));
        (0..20).for_each(|_| ledger.add(line("a", Kind::Done, "")));
        let lines: Vec<u64> = ledger.lines.iter().map(|l| l.id).collect();
        let prompt = Held {
            news: Some(News::Lines(lines.clone())),
            ..Held::default()
        };
        ledger.hands_over("c", "News", &prompt, None);
        (0..400).for_each(|_| ledger.add(line("b", Kind::Done, "")));
        assert!(ledger.lines.len() <= MOST);
        assert!(lines.iter().all(|id| ledger.lines.iter().any(|l| l.id == *id)));
        assert!(ledger.got("c", "News"));
        assert_eq!(counted(&ledger, Kind::Done).iter().sum::<u32>(), 400);
        let mut ids: Vec<u64> = ledger.lines.iter().map(|l| l.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), ledger.lines.len());
        assert!(ids.iter().all(|id| *id > 20));
    }

    #[test]
    fn what_is_chosen_for_a_message_is_not_put_together_before_that_goes_out() {
        let mut ledger = Ledger::default();
        ledger.appoint(Some("c"));
        (0..3).for_each(|n| ledger.add(line("a", Kind::Fails, &n.to_string())));
        let lines: Vec<u64> = ledger.lines.iter().map(|l| l.id).collect();
        let prompt = Held {
            news: Some(News::Lines(lines)),
            ..Held::default()
        };
        ledger.begins("c", &prompt);
        (0..MOST).for_each(|n| ledger.add(line(&n.to_string(), Kind::Asks, "")));
        ledger.hands_over("c", "News", &prompt, None);
        assert!(ledger.got("c", "News"));
        assert_eq!(counted(&ledger, Kind::Fails), [0; 0]);
    }

    #[test]
    fn failures_of_one_thread_are_counted_and_questions_stay_apart() {
        let mut ledger = Ledger::default();
        ledger.appoint(Some("c"));
        ledger.add(line("a", Kind::Fails, "first"));
        for n in 0..MOST {
            ledger.add(line("b", Kind::Fails, &n.to_string()));
            ledger.add(line("a", Kind::Asks, &n.to_string()));
        }
        assert_eq!(counted(&ledger, Kind::Asks).len(), MOST);
        let fails = counted(&ledger, Kind::Fails);
        assert_eq!(usize::try_from(fails.iter().sum::<u32>()).unwrap(), MOST + 1);
        assert!(fails.len() < 4, "{fails:?}");
        assert!(ledger.lines.iter().any(|l| l.why == "first"));
        let last = ledger.lines.iter().rev().find(|l| l.kind == Kind::Fails).unwrap();
        assert_eq!(last.why, (MOST - 1).to_string());
    }
}
