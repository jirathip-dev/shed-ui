mod carry;
mod post;
mod reach;
mod speak;
mod stream;
mod watcher;

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};
use tokio::sync::watch;

pub use post::Posts;
pub use speak::{EXTENSION, discover, serve, strange};

use crate::auth::new_id;
use crate::now;

const KEPT: usize = 1_000;

/// What an app from outside can hear of.
pub const KINDS: [(&str, &str); 9] = [
    (
        "thread.run_settled",
        "The agent of a thread stopped working. `outcome` is completed, stopped, limited or failed.",
    ),
    (
        "thread.needs_input",
        "An agent waits for the person to answer a question or allow something.",
    ),
    (
        "thread.input_resolved",
        "What an agent waited for was answered, or it no longer waits.",
    ),
    ("thread.guest_request", "A guest of a shared thread wrote something."),
    (
        "thread.guest_request_resolved",
        "The message of a guest was sent, dismissed, or ended with its link. `outcome` says which.",
    ),
    (
        "pr.watch_wake",
        "A watched pull request changed, and its thread heard about it.",
    ),
    ("workflow.run_started", "A workflow started."),
    ("workflow.needs_input", "A workflow asks the person a question."),
    (
        "workflow.run_ended",
        "A workflow ended. `outcome` is done, failed or stopped.",
    ),
];

/// Something that happened, and is worth telling.
#[derive(Debug, Clone, PartialEq)]
pub struct Tiding {
    place: u64,
    pub id: String,
    pub kind: &'static str,
    pub at: u64,
    pub data: Value,
}

impl Tiding {
    /// The event as the protocol writes it.
    pub fn told(&self) -> Value {
        let at = i64::try_from(self.at)
            .ok()
            .and_then(|at| jiff::Timestamp::from_second(at).ok());
        json!({
            "eventId": self.id,
            "name": self.kind,
            "timestamp": at.map_or_default(|at| at.to_string()),
            "data": self.data,
        })
    }
}

/// Which events an app asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    pub kind: String,
    pub threads: Option<Vec<String>>,
    pub projects: Option<Vec<String>>,
    pub workflows: Option<Vec<String>>,
    /// Also threads that an agent handed to another one.
    pub subagents: bool,
}

impl Wanted {
    fn fits(&self, tiding: &Tiding) -> bool {
        let of = |key: &str| tiding.data.get(key).and_then(Value::as_str).unwrap_or_default();
        let named = |all: &Option<Vec<String>>, key: &str| all.as_ref().is_none_or(|a| a.iter().any(|w| w == of(key)));
        let sub = tiding.data.get("subagent") == Some(&Value::Bool(true));
        tiding.kind == self.kind
            && named(&self.threads, "thread")
            && named(&self.projects, "project")
            && named(&self.workflows, "workflow")
            && (self.subagents || !sub)
    }
}

/// The next events for an app.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Batch {
    pub all: Vec<Tiding>,
    pub cursor: String,
    pub more: bool,
}

#[derive(Default)]
struct Kept {
    last: u64,
    all: VecDeque<Tiding>,
}

/// The latest events, for as long as the service runs.
pub struct Log {
    boot: String,
    kept: Mutex<Kept>,
    bell: watch::Sender<u64>,
    pub posts: Posts,
}

impl Default for Log {
    fn default() -> Self {
        Self {
            boot: new_id().unwrap_or_default(),
            kept: Mutex::default(),
            bell: watch::Sender::default(),
            posts: Posts::default(),
        }
    }
}

impl Log {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn tell(&self, kind: &'static str, data: Value) {
        let mut kept = self.kept();
        kept.last += 1;
        let place = kept.last;
        kept.all.push_back(Tiding {
            place,
            id: format!("evt_{}{place}", self.boot),
            kind,
            at: now(),
            data,
        });
        if kept.all.len() > KEPT {
            kept.all.pop_front();
        }
        drop(kept);
        self.bell.send_replace(place);
    }

    /// Rings when something happened.
    pub fn bell(&self) -> watch::Receiver<u64> {
        self.bell.subscribe()
    }

    fn cursor(&self, place: u64) -> String {
        format!("{}.{place}", self.boot)
    }

    /// The place after one event.
    pub fn after(&self, tiding: &Tiding) -> String {
        self.cursor(tiding.place)
    }

    fn known(&self, kept: &Kept, cursor: &str) -> Option<u64> {
        let (boot, place) = cursor.split_once('.')?;
        let first = kept.all.front().map_or(kept.last + 1, |t| t.place);
        let place = place.parse().ok().filter(|_| boot == self.boot)?;
        (place <= kept.last && place + 1 >= first).then_some(place)
    }

    /// Where an app goes on, and whether it misses events before that. No cursor means now.
    pub fn start(&self, cursor: Option<&str>, since: Option<u64>) -> (String, bool) {
        let kept = self.kept();
        let Some(cursor) = cursor else {
            return (self.cursor(kept.last), false);
        };
        let known = self.known(&kept, cursor);
        let from = known.unwrap_or_else(|| kept.all.front().map_or(kept.last, |t| t.place - 1));
        let old = |t: &&Tiding| since.is_some_and(|floor| t.at < floor);
        let floor = kept.all.iter().rev().find(old).map_or(0, |t| t.place);
        (self.cursor(from.max(floor)), known.is_none() || floor > from)
    }

    /// The events after `cursor`; none when that place is gone.
    pub fn read(&self, cursor: &str, wanted: &Wanted, most: usize) -> Option<Batch> {
        let kept = self.kept();
        let after = self.known(&kept, cursor)?;
        let mut fitting = kept.all.iter().filter(|t| t.place > after && wanted.fits(t));
        let all: Vec<Tiding> = fitting.by_ref().take(most).cloned().collect();
        let more = fitting.next().is_some();
        let at = all.last().filter(|_| more).map_or(kept.last, |t| t.place);
        Some(Batch {
            cursor: self.cursor(at),
            all,
            more,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(threads: Option<&str>) -> Wanted {
        Wanted {
            kind: "thread.run_settled".into(),
            threads: threads.map(|t| vec![t.to_owned()]),
            ..Wanted::default()
        }
    }

    fn told(log: &Log, thread: &str) {
        log.tell("thread.run_settled", json!({"thread": thread}));
    }

    fn threads(batch: &Batch) -> Vec<&str> {
        batch.all.iter().map(|t| t.data["thread"].as_str().unwrap()).collect()
    }

    #[test]
    fn an_app_starts_from_now_and_goes_on_where_it_was() {
        let log = Log::default();
        told(&log, "before");
        let (start, gap) = log.start(None, None);
        assert!(!gap && log.read(&start, &wanted(None), 9).unwrap().all.is_empty());
        for thread in ["a", "b", "a", "c"] {
            told(&log, thread);
        }
        log.tell("thread.needs_input", json!({"thread": "a"}));
        let first = log.read(&start, &wanted(Some("a")), 1).unwrap();
        assert_eq!((threads(&first), first.more), (vec!["a"], true));
        assert_eq!(first.cursor, log.after(&first.all[0]));
        let rest = log.read(&first.cursor, &wanted(Some("a")), 9).unwrap();
        assert_eq!((threads(&rest), rest.more), (vec!["a"], false));
        assert_eq!(log.read(&rest.cursor, &wanted(None), 9).unwrap().all, []);
    }

    #[test]
    fn a_place_that_is_gone_says_that_something_is_missing() {
        let log = Log::default();
        told(&log, "a");
        for lost in ["other.3", "", "nothing", &format!("{}.7", log.boot)] {
            assert!(log.read(lost, &wanted(None), 9).is_none(), "{lost}");
            let (from, gap) = log.start(Some(lost), None);
            let batch = log.read(&from, &wanted(None), 9).unwrap();
            assert_eq!((threads(&batch), gap), (vec!["a"], true), "{lost}");
        }
        let (start, _) = log.start(None, None);
        assert_eq!(log.start(Some(&start), Some(now() + 60)), (start.clone(), false));
        for _ in 0..=KEPT {
            told(&log, "b");
        }
        assert!(log.read(&start, &wanted(None), 9).is_none());
        let (from, gap) = log.start(Some(&start), None);
        assert!(gap && log.read(&from, &wanted(None), KEPT).unwrap().all.len() == KEPT);
        let (from, gap) = log.start(Some(&from), Some(now() + 60));
        assert!(gap && log.read(&from, &wanted(None), 9).unwrap().all.is_empty());
    }

    #[test]
    fn work_an_agent_handed_on_is_told_only_when_asked_for() {
        let log = Log::default();
        let (start, _) = log.start(None, None);
        log.tell("thread.run_settled", json!({"thread": "a", "subagent": true}));
        assert_eq!(log.read(&start, &wanted(None), 9).unwrap().all, []);
        let also = Wanted {
            subagents: true,
            ..wanted(None)
        };
        assert_eq!(log.read(&start, &also, 9).unwrap().all.len(), 1);
    }
}
