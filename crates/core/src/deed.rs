use serde::{Deserialize, Serialize};

use crate::model::{Limit, Status, Thread, Tool};
use crate::{checks, fmt};

/// How many seconds a new kind of work goes on before a thread shows it.
pub const MOMENT: u64 = 10;

/// What an agent does. A kind that a newer service knows reads as plain work.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Deed {
    Reading,
    Writing,
    Testing,
    Reviewing,
    #[default]
    #[serde(other)]
    Working,
}

/// What a thread is doing, and since when.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Doing {
    pub deed: Deed,
    pub since: u64,
    pub before: Option<Before>,
}

/// What a thread did before, and for how many seconds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Before {
    pub deed: Deed,
    pub secs: u64,
}

/// One tool call of a turn, for telling what the agent does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Step {
    pub call: String,
    pub deed: Deed,
    pub at: u64,
    /// None while it runs.
    pub until: Option<u64>,
}

impl Deed {
    /// What a tool call is. `own` are the test commands of the project; none: it says nothing about the work.
    #[must_use]
    pub fn of(tool: &Tool, own: &[String]) -> Option<Self> {
        let command = if tool.detail.is_empty() {
            tool.title.trim_matches('`')
        } else {
            &tool.detail
        };
        match tool.kind.as_str() {
            "read" | "search" => Some(Self::Reading),
            "edit" | "delete" | "move" => Some(Self::Writing),
            "execute" if checks::within(command, own) => Some(Self::Testing),
            "think" | "switch_mode" => None,
            _ => Some(Self::Working),
        }
    }

    /// The same in a thread that is a review, where all but writing and testing is the review.
    #[must_use]
    pub const fn in_review(self) -> Self {
        match self {
            Self::Reading | Self::Working => Self::Reviewing,
            other => other,
        }
    }
}

/// What a thread does at `now`, when it did `was` before the first of these steps. Another kind of work counts only once it went on for a moment, without a step of the old kind in between.
#[must_use]
pub fn doing(was: Doing, steps: &[Step], now: u64) -> Doing {
    let mut is = was;
    let mut next: Option<Doing> = None;
    for step in steps {
        if step.deed == is.deed {
            next = None;
            continue;
        }
        let secs = step.at.saturating_sub(is.since);
        let before = Before { deed: is.deed, secs };
        let new = next.filter(|n| n.deed == step.deed).unwrap_or(Doing {
            deed: step.deed,
            since: step.at,
            before: (secs >= MOMENT).then_some(before),
        });
        let lasted = step.until.unwrap_or(now).saturating_sub(new.since) >= MOMENT;
        (is, next) = if lasted { (new, None) } else { (is, Some(new)) };
    }
    is
}

/// How a thread stands, as a row says it. Stopped: its last turn did not come to its own end. One that a newer service knows reads as plain work.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stand {
    NeedsYou,
    Failed,
    Starting,
    Reading,
    Writing,
    Testing,
    Reviewing,
    Done,
    Stopped,
    #[default]
    #[serde(other)]
    Working,
}

/// Why a thread stands as failed that was stopped before its turn.
pub const EARLY: &str = "Stopped before the agent started";

impl Stand {
    /// The word both apps show for it.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Failed => "Failed",
            Self::Starting => "Starting",
            Self::Working => "Working",
            Self::Reading => "Reading",
            Self::Writing => "Writing",
            Self::Testing => "Testing",
            Self::Reviewing => "Reviewing",
            Self::Done => "Done",
            Self::Stopped => "Stopped",
        }
    }

    /// Whether nothing more comes of it.
    #[must_use]
    pub const fn over(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Stopped)
    }
}

impl From<Deed> for Stand {
    fn from(deed: Deed) -> Self {
        match deed {
            Deed::Reading => Self::Reading,
            Deed::Writing => Self::Writing,
            Deed::Testing => Self::Testing,
            Deed::Reviewing => Self::Reviewing,
            Deed::Working => Self::Working,
        }
    }
}

impl Thread {
    /// The usage limit it stopped at and does not go on from by itself, unless the person put it away.
    #[must_use]
    pub fn stuck(&self) -> Option<&Limit> {
        let shown = self.status == Status::Idle && !self.settled && self.snoozed.is_none();
        self.limit.as_ref().filter(|l| shown && l.resume.is_none())
    }

    /// What an idle thread waits for the person for, in words, and since when. Nothing while it is put away.
    #[must_use]
    pub fn held_up(&self) -> Option<(&'static str, u64)> {
        let limit = |l: &Limit| ("It reached its usage limit and does not go on by itself", l.since);
        let shown = self.status == Status::Idle && !self.settled && self.snoozed.is_none();
        let unsent = self.unsent.filter(|_| shown);
        self.stuck()
            .map(limit)
            .or_else(|| Some(("A message waits for you", unsent?)))
    }

    /// How it stands and since when. Without word of what it does it just works.
    #[must_use]
    pub fn stand(&self) -> (Stand, u64) {
        let begun = self.working_since.unwrap_or(self.updated);
        let stood = self.stood.unwrap_or(self.updated);
        match self.status {
            Status::Approval => (Stand::NeedsYou, stood),
            Status::Failed => (Stand::Failed, stood),
            Status::Starting => (Stand::Starting, begun),
            Status::Working => self.doing.map_or((Stand::Working, begun), |d| (d.deed.into(), d.since)),
            Status::Idle => match (self.held_up(), self.awaits()) {
                (Some((_, since)), _) => (Stand::NeedsYou, since),
                (None, Some(runs)) => (Stand::Working, runs.since),
                (None, None) => (Stand::Done, stood),
            },
        }
    }

    /// The same, but a turn that somebody stopped is not called done or failed. An agent that works for another one is shown this way.
    #[must_use]
    pub fn outcome(&self) -> (Stand, u64) {
        let (stand, since) = self.stand();
        let stopped = match stand {
            Stand::Done => self.stood.is_some() && self.finished.is_none(),
            Stand::Failed => self.error.as_deref() == Some(EARLY),
            _ => false,
        };
        (if stopped { Stand::Stopped } else { stand }, since)
    }

    /// What is worth telling about a thread whose [`Thread::stage`] was this before.
    #[must_use]
    pub fn news(&self, was: Status) -> Option<&'static str> {
        match (was, self.stage()) {
            (Status::Approval, Status::Approval) | (Status::Failed, Status::Failed) => None,
            (_, Status::Approval) => Some("Needs your answer"),
            (_, Status::Failed) => Some("Stopped with an error"),
            (_, Status::Idle) if was.busy() && self.limit.is_some() => Some("Reached its usage limit"),
            (_, Status::Idle) if was.busy() && !self.settled && (self.unread || !self.control) => Some("Finished"),
            _ => None,
        }
    }

    /// Keep the control thread in the list. One that is put away or goes on elsewhere is none any more.
    pub fn stay_in_control(&mut self) {
        let left = self.moved.as_ref().is_some_and(|m| !m.under_way());
        self.control = self.control && !self.archived && !left && self.parent.is_none();
        if self.control {
            (self.settled, self.snoozed) = (false, None);
        }
    }

    /// What a search says of it.
    #[must_use]
    pub fn found(&self, now: u64) -> String {
        match (self.settled, self.snoozed) {
            (true, _) => "Settled".to_owned(),
            (_, Some(until)) if until > now => "Snoozed".to_owned(),
            _ => self.goes(now),
        }
    }

    /// What it does and for how long, and what it did before, such as `Testing 6m, before that writing 9m`.
    #[must_use]
    pub fn goes(&self, now: u64) -> String {
        let (stand, since) = self.stand();
        if let Some(runs) = self.awaits().filter(|_| stand == Stand::Working) {
            return runs.line(now);
        }
        let word = stand.word();
        let is = match fmt::ago(now, since).as_str() {
            "now" => word.to_owned(),
            time => format!("{word} {time}"),
        };
        let before = self
            .doing
            .filter(|_| self.status == Status::Working)
            .and_then(|d| d.before);
        before.map_or(is.clone(), |b| {
            let did = Stand::from(b.deed).word().to_lowercase();
            let time = fmt::ago(b.secs, 0);
            if time == "now" {
                format!("{is}, before that {did}")
            } else {
                format!("{is}, before that {did} {time}")
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(deed: Deed, at: u64, until: Option<u64>) -> Step {
        Step {
            deed,
            at,
            until,
            ..Step::default()
        }
    }

    fn quick(deed: Deed, at: u64) -> Step {
        step(deed, at, Some(at))
    }

    fn is(steps: &[Step], now: u64) -> (Deed, u64) {
        let Doing { deed, since, .. } = doing(Doing::default(), steps, now);
        (deed, since)
    }

    #[test]
    fn one_read_between_two_edits_changes_nothing() {
        use Deed::{Reading, Writing};
        let mut steps = vec![quick(Writing, 10), quick(Writing, 25), quick(Reading, 40)];
        assert_eq!(is(&steps, 400), (Writing, 10));
        steps.push(quick(Writing, 90));
        steps.push(quick(Reading, 95));
        assert_eq!(is(&steps, 400), (Writing, 10));
    }

    #[test]
    fn a_new_kind_of_work_counts_from_its_start_once_it_went_on_for_a_moment() {
        use Deed::{Reading, Testing, Working, Writing};
        assert_eq!(is(&[quick(Reading, 5)], 500), (Working, 0));
        let mut steps = vec![quick(Reading, 5), quick(Reading, 14)];
        assert_eq!(is(&steps, 14), (Working, 0));
        steps.push(quick(Reading, 15));
        assert_eq!(is(&steps, 15), (Reading, 5));
        steps.push(step(Testing, 20, None));
        assert_eq!(is(&steps, 29), (Reading, 5));
        assert_eq!(is(&steps, 30), (Testing, 20));
        steps[3].until = Some(31);
        steps.extend([quick(Writing, 40), quick(Reading, 45), quick(Writing, 50)]);
        assert_eq!(is(&steps, 50), (Testing, 20));
        steps.push(quick(Writing, 60));
        assert_eq!(is(&steps, 60), (Writing, 50));
        let before = doing(Doing::default(), &steps, 60).before;
        assert_eq!(
            before,
            Some(Before {
                deed: Testing,
                secs: 30
            })
        );
    }

    #[test]
    fn a_tool_call_is_known_by_its_kind_and_a_command_by_what_it_runs() {
        let of = |kind: &str, title: &str, detail: &str| {
            let tool = Tool {
                kind: kind.into(),
                title: title.into(),
                detail: detail.into(),
                ..Tool::default()
            };
            Deed::of(&tool, &["./verify".into()])
        };
        assert_eq!(of("search", "", "cargo test"), Some(Deed::Reading));
        assert_eq!(of("move", "", ""), Some(Deed::Writing));
        assert_eq!(of("fetch", "", ""), Some(Deed::Working));
        assert_eq!(of("think", "", ""), None);
        assert_eq!(of("execute", "Terminal", "ls"), Some(Deed::Working));
        assert_eq!(of("execute", "`cargo test`", ""), Some(Deed::Testing));
        assert_eq!(of("execute", "Terminal", "./verify --all"), Some(Deed::Testing));
    }

    #[test]
    fn a_thread_that_waits_ends_or_fails_never_shows_what_it_did() {
        let of = |status| {
            let doing = Some(Doing {
                deed: Deed::Testing,
                since: 7,
                before: None,
            });
            let thread = Thread {
                status,
                doing,
                updated: 9,
                ..Thread::default()
            };
            let (stand, since) = thread.stand();
            (stand.word(), since)
        };
        assert_eq!(of(Status::Working), ("Testing", 7));
        assert_eq!(of(Status::Approval), ("Needs you", 9));
        assert_eq!(of(Status::Failed), ("Failed", 9));
        assert_eq!(of(Status::Idle), ("Done", 9));
        assert_eq!(of(Status::Starting), ("Starting", 9));
        let asks = Thread {
            status: Status::Approval,
            updated: 9,
            stood: Some(40),
            ..Thread::default()
        };
        assert_eq!(asks.stand(), (Stand::NeedsYou, 40));
    }

    #[test]
    fn a_thread_at_a_limit_needs_the_person_unless_it_goes_on_by_itself_or_is_put_away() {
        let of = |change: fn(&mut Thread)| {
            let mut thread = Thread {
                stood: Some(9),
                limit: Some(Limit {
                    since: 30,
                    ..Limit::default()
                }),
                ..Thread::default()
            };
            change(&mut thread);
            thread.stand()
        };
        assert_eq!(of(|_| ()), (Stand::NeedsYou, 30));
        assert_eq!(of(|t| t.settled = true), (Stand::Done, 9));
        assert_eq!(of(|t| t.snoozed = Some(99)), (Stand::Done, 9));
        assert_eq!(of(|t| t.limit = None), (Stand::Done, 9));
        let goes_on = |t: &mut Thread| t.limit.iter_mut().for_each(|l| l.resume = Some(50));
        assert_eq!(of(goes_on), (Stand::Done, 9));
        let waits = |t: &mut Thread| (t.limit, t.unsent) = (None, Some(40));
        assert_eq!(of(waits), (Stand::NeedsYou, 40));
        assert_eq!(
            of(|t| (t.limit, t.unsent, t.settled) = (None, Some(40), true)),
            (Stand::Done, 9)
        );
    }

    #[test]
    fn old_and_new_apps_and_services_understand_each_other() {
        #[derive(Deserialize)]
        struct Old {
            title: String,
            status: Status,
        }
        let old: Thread = serde_json::from_str(r#"{"status": "working", "working_since": 3}"#).unwrap();
        assert_eq!(old.stand(), (Stand::Working, 3));
        let newer = r#"{"status": "working", "doing": {"deed": "dreaming", "since": 5, "about": "x"}}"#;
        let newer: Thread = serde_json::from_str(newer).unwrap();
        assert_eq!(newer.stand(), (Stand::Working, 5));
        let new = Thread {
            title: "T".into(),
            status: Status::Working,
            doing: Some(Doing::default()),
            ..Thread::default()
        };
        let read: Old = serde_json::from_str(&serde_json::to_string(&new).unwrap()).unwrap();
        assert_eq!((read.title.as_str(), read.status), ("T", Status::Working));
    }

    #[test]
    fn what_it_does_is_said_with_what_it_did_before() {
        let before = |secs| Before {
            deed: Deed::Writing,
            secs,
        };
        let doing = |secs| Doing {
            deed: Deed::Testing,
            since: 1_000,
            before: Some(before(secs)),
        };
        let mut thread = Thread {
            status: Status::Working,
            doing: Some(doing(540)),
            ..Thread::default()
        };
        assert_eq!(thread.goes(1_360), "Testing 6m, before that writing 9m");
        thread.doing = Some(doing(20));
        assert_eq!(thread.goes(1_010), "Testing, before that writing");
        (thread.status, thread.stood) = (Status::Approval, Some(1_000));
        assert_eq!(thread.goes(1_720), "Needs you 12m");
        assert_eq!(thread.found(1_720), "Needs you 12m");
        thread.snoozed = Some(2_000);
        assert_eq!([thread.found(1_720), thread.found(2_020)], ["Snoozed", "Needs you 17m"]);
        thread.settled = true;
        assert_eq!(thread.found(1_720), "Settled");
    }
}
