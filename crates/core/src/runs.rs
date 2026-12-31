use serde::{Deserialize, Serialize};

use crate::fmt;
use crate::model::{Status, Thread, unset};

/// A server that listens on the service's computer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    pub port: u16,
    pub program: String,
    pub folder: String,
    /// Whether it runs in the folder that was asked about.
    pub here: bool,
}

/// What an agent left running when its turn ended.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Runs {
    /// The command in one short line; empty while that is not known.
    pub what: String,
    pub since: u64,
    /// How many others there are.
    #[serde(skip_serializing_if = "unset")]
    pub more: u32,
    /// The thread waits for it, so it is not done yet.
    pub awaited: bool,
    /// The thread waits for it so long that the person should look.
    #[serde(skip_serializing_if = "unset")]
    pub slow: bool,
}

impl Runs {
    /// What a thread says of it, such as `Waiting for a command, 4m` or `Still runs: npm run dev, 12m`.
    #[must_use]
    pub fn line(&self, now: u64) -> String {
        let is = match (self.awaited, self.more) {
            (true, _) if self.what.is_empty() => return "Working".to_owned(),
            (true, 0) => "Waiting for a command".to_owned(),
            (true, more) => format!("Waiting for {} commands", more.saturating_add(1)),
            (false, 0) => format!("Still runs: {}", self.what),
            (false, more) => format!("Still runs: {} and {more} more", self.what),
        };
        match fmt::ago(now, self.since).as_str() {
            "now" => is,
            time => format!("{is}, {time}"),
        }
    }
}

impl Thread {
    /// Its command that has to end before it is done.
    #[must_use]
    pub fn awaits(&self) -> Option<&Runs> {
        self.runs
            .as_ref()
            .filter(|r| r.awaited && matches!(self.status, Status::Idle))
    }

    /// What is worth telling once when it waits for a command for long, unless it is put away.
    #[must_use]
    pub fn slow_news(&self, was: &Self) -> Option<String> {
        let slow = |t: &Self| t.awaits().is_some_and(|r| r.slow);
        let new = slow(self) && was.awaits().is_some_and(|r| !r.slow) && !self.settled;
        new.then(|| "Still runs a command after 1 hour".to_owned())
    }

    /// Where it stands for everybody who waits for it: while a command of it has to end it works, although no turn runs.
    #[must_use]
    pub fn stage(&self) -> Status {
        if self.awaits().is_some() {
            Status::Working
        } else {
            self.status
        }
    }

    /// Whether it is not done: a turn runs or is held, or a command has to end.
    #[must_use]
    pub fn active(&self) -> bool {
        self.stage().busy()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deed::Stand;
    use crate::row::{Row, Section};

    fn waits(what: &str, more: u32, awaited: bool) -> Thread {
        Thread {
            stood: Some(900),
            runs: Some(Runs {
                what: what.into(),
                since: 760,
                more,
                awaited,
                slow: false,
            }),
            ..Thread::default()
        }
    }

    #[test]
    fn a_thread_says_what_still_runs() {
        let line = |what: &str, more, awaited| waits(what, more, awaited).runs.unwrap().line(1000);
        assert_eq!(line("./check", 0, true), "Waiting for a command, 4m");
        assert_eq!(line("./check", 2, true), "Waiting for 3 commands, 4m");
        assert_eq!(line("", 0, true), "Working");
        assert_eq!(line("npm run dev", 0, false), "Still runs: npm run dev, 4m");
        assert_eq!(line("npm run dev", 1, false), "Still runs: npm run dev and 1 more, 4m");
        assert_eq!(waits("a", 0, true).runs.unwrap().line(765), "Waiting for a command");
    }

    #[test]
    fn a_thread_that_waits_for_a_command_works_and_is_not_done() {
        let thread = waits("./check", 0, true);
        assert_eq!(
            (thread.stand(), thread.stage()),
            ((Stand::Working, 760), Status::Working)
        );
        assert_eq!(thread.goes(1000), "Waiting for a command, 4m");
        let section = |thread: &Thread| {
            let row = Row {
                left: false,
                thread,
                over: None,
                seats: &[],
                why: None,
            };
            (row.section(), row.works())
        };
        assert_eq!(section(&thread), (Section::Working, true));
        let settled = Thread {
            settled: true,
            ..thread.clone()
        };
        assert_eq!(section(&settled), (Section::Settled, false));
        let mut done = waits("npm run dev", 0, false);
        assert_eq!((done.stand(), done.active()), ((Stand::Done, 900), false));
        assert_eq!(
            (done.news(thread.stage()), thread.news(Status::Working)),
            (Some("Finished"), None)
        );
        done.status = Status::Failed;
        assert_eq!(done.news(thread.stage()), Some("Stopped with an error"));
        let asks = Thread {
            unsent: Some(5),
            ..thread
        };
        assert_eq!(asks.stand().0, Stand::NeedsYou);
    }

    #[test]
    fn a_command_that_runs_for_long_is_told_once() {
        let was = waits("./check", 0, true);
        let mut slow = was.clone();
        slow.runs.as_mut().unwrap().slow = true;
        assert!(slow.slow_news(&was).is_some() && slow.slow_news(&slow).is_none());
        assert_eq!(slow.alerts(&was).len(), 1);
        let busy = Thread {
            status: Status::Working,
            ..was.clone()
        };
        assert!(slow.slow_news(&busy).is_none(), "it was told before that turn");
        slow.settled = true;
        assert_eq!(slow.alerts(&was), []);
    }

    #[test]
    fn an_older_service_and_an_older_app_say_nothing_of_it() {
        let old: Thread = serde_json::from_str(r#"{"id":"a","status":"idle"}"#).unwrap();
        assert_eq!((old.runs.clone(), old.active()), (None, false));
        assert!(!serde_json::to_string(&old).unwrap().contains("runs"));
    }
}
