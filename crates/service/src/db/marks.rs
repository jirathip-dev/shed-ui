use std::collections::BTreeSet;

use serde::{Deserialize, Deserializer, Serialize};
use shed_ui_core::{Status, Thread};

use super::Record;

/// Who asked for a stop that holds the queue.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopBy {
    Person,
    Agent,
    #[default]
    Other,
}

impl StopBy {
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Person => "The person stopped this turn",
            Self::Agent => "Another agent stopped this turn",
            Self::Other => "This turn was stopped",
        }
    }
}

/// The mark that a stop leaves on a thread at the tap. It goes when shed refuses that stop or the turn it is for is over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Asked {
    /// What tells it from every other one. A later one has a higher number.
    pub n: u64,
    pub at: u64,
    /// The turn at the tap. An older mark takes the turn at settlement.
    pub began: Option<u64>,
    /// shed took it, so the turn ends as soon as the agent knows.
    pub taken: bool,
    /// The service stopped it for silence, regardless of the source below.
    pub silence: bool,
    pub by: StopBy,
}

pub(super) fn read<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Asked>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Kept {
        All(Vec<Asked>),
        One(Asked),
        None(()),
    }
    Ok(match Kept::deserialize(from)? {
        Kept::All(all) => all,
        Kept::One(one) => vec![one],
        Kept::None(()) => Vec::new(),
    })
}

/// How a turn ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct End {
    pub failed: bool,
    pub limited: bool,
}

impl Record {
    /// Settle a thread whose task had nothing to say, once it is done.
    pub fn hush(&mut self, before: &Thread, silent: bool) {
        let thread = &mut self.thread;
        if !before.active() || thread.active() || !std::mem::take(&mut self.quiet) {
            return;
        }
        let kept = thread.pinned || thread.watched || before.snoozed.is_some() || !self.held.is_empty();
        if silent && thread.status == Status::Idle && (thread.control || !kept) {
            (thread.settled, thread.unread) = (!thread.control, false);
        }
    }

    /// The last explicit stop still awaiting settlement.
    pub fn stopper(&self) -> Option<StopBy> {
        self.asked.iter().rev().find(|a| !a.silence).map(|a| a.by)
    }

    /// Whether every stop it is marked with was meant for a turn before this one.
    pub fn awaits_earlier_stop(&self) -> bool {
        let earlier = |a: &Asked| a.began.is_some_and(|began| began != self.began);
        !self.asked.is_empty() && self.asked.iter().all(earlier)
    }

    /// The stop that still holds this turn, including a hold saved by an older service.
    pub fn held_stop(&self) -> Option<StopBy> {
        if !self.parked {
            return None;
        }
        match self.last_stop {
            Some((turn, by)) => (turn == self.began).then_some(by),
            None => (self.ties.rested > self.began).then_some(StopBy::Other),
        }
    }

    /// Whether a stop is not known yet to have worked.
    pub fn stop_open(&self) -> bool {
        self.asked.iter().any(|a| !a.taken)
    }

    /// Leave out the marks that say nothing new: of those that wait for no answer any more, the last of each kind says all that the others say.
    pub fn thin_marks(&mut self, flying: &BTreeSet<u64>) {
        let mut last: Vec<Asked> = Vec::new();
        for mark in std::mem::take(&mut self.asked) {
            let same =
                |a: &Asked| (a.silence, a.by, a.taken) == (mark.silence, mark.by, mark.taken) && !flying.contains(&a.n);
            if !flying.contains(&mark.n) {
                last.retain(|a| !same(a));
            }
            last.push(mark);
        }
        self.asked = last;
    }

    pub fn next_asking(&mut self) -> u64 {
        self.asking += 1;
        self.asking
    }

    /// End its turn in this state, and settle the stops it is marked with unless an answer is still awaited. Nothing else ends a turn. Returns whether everything that waits has to stay.
    pub fn ends(&mut self, status: Status, awaits: bool) -> bool {
        self.questions.clear();
        (self.thread.status, self.thread.working_since) = (status, None);
        !awaits && self.end_marks()
    }

    /// Take the marks away since the turn they are for is over. Unless shed had taken an explicit stop, that counts as if it had now. Returns whether it did.
    pub fn end_marks(&mut self) -> bool {
        let rests = self.asked.iter().any(|a| !a.taken && !a.silence);
        for mark in std::mem::take(&mut self.asked) {
            let [explicit, any] = &mut self.ended;
            if !mark.silence && mark.n >= *explicit {
                *explicit = mark.n;
                self.last_stop = Some((mark.began.unwrap_or(self.began), mark.by));
            }
            *any = (*any).max(mark.n);
        }
        if rests {
            self.rest();
        }
        rests
    }

    /// Settle the stops that had no answer as the service stopped, in a turn that is over. Returns whether there were any.
    pub fn unanswered(&mut self) -> bool {
        let over = !self.asked.is_empty() && !self.thread.status.busy();
        if over {
            self.end_marks();
        }
        over
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_stops_leave_one_mark_of_each_kind_and_every_one_that_is_awaited() {
        let mut record = Record::default();
        let stop = |n, silence, taken| Asked {
            n,
            taken,
            silence,
            ..Asked::default()
        };
        let awaited = BTreeSet::from([2]);
        for n in 1..=9 {
            record.asked.push(stop(n, n > 4, n == 3));
        }
        record.thin_marks(&awaited);
        let left: Vec<u64> = record.asked.iter().map(|a| a.n).collect();
        assert_eq!(left, [2, 3, 4, 9]);
        assert!(record.ends(Status::Idle, false) && record.asked.is_empty());
        assert_eq!(record.ended, [4, 9]);
    }

    #[test]
    fn an_agents_stop_keeps_its_source_before_and_after_the_answer() {
        let saved =
            |record: &Record| -> Record { serde_json::from_str(&serde_json::to_string(record).unwrap()).unwrap() };
        let mut record = Record::default();
        record.asked.push(Asked {
            by: StopBy::Agent,
            began: Some(record.began),
            n: 7,
            ..Asked::default()
        });
        let mut again = saved(&record);
        assert_eq!(again.asked, record.asked);
        assert_eq!(again.stopper(), Some(StopBy::Agent));
        assert!(again.end_marks());
        let mut ended = saved(&again);
        assert_eq!(ended.held_stop(), Some(StopBy::Agent));
        ended.go_on();
        assert_eq!(ended.held_stop(), None);
    }

    #[test]
    fn the_mark_of_an_older_service_is_read_as_one_that_had_no_answer() {
        let read = |asked: &str| -> Record {
            let text = format!(r#"{{"thread": {{"status": "working"}}, "asked": {asked}}}"#);
            serde_json::from_str(&text).unwrap()
        };
        assert_eq!(read("null").asked, []);
        let mut one = read(r#"{"at": 5, "silence": false}"#);
        assert_eq!(one.stopper(), Some(StopBy::Other));
        assert!(one.asked.len() == 1 && one.stop_open() && !one.unanswered());
        let again: Record = serde_json::from_str(&serde_json::to_string(&one).unwrap()).unwrap();
        assert_eq!(again.asked, one.asked);
        one.thread.status = Status::Idle;
        one.began = 9;
        assert!(one.unanswered() && one.parked && one.asked.is_empty());
        assert_eq!(one.held_stop(), Some(StopBy::Other));
    }
}
