use std::collections::BTreeSet;

use serde::{Deserialize, Deserializer, Serialize};
use shed_ui_core::{Status, Thread};

use super::{Asked, Record};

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

    /// Whether the person asked for one of the stops it is marked with.
    pub fn stopped_by_person(&self) -> bool {
        self.asked.iter().any(|a| !a.silence)
    }

    /// Whether a stop is not known yet to have worked.
    pub fn stop_open(&self) -> bool {
        self.asked.iter().any(|a| !a.taken)
    }

    /// Leave out the marks that say nothing new: of those that wait for no answer any more, the last of each kind says all that the others say.
    pub fn thin_marks(&mut self, flying: &BTreeSet<u64>) {
        let mut last: Vec<Asked> = Vec::new();
        for mark in std::mem::take(&mut self.asked) {
            let same = |a: &Asked| (a.silence, a.taken) == (mark.silence, mark.taken) && !flying.contains(&a.n);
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

    /// Take the marks away since the turn they are for is over. Unless shed had taken the person's stop, that counts as if it had now. Returns whether it did.
    pub fn end_marks(&mut self) -> bool {
        let rests = self.asked.iter().any(|a| !a.taken && !a.silence);
        for mark in std::mem::take(&mut self.asked) {
            let [person, any] = self.ended;
            self.ended = [if mark.silence { person } else { person.max(mark.n) }, any.max(mark.n)];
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
            at: 0,
            taken,
            silence,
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
    fn the_mark_of_an_older_service_is_read_as_one_that_had_no_answer() {
        let read = |asked: &str| -> Record {
            let text = format!(r#"{{"thread": {{"status": "working"}}, "asked": {asked}}}"#);
            serde_json::from_str(&text).unwrap()
        };
        assert_eq!(read("null").asked, []);
        let mut one = read(r#"{"at": 5, "silence": false}"#);
        assert!(one.asked.len() == 1 && one.stop_open() && !one.unanswered());
        let again: Record = serde_json::from_str(&serde_json::to_string(&one).unwrap()).unwrap();
        assert_eq!(again.asked, one.asked);
        one.thread.status = Status::Idle;
        assert!(one.unanswered() && one.parked && one.asked.is_empty());
    }
}
