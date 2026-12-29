use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Value, json};
use shed_ui_core::fmt;

use super::{Computer, QUICK};
use crate::health::almost_full;
use crate::hub::{Hub, World};
use crate::now;
use crate::outside::{Level, SILENT, UNANSWERED};
use crate::trouble::{Silence, What, Words};

const SELDOM: u64 = 10 * 60;
const OFTEN: u64 = 2 * 60;
const AGAIN: u64 = 60;
const TRIES: u32 = 3;
const NAMED: usize = 60;

#[derive(Debug, Clone, Copy, Default)]
struct Round {
    next: Option<u64>,
    touched: u64,
}

/// When each linked computer is asked again how it is.
#[derive(Default)]
pub struct Rounds(Mutex<BTreeMap<String, Round>>);

impl Rounds {
    fn all(&self) -> MutexGuard<'_, BTreeMap<String, Round>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take(&self, computer: &str, now: u64, hurry: bool) -> bool {
        let mut all = self.all();
        let known = all.get(computer).copied();
        let due = known.is_none_or(|r| r.next.is_some_and(|at| at <= now || hurry));
        if due {
            all.entry(computer.to_owned()).or_default().next = None;
        }
        due
    }

    fn rest(&self, computer: &str, until: u64) {
        self.all().entry(computer.to_owned()).or_default().next = Some(until);
    }

    fn touch(&self, computer: &str) {
        let mut all = self.all();
        let round = all.entry(computer.to_owned()).or_default();
        (round.next, round.touched) = (Some(0), round.touched + 1);
    }

    fn touched(&self, computer: &str) -> u64 {
        self.all().get(computer).map_or(0, |r| r.touched)
    }

    fn follow(&self, linked: &[String]) {
        self.all().retain(|id, _| linked.contains(id));
    }
}

type Titles = BTreeMap<String, String>;

/// What a linked computer just said of a thread there: `Took` is that it took what it was asked, which ends no turn.
#[derive(Debug, Clone, Copy)]
pub enum Heard<'a> {
    Works(&'a str),
    Over,
    Took,
}

enum Said {
    How(Value),
    Nothing,
    No,
}

fn running(titles: &[String]) -> String {
    let named = |title: &String| format!("“{}”", fmt::plain(title, NAMED));
    match titles {
        [] => String::new(),
        [one] => format!("{} was running there", named(one)),
        [one, rest @ ..] => format!("{} and {} more were running there", named(one), rest.len()),
    }
}

fn still_runs(thread: &Value) -> bool {
    let status = thread.get("status").and_then(Value::as_str);
    matches!(status, Some("working" | "starting" | "waits for the person"))
}

fn too_soon(silent: Option<Silence>, now: u64) -> bool {
    silent.is_some_and(|s| now.abs_diff(s.at) < AGAIN)
}

fn ours_there(how: &Value) -> Option<Titles> {
    let ours = how.get("ours")?.as_object()?.iter();
    let title = |(id, title): (&String, &Value)| Some((id.clone(), title.as_str()?.to_owned()));
    Some(ours.filter_map(title).collect())
}

/// What to say of a disk with so much space left; nothing while there is enough.
pub fn disk(name: &str, free: u64, was: bool, place: &str) -> Option<Words> {
    almost_full(free, was).then(|| Words {
        text: format!("{name} is almost full"),
        about: format!("{} left on its disk", fmt::size(free)),
        place: place.to_owned(),
    })
}

impl Computer {
    fn still(&self, mut known: Titles) -> Titles {
        known.retain(|id, _| {
            let asked = json!({"thread": id, "messages": 1});
            match self.call_within(QUICK, Level::Read, "thread_read", &asked) {
                Ok(told) => told.get("structuredContent").is_none_or(still_runs),
                Err(no) => no.0.contains(SILENT) || no.0.contains(UNANSWERED),
            }
        });
        known
    }

    fn how(&self) -> Said {
        let asked = json!({"room": true});
        match self.call_within(QUICK, Level::Read, "threads", &asked) {
            Ok(told) => Said::How(told.get("structuredContent").cloned().unwrap_or_default()),
            Err(no) if no.0.contains(SILENT) || no.0.contains(UNANSWERED) => Said::Nothing,
            Err(_) => Said::No,
        }
    }

    fn page(&self) -> String {
        format!("computer/{}", self.id)
    }
}

impl World {
    fn work_there(&self, computer: &str) -> Vec<String> {
        let mut titles = self.troubles.ours.get(computer).cloned().unwrap_or_default();
        let live = self.threads.values().filter(|l| !l.record.thread.archived);
        for helper in live.flat_map(|l| &l.record.thread.helpers) {
            if helper.computer != computer {
                continue;
            }
            let id = helper.thread.as_ref().unwrap_or(&helper.id);
            if helper.runs() {
                titles.insert(id.clone(), helper.title.clone());
            } else {
                titles.remove(id);
            }
        }
        titles.into_values().collect()
    }
}

impl Hub {
    /// Remember what that computer itself said of a thread there. An answer to an earlier question changes nothing of it any more.
    pub fn told_there(&self, there: &Computer, thread: &str, heard: Heard<'_>) {
        let mut world = self.world();
        if !world.still_links(there) {
            return;
        }
        world.trouble(&|e| self.emit(e), |known| {
            known.silent.remove(&there.id);
            known.note(What::Away(&there.id), None);
            let ours = known.ours.entry(there.id.clone()).or_default();
            match heard {
                Heard::Works(words) => {
                    let title = || fmt::plain(&fmt::title_from(words), NAMED);
                    ours.entry(thread.to_owned()).or_insert_with(title);
                }
                Heard::Over => drop(ours.remove(thread)),
                Heard::Took => {}
            }
            known.ours.retain(|_, ours| !ours.is_empty());
        });
        self.rounds.touch(&there.id);
    }

    fn heard_how(&self, there: &Computer, how: &Value, (touched, ours): (u64, Titles)) -> bool {
        let free = how.get("disk").and_then(Value::as_u64);
        let mut world = self.world();
        if !world.still_links(there) {
            return true;
        }
        let id = there.id.as_str();
        if touched != self.rounds.touched(id) {
            return false;
        }
        world.trouble(&|e| self.emit(e), |known| {
            known.note(What::Away(id), None);
            known.ours.insert(id.to_owned(), ours);
            known.ours.retain(|_, ours| !ours.is_empty());
            if let Some(free) = free {
                let was = known.has(What::Disk(id));
                known.note(What::Disk(id), disk(&there.name, free, was, &there.page()));
            }
        });
        true
    }

    fn heard_no(&self, there: &Computer, touched: u64) {
        let mut world = self.world();
        if touched == self.rounds.touched(&there.id) {
            world.trouble(&|e| self.emit(e), |known| known.note(What::Away(&there.id), None));
        }
    }

    fn heard_nothing(&self, there: &Computer, (touched, tries): (u64, u32)) -> bool {
        let mut world = self.world();
        let titles = world.work_there(&there.id);
        let newest = touched == self.rounds.touched(&there.id);
        if !world.still_links(there) || !newest || (tries < TRIES && !titles.is_empty()) {
            return !titles.is_empty();
        }
        let words = (!titles.is_empty()).then(|| Words {
            text: format!("{} cannot be reached", there.name),
            about: running(&titles),
            place: there.page(),
        });
        world.trouble(&|e| self.emit(e), |known| known.note(What::Away(&there.id), words));
        !titles.is_empty()
    }

    fn count_silence(&self, there: &Computer, touched: u64, silent: bool) -> u32 {
        let mut world = self.world();
        if !world.still_links(there) || touched != self.rounds.touched(&there.id) {
            return 0;
        }
        world.trouble(&|e| self.emit(e), |known| {
            let tries = known.silent.remove(&there.id).map_or(0, |s| s.tries);
            if silent {
                let (tries, at) = (tries.saturating_add(1), now());
                known.silent.insert(there.id.clone(), Silence { tries, at });
            }
        });
        world.troubles.silent.get(&there.id).map_or(0, |s| s.tries)
    }

    /// Ask a linked computer how it is. Returns when to ask again.
    pub fn ask_how(&self, computer: &str) -> u64 {
        let Some(there) = self.computers().into_iter().find(|c| c.id == computer) else {
            return now() + SELDOM;
        };
        let touched = self.rounds.touched(computer);
        let known = self.world().troubles.ours.get(computer).cloned();
        let said = there.how();
        let tries = self.count_silence(&there, touched, matches!(said, Said::Nothing));
        let works = match said {
            Said::How(how) => {
                let ours = ours_there(&how).unwrap_or_else(|| there.still(known.unwrap_or_default()));
                if !self.heard_how(&there, &how, (touched, ours)) {
                    return 0;
                }
                let works = !self.world().work_there(computer).is_empty();
                return now() + if works { OFTEN } else { SELDOM };
            }
            Said::No => {
                self.heard_no(&there, touched);
                false
            }
            Said::Nothing => self.heard_nothing(&there, (touched, tries)),
        };
        now() + if works { AGAIN } else { SELDOM }
    }

    /// Ask every linked computer now and then how it is, each at its own pace.
    pub fn mind_computers(self: &Arc<Self>, now: u64) {
        let linked: Vec<String> = self.computers().into_iter().map(|c| c.id).collect();
        self.rounds.follow(&linked);
        for computer in linked {
            let (silent, lost) = {
                let world = self.world();
                let lost = matches!(world.away.get(&computer), Some(Some(_)));
                (world.troubles.silent.get(&computer).copied(), lost)
            };
            if too_soon(silent, now) || !self.rounds.take(&computer, now, lost && silent.is_none()) {
                continue;
            }
            let hub = Arc::clone(self);
            std::thread::spawn(move || {
                let next = hub.ask_how(&computer);
                hub.rounds.rest(&computer, next);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_is_asked_at_its_own_pace_and_at_once_when_its_agents_fall_silent() {
        let rounds = Rounds::default();
        assert!(rounds.take("a", 10, false) && !rounds.take("a", 10_000, true));
        rounds.rest("a", 600);
        assert!(!rounds.take("a", 599, false) && rounds.take("a", 100, true));
        rounds.rest("a", 700);
        assert!(!rounds.take("a", 100, false), "it was asked since");
        rounds.follow(&[]);
        assert!(rounds.take("a", 0, false));
    }

    #[test]
    fn a_silent_computer_is_asked_a_minute_later_at_the_earliest_also_after_a_restart() {
        let silent = Some(Silence { tries: 2, at: 1_000 });
        assert!(too_soon(silent, 1_000) && too_soon(silent, 1_059) && !too_soon(silent, 1_060));
        assert!(!too_soon(silent, 0) && !too_soon(None, 1_000));
        let rounds = Rounds::default();
        rounds.rest("a", 600);
        rounds.touch("a");
        assert!(rounds.touched("a") == 1 && rounds.take("a", 0, false));
    }

    #[test]
    fn a_warning_names_the_work_that_ran_there() {
        let titles = |all: &[&str]| running(&all.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>());
        assert_eq!(titles(&["Faster\nfirst load"]), "“Faster first load” was running there");
        assert_eq!(titles(&["A", "B", "C"]), "“A” and 2 more were running there");
    }
}
