use serde::{Deserialize, Serialize};

use crate::Status;
use crate::deed::Stand;
use crate::fmt::agent_name;
use crate::mention::FAR_LINK;
use crate::model::Thread;
use crate::page::Action;
use crate::store::Store;

/// An agent on another computer that works for a thread here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Helper {
    /// The name this computer gave its work.
    pub id: String,
    /// The id of the computer it is on.
    pub computer: String,
    /// What that computer is called.
    pub on: String,
    /// Its thread there, once that is known and as long as it is there.
    pub thread: Option<String>,
    pub title: String,
    pub agent: String,
    pub model: Option<String>,
    pub stand: Stand,
    pub since: u64,
    /// The number of the turn it is in there; 0 when an older shed-ui does not tell.
    pub turn: u64,
    /// Nobody can say whether it began there.
    pub unknown: bool,
    /// Since when that computer does not answer. All the rest is what was known last. This and `apart` follow from the link and are not saved.
    pub lost: Option<u64>,
    /// That computer is no longer linked, so nothing more is heard of it.
    pub apart: bool,
    /// It works on although the thread here was stopped.
    pub left: bool,
}

/// An agent that works for a thread, here or on another computer, as a row shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Worker {
    pub id: String,
    pub title: String,
    /// Such as `Codex`, or `Codex on Server`.
    pub who: String,
    pub stand: Stand,
    pub word: String,
    pub since: u64,
    /// What else to know, such as where to answer it.
    pub note: Option<String>,
    /// Whether its computer does not answer, so that this is what was known last.
    pub lost: bool,
    /// Its thread, when it is on this computer.
    pub thread: Option<String>,
    /// The page of its thread, when it is on another one.
    pub place: Option<String>,
}

/// The agents that work for a thread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Team {
    /// Such as `3 running`; empty when none runs.
    pub count: String,
    /// Those that run or need the person, these first.
    pub running: Vec<Worker>,
    /// Those that are done or failed, the latest first.
    pub previous: Vec<Worker>,
    /// What to offer after the thread was stopped.
    pub offers: Vec<Action>,
}

impl Helper {
    /// Whether it works or needs the person, as far as this computer knows.
    #[must_use]
    pub const fn runs(&self) -> bool {
        !self.apart && !self.stand.over()
    }

    /// Whether the person has to answer it on its computer.
    #[must_use]
    pub const fn asks(&self) -> bool {
        self.runs() && matches!(self.stand, Stand::NeedsYou)
    }

    /// Note how its computer stands: whether it is linked, and since when it does not answer. Returns whether that is new.
    pub fn tie(&mut self, linked: bool, away: Option<u64>) -> bool {
        let new = (!linked, away.filter(|_| linked));
        std::mem::replace(&mut self.apart, new.0) != new.0 || std::mem::replace(&mut self.lost, new.1) != new.1
    }

    /// The link to its thread.
    #[must_use]
    pub fn link(&self) -> Option<String> {
        let thread = self.thread.as_ref()?;
        Some(format!("{FAR_LINK}{}/{thread}", self.computer))
    }

    /// The page of its thread.
    #[must_use]
    pub fn place(&self) -> Option<String> {
        if self.apart {
            return None;
        }
        let known = self.thread.as_ref().map(|t| format!("far/{}/{t}", self.computer));
        known.or_else(|| self.unknown.then(|| format!("computer/{}", self.computer)))
    }

    fn note(&self) -> Option<String> {
        let on = &self.on;
        if self.apart {
            return Some(format!("{on} is no longer linked. This was known last"));
        }
        if self.lost.is_some() {
            return Some(format!("{on} does not answer. This was known last"));
        }
        if self.unknown {
            return Some(not_known(on));
        }
        match self.stand {
            Stand::NeedsYou => Some(format!("Answer it on {on}")),
            _ if self.left && self.runs() => Some("Works on, although this thread was stopped".into()),
            _ => None,
        }
    }

    fn row(&self) -> Worker {
        Worker {
            id: self.id.clone(),
            title: self.title.clone(),
            who: format!("{} on {}", agent_name(&self.agent), self.on),
            stand: self.stand,
            word: if self.unknown { "Not known" } else { self.stand.word() }.to_owned(),
            since: self.since,
            note: self.note(),
            lost: self.lost.is_some(),
            thread: None,
            place: self.place(),
        }
    }
}

/// What to say when nobody can tell whether something began on a computer.
#[must_use]
pub fn not_known(on: &str) -> String {
    format!("Not known whether it began on {on}. Look there, and send it again only when it did not")
}

fn here(thread: &Thread) -> Worker {
    let (stand, since) = thread.outcome();
    Worker {
        id: thread.id.clone(),
        title: thread.title.clone(),
        who: agent_name(&thread.agent),
        stand,
        word: stand.word().to_owned(),
        since,
        note: thread.held_up().map(|(why, _)| why.to_owned()).or(thread.error.clone()),
        lost: false,
        thread: Some(thread.id.clone()),
        place: None,
    }
}

impl Thread {
    /// The far agents that began to ask since the thread stood as it `was`.
    pub fn far_asks(&self, was: &Self) -> impl Iterator<Item = &Helper> {
        let known = |h: &Helper| {
            was.helpers
                .iter()
                .any(|w| w.id == h.id && w.asks() && w.since == h.since)
        };
        self.helpers.iter().filter(move |h| h.asks() && !known(h))
    }

    /// Where far agents began to ask since the thread stood as it `was`, for an alert. Every such computer counts.
    #[must_use]
    pub fn far_news(&self, was: &Self) -> Option<String> {
        let mut on: Vec<&str> = Vec::new();
        for helper in self.far_asks(was) {
            if !on.contains(&helper.on.as_str()) {
                on.push(&helper.on);
            }
        }
        let places = match on[..] {
            [] => return None,
            [one] => one.to_owned(),
            [one, two] => format!("{one} and {two}"),
            [one, two, three] => format!("{one}, {two} and {three}"),
            [one, two, ..] => format!("{one}, {two} and {} more", on.len() - 2),
        };
        Some(format!("Needs your answer on {places}"))
    }

    /// What is worth an alert since the thread stood as it `was`, with how the thread stands for that: a question of far agents, then what became of the thread itself. Whoever is told hears the first one they want.
    #[must_use]
    pub fn alerts(&self, was: &Self) -> Vec<(Status, String)> {
        let far = self.far_news(was).map(|text| (Status::Approval, text));
        let own = self.news(was.stage()).map(|text| (self.status, text.to_owned()));
        let slow = self.slow_news(was).map(|text| (Status::Working, text));
        far.into_iter().chain(own).chain(slow).collect()
    }
}

impl Store {
    /// The agents that work for a thread, here and on other computers.
    #[must_use]
    pub fn team(&self, thread: &str) -> Team {
        let Some(own) = self.thread(thread) else {
            return Team::default();
        };
        let tasks = self.asides(thread).into_iter().filter(|t| t.task);
        let all = tasks.map(|t| (!t.stand().0.over(), here(&t)));
        let far = own.helpers.iter().map(|h| (h.runs(), h.row()));
        let (running, previous): (Vec<_>, Vec<_>) = all.chain(far).partition(|(runs, _)| *runs);
        let rows = |all: Vec<(bool, Worker)>| all.into_iter().map(|(_, w)| w).collect::<Vec<_>>();
        let (mut running, mut previous) = (rows(running), rows(previous));
        running.sort_by_key(|w| (w.stand != Stand::NeedsYou, w.since, w.id.clone()));
        previous.sort_by_key(|w| (std::cmp::Reverse(w.since), w.id.clone()));
        Team {
            count: if running.is_empty() {
                String::new()
            } else {
                format!("{} running", running.len())
            },
            running,
            previous,
            offers: offers(own),
        }
    }
}

fn offers(thread: &Thread) -> Vec<Action> {
    let left = thread.helpers.iter().filter(|h| h.left && h.runs() && h.turn > 0);
    let turns: Vec<String> = left.map(|h| format!("{}:{}", h.id, h.turn)).collect();
    if turns.is_empty() || matches!(thread.status, Status::Starting | Status::Working | Status::Approval) {
        return Vec::new();
    }
    let name = match turns.len() {
        1 => "Stop the agent on the other computer".to_owned(),
        n => format!("Stop the {n} agents on other computers"),
    };
    vec![
        Action::new(name, "helper.stop")
            .arg("thread", &thread.id)
            .arg("turns", turns.join(" ")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn helper(id: &str, stand: Stand, since: u64) -> Helper {
        Helper {
            id: id.into(),
            computer: "c1".into(),
            on: "Server".into(),
            thread: Some(format!("t-{id}")),
            title: id.into(),
            agent: "codex-acp".into(),
            stand,
            since,
            ..Helper::default()
        }
    }

    fn task(id: &str, status: Status, since: u64) -> Thread {
        Thread {
            id: id.into(),
            title: id.into(),
            agent: "claude-acp".into(),
            parent: Some("own".into()),
            task: true,
            status,
            working_since: Some(since),
            stood: Some(since),
            ..Thread::default()
        }
    }

    fn with(helpers: Vec<Helper>, mut others: Vec<Thread>) -> Store {
        others.push(Thread {
            id: "own".into(),
            helpers,
            ..Thread::default()
        });
        let mut store = Store::default();
        store.snapshot.threads = others;
        store
    }

    #[test]
    fn one_list_holds_the_agents_here_and_elsewhere_and_who_waits_comes_first() {
        let far = vec![
            helper("a", Stand::Testing, 5),
            helper("b", Stand::NeedsYou, 9),
            helper("c", Stand::Done, 3),
        ];
        let aside = Thread {
            task: false,
            ..task("chat", Status::Working, 1)
        };
        let here = vec![task("d", Status::Working, 2), task("e", Status::Failed, 4), aside];
        let team = with(far, here).team("own");
        let ids = |all: &[Worker]| all.iter().map(|w| w.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            (ids(&team.running), ids(&team.previous)),
            (vec!["b".into(), "d".into(), "a".into()], vec!["e".into(), "c".into()])
        );
        assert_eq!(team.count, "3 running");
        let asks = &team.running[0];
        assert_eq!(
            (asks.who.as_str(), asks.word.as_str(), asks.note.as_deref()),
            ("Codex on Server", "Needs you", Some("Answer it on Server"))
        );
        assert_eq!((asks.place.as_deref(), &asks.thread), (Some("far/c1/t-b"), &None));
        assert_eq!(
            (team.running[1].thread.as_deref(), team.running[1].who.as_str()),
            (Some("d"), "Claude")
        );
        assert_eq!(team.offers, []);
        assert_eq!(with(Vec::new(), Vec::new()).team("own"), Team::default());
    }

    #[test]
    fn a_broken_link_keeps_what_was_known_and_an_ended_one_runs_no_more() {
        let mut lost = helper("a", Stand::Testing, 5);
        lost.lost = Some(7);
        let mut apart = helper("b", Stand::NeedsYou, 5);
        apart.apart = true;
        assert!(lost.runs() && !apart.runs() && !apart.asks());
        let team = with(vec![lost, apart], Vec::new()).team("own");
        let row = &team.running[0];
        assert_eq!((row.lost, row.word.as_str(), row.since), (true, "Testing", 5));
        assert!(row.note.as_ref().is_some_and(|n| n.contains("Server does not answer")));
        let row = &team.previous[0];
        assert!(row.place.is_none() && row.note.as_ref().is_some_and(|n| n.contains("no longer linked")));
    }

    #[test]
    fn a_stopped_thread_offers_to_stop_the_agents_that_still_work_elsewhere() {
        let left = |id: &str, stand| Helper {
            left: true,
            turn: 7,
            ..helper(id, stand, 1)
        };
        let all = vec![
            left("a", Stand::Working),
            left("b", Stand::Done),
            left("c", Stand::Reading),
        ];
        let mut store = with(all, Vec::new());
        let offers = store.team("own").offers;
        assert_eq!(
            (offers.len(), offers[0].name.as_str()),
            (1, "Stop the 2 agents on other computers")
        );
        store.snapshot.threads[0].status = Status::Working;
        assert_eq!(store.team("own").offers, []);
    }

    #[test]
    fn a_helper_here_that_somebody_stopped_is_not_called_done() {
        let word = |change: fn(&mut Thread)| {
            let mut one = task("a", Status::Idle, 5);
            change(&mut one);
            with(Vec::new(), vec![one]).team("own").previous[0].word.clone()
        };
        assert_eq!(word(|_| ()), "Stopped");
        assert_eq!(word(|t| t.finished = Some(5)), "Done");
        assert_eq!(word(|t| t.stood = None), "Done", "an older service did not note it");
        let early = |t: &mut Thread| (t.status, t.error) = (Status::Failed, Some(crate::deed::EARLY.into()));
        assert_eq!(word(early), "Stopped");
    }

    #[test]
    fn a_far_agent_that_begins_to_ask_is_news_once() {
        let of = |stand| Thread {
            helpers: vec![helper("a", stand, 1)],
            ..Thread::default()
        };
        let (works, asks) = (of(Stand::Working), of(Stand::NeedsYou));
        assert_eq!(asks.far_news(&works).as_deref(), Some("Needs your answer on Server"));
        assert!(asks.far_news(&asks).is_none() && works.far_news(&asks).is_none());
    }

    #[test]
    fn far_agents_that_begin_to_ask_together_are_all_named_and_each_computer_once() {
        let on = |names: &[&str]| Thread {
            helpers: names
                .iter()
                .enumerate()
                .map(|(n, on)| Helper {
                    on: (*on).into(),
                    ..helper(&n.to_string(), Stand::NeedsYou, 1)
                })
                .collect(),
            ..Thread::default()
        };
        let told = |names: &[&str]| on(names).far_news(&Thread::default()).unwrap_or_default();
        assert_eq!(
            told(&["Studio", "Attic", "Studio"]),
            "Needs your answer on Studio and Attic"
        );
        assert_eq!(
            told(&["Studio", "Attic", "Barn"]),
            "Needs your answer on Studio, Attic and Barn"
        );
        assert_eq!(
            told(&["Studio", "Attic", "Barn", "Loft"]),
            "Needs your answer on Studio, Attic and 2 more"
        );
        let new = on(&["Studio", "Attic"]).far_news(&on(&["Studio"]));
        assert_eq!(new.as_deref(), Some("Needs your answer on Attic"));
    }
}
