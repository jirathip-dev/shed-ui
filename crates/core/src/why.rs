use crate::deed::Stand;
use crate::fmt;
use crate::model::Thread;
use crate::needs::Need;

const LONG: usize = 200;

/// Why a thread of a list needs the person: the question, the error, the limit, or who asks elsewhere.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Why {
    /// One line of plain text, never Markdown.
    pub text: String,
    /// When the usage limit resets, when it is about one that says so.
    pub resets: Option<u64>,
}

impl Why {
    /// Why this needs the person.
    #[must_use]
    pub fn of(need: &Need<'_>) -> Self {
        if let Some(helper) = need.far {
            return Self::plain(&format!("Its agent on {} asks", helper.on));
        }
        if need.stand == Stand::Failed {
            let error = need.of.error.as_deref().filter(|e| !e.trim().is_empty());
            return Self::plain(error.unwrap_or("It stopped with an error"));
        }
        if let Some(limit) = need.of.stuck() {
            return Self {
                resets: limit.resets,
                ..Self::plain("It reached its usage limit")
            };
        }
        if let Some((why, _)) = need.of.held_up() {
            return Self::plain(why);
        }
        let asks = need.of.asks.as_deref().filter(|a| !a.trim().is_empty());
        Self::plain(asks.unwrap_or("It needs your answer"))
    }

    fn plain(text: &str) -> Self {
        Self {
            text: fmt::plain(text, LONG),
            resets: None,
        }
    }

    /// The line at `now`.
    #[must_use]
    pub fn says(&self, now: u64) -> String {
        match self.resets {
            Some(at) if at > now => format!("{}. Resets in {}", self.text, fmt::duration(at - now)),
            Some(_) => format!("{}, which has reset", self.text),
            None => self.text.clone(),
        }
    }
}

impl Thread {
    /// Why it needs the person, for the line in its row. Only a thread as a list shows it knows.
    #[must_use]
    pub fn reason(&self, now: u64) -> Option<String> {
        self.why.as_ref().map(|why| why.says(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Limit, Status};
    use crate::{Helper, ListOrder, Reach, Store};

    fn thread(id: &str, status: Status, stood: u64) -> Thread {
        Thread {
            id: id.into(),
            status,
            stood: Some(stood),
            ..Thread::default()
        }
    }

    fn failed(id: &str, stood: u64, error: &str) -> Thread {
        Thread {
            error: Some(error.into()),
            ..thread(id, Status::Failed, stood)
        }
    }

    fn asking(id: &str, stood: u64, asks: &str) -> Thread {
        Thread {
            asks: Some(asks.into()),
            ..thread(id, Status::Approval, stood)
        }
    }

    fn under(of: &str, task: bool, thread: Thread) -> Thread {
        Thread {
            parent: Some(of.into()),
            task,
            ..thread
        }
    }

    fn told(threads: Vec<Thread>) -> String {
        let mut store = Store::default();
        store.snapshot.threads = threads;
        let says = |t: &Thread| t.reason(1_000).map(|why| format!("{}: {why}", t.id));
        let raised = store.raised(&Reach::Here);
        let raised: Vec<String> = raised.iter().filter(|t| t.parent.is_none()).filter_map(says).collect();
        for order in ListOrder::ALL {
            let parts = store.parts(&Reach::Here, "", None, order);
            let mut listed: Vec<String> = parts.iter().flat_map(|p| &p.threads).filter_map(says).collect();
            let mut all = raised.clone();
            listed.sort();
            all.sort();
            assert_eq!(listed, all, "{order:?}");
        }
        raised.join(" | ")
    }

    #[test]
    fn a_row_says_the_question_the_error_or_what_else_waits() {
        let limited = |resets| Thread {
            limit: Some(Limit {
                resets,
                ..Limit::default()
            }),
            ..thread("l", Status::Idle, 5)
        };
        let unsent = Thread {
            unsent: Some(5),
            ..thread("m", Status::Idle, 5)
        };
        for (of, want) in [
            (asking("a", 5, "Keep the old\n\u{202e}link?"), "a: Keep the old link?"),
            (thread("a", Status::Approval, 5), "a: It needs your answer"),
            (failed("f", 5, "It broke\n badly"), "f: It broke badly"),
            (thread("f", Status::Failed, 5), "f: It stopped with an error"),
            (limited(Some(8_230)), "l: It reached its usage limit. Resets in 2h 0m"),
            (limited(Some(900)), "l: It reached its usage limit, which has reset"),
            (limited(None), "l: It reached its usage limit"),
            (unsent, "m: A message waits for you"),
            (thread("w", Status::Working, 5), ""),
            (thread("i", Status::Idle, 5), ""),
        ] {
            assert_eq!(told(vec![of]), want);
        }
        let goes_on = Limit {
            resume: Some(9_000),
            ..Limit::default()
        };
        let goes_on = Thread {
            limit: Some(goes_on),
            ..thread("l", Status::Idle, 5)
        };
        let put_away = Thread {
            settled: true,
            ..failed("f", 5, "It broke")
        };
        assert_eq!(told(vec![goes_on, put_away]), "");
        assert_eq!(told(vec![failed("f", 5, &"long ".repeat(90))]).chars().count(), 203);
    }

    #[test]
    fn a_row_says_why_it_is_raised_and_not_something_else_of_it() {
        let own = failed("t", 50, "It broke");
        let helper = under("t", true, asking("h", 40, "Run ls"));
        let broken = under("t", true, failed("j", 90, "The helper broke"));
        assert_eq!(told(vec![own.clone(), helper.clone()]), "t: Run ls");
        assert_eq!(told(vec![own.clone(), broken.clone()]), "t: It broke");
        assert_eq!(
            told(vec![thread("t", Status::Working, 10), broken.clone()]),
            "t: The helper broke"
        );
        let both = vec![asking("t", 10, "My own"), helper.clone(), broken];
        assert_eq!(told(both), "t: My own");
        let later = under("t", false, asking("s", 60, "The side chat"));
        assert_eq!(
            told(vec![thread("t", Status::Working, 10), helper, later]),
            "t: The side chat"
        );
    }

    #[test]
    fn an_agent_on_another_computer_that_asks_is_named_by_its_computer() {
        let helper = Helper {
            on: "Studio".into(),
            stand: Stand::NeedsYou,
            since: 60,
            ..Helper::default()
        };
        let works = Thread {
            helpers: vec![helper],
            ..thread("t", Status::Working, 10)
        };
        assert_eq!(told(vec![works]), "t: Its agent on Studio asks");
    }

    #[test]
    fn why_a_row_needs_the_person_is_never_sent_or_saved() {
        let of = Thread {
            why: Some(Why::plain("No")),
            ..Thread::default()
        };
        assert!(!serde_json::to_string(&of).unwrap().contains("why"));
    }
}
