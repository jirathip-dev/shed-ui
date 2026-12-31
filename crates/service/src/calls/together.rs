use jiff::Timestamp;
use jiff::tz::TimeZone;
use shed_ui_core::fmt;

use crate::Error;
use crate::db::{Held, Record, Right};
use crate::hub::World;

const LONGEST: usize = 100_000;
const TITLE: usize = 80;
const INTRO: &str = "These messages of other agents came while you worked, the oldest first. Read them all before you act: a \
                     later one can change an earlier one.";

fn may_join(held: &Held) -> bool {
    held.link.is_none() && held.agent().is_some() && !held.by_hand && !held.rests && !held.keeps_out()
}

impl Record {
    fn together(&self) -> Vec<usize> {
        let Some(first) = self.goes_on().filter(|at| self.held.get(*at).is_some_and(may_join)) else {
            return Vec::new();
        };
        let (mut all, mut left, mut long, mut full) = (Vec::new(), Vec::<&Held>::new(), 0, false);
        for (at, held) in self.held.iter().enumerate() {
            let goes = at >= first && may_join(held) && !left.iter().any(|l| held.follows(l));
            full |= goes && !all.is_empty() && long + held.text.len() > LONGEST;
            if goes && !full {
                long += held.text.len();
                all.push(at);
            } else {
                left.push(held);
            }
        }
        all
    }
}

fn clock(at: u64) -> String {
    let at = i64::try_from(at).ok().and_then(|at| Timestamp::from_second(at).ok());
    at.map_or_else(String::new, |at| {
        at.to_zoned(TimeZone::system()).strftime(", %-d %b, %H:%M").to_string()
    })
}

impl World {
    pub(super) fn named(&self, held: &Held) -> Held {
        Held {
            text: self.headed(held),
            all: held.by.clone().into_iter().collect(),
            ..held.clone()
        }
    }

    fn headed(&self, held: &Held) -> String {
        if !held.all.is_empty() {
            return held.text.clone();
        }
        let id = held.agent().unwrap_or_default();
        let who = match self.thread(id) {
            Ok(thread) if thread.control => "The control thread".to_owned(),
            Ok(thread) => format!("\u{201c}{}\u{201d}", fmt::plain(&thread.title, TITLE)),
            Err(_) => "A thread that is gone".to_owned(),
        };
        format!("**{who} (thread {id}){}**\n\n{}", clock(held.came()), held.text.trim())
    }

    pub(super) fn put_together(&mut self, id: &str) -> Result<bool, Error> {
        let record = &self.live(id)?.record;
        let places = record.together();
        let Some(first) = places.first().copied() else {
            return Ok(false);
        };
        let mut parts: Vec<Held> = places.iter().filter_map(|at| record.held.get(*at)).cloned().collect();
        parts.sort_by_key(Held::first_key);
        let mut told: Vec<String> = parts.iter().map(|p| self.headed(p)).collect();
        if told.len() > 1 {
            told.insert(0, INTRO.to_owned());
        }
        let whole = Held {
            right: if parts.iter().any(Held::asks) {
                Right::Asks
            } else {
                Right::Full
            },
            all: parts.iter().filter_map(|p| p.by.clone()).collect(),
            ..Held::new(told.join("\n\n"), parts.iter().flat_map(|p| p.files.clone()).collect()).sent_by_agents()
        };
        self.keep(id, |r| {
            r.held.retain(|h| parts.iter().all(|p| !p.is(h)));
            r.held.insert(first.min(r.held.len()), whole);
        })?;
        Ok(true)
    }

    /// How many messages of a sender wait in a thread.
    pub fn waiting_of(&self, id: &str, sender: &str) -> usize {
        let held = self.threads.get(id).map(|l| l.record.held.iter());
        let senders = held.into_iter().flatten().flat_map(Held::senders);
        senders.filter(|s| *s == sender).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(by: &str, text: &str) -> Held {
        Held::new(text.into(), Vec::new()).sent_by(by.into())
    }

    fn places(held: Vec<Held>) -> Vec<usize> {
        let record = Record {
            held,
            due: true,
            ..Record::default()
        };
        record.together()
    }

    #[test]
    fn only_messages_of_agents_that_may_go_now_go_together() {
        let person = || Held::new("me".into(), Vec::new());
        let [a, b, a2] = [("agent a", "1"), ("agent b", "2"), ("agent a", "3")].map(|(by, text)| from(by, text));
        assert_eq!(places(vec![a.clone(), person(), b.clone(), a2.clone()]), [0, 2, 3]);
        assert_eq!(
            places(vec![person(), a.clone(), b.clone()]),
            [0; 0],
            "the person goes first"
        );
        assert_eq!(places(vec![a.clone(), person()]), [0], "one goes alone");
        let others = ["task 1", "app 1", "computer 1", "helpers"].map(|by| from(by, "x"));
        assert_eq!(places([vec![a.clone()], others.to_vec()].concat()), [0]);
        let rests = Held { rests: true, ..a };
        assert_eq!(
            places(vec![rests, b.clone(), a2.clone()]),
            [1],
            "a later one never passes"
        );
        let command = from("agent a", "/compact");
        assert_eq!(places(vec![b.clone(), command, a2, from("agent c", "4")]), [0, 3]);
        let long = from("agent c", &"x".repeat(LONGEST));
        assert_eq!(
            places(vec![b.clone(), long.clone(), from("agent d", "5")]),
            [0],
            "none passes one that is too long"
        );
        assert_eq!(places(vec![long, b]), [0]);
    }

    #[test]
    fn what_went_together_keeps_the_order_of_each_sender() {
        let whole = Held {
            all: vec!["agent a".into(), "agent b".into()],
            ..Held::new("both".into(), Vec::new()).sent_by_agents()
        };
        assert!(from("agent a", "later").follows(&whole) && from("agent b", "later").follows(&whole));
        assert!(!from("agent c", "later").follows(&whole) && !Held::default().follows(&whole));
        let text = serde_json::to_string(&whole).unwrap();
        let read: Held = serde_json::from_str(&text).unwrap();
        assert_eq!(read, whole);
        assert!(!serde_json::to_string(&Held::default()).unwrap().contains("all"));
    }
}
