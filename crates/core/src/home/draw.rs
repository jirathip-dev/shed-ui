use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use super::{Card, Happening, Headline, Home, Own, Saying, Tally, Who, Written, plain};
use crate::board::Board;
use crate::deed::Stand;
use crate::fmt;
use crate::linked::{Pull, same_item};
use crate::model::{Project, Status, Thread};
use crate::page::{Action, Tone};

pub(super) const LISTED: usize = 50;
const LINE: usize = 120;
const DEEP: usize = 5;
const NUMBERS: [&str; 9] = ["Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten"];

/// A thread with what its agent asks, when it asks something.
#[derive(Debug, Clone)]
pub struct Subject<'a> {
    pub thread: &'a Thread,
    pub asks: Option<String>,
}

/// What Home is made of.
#[derive(Debug, Clone)]
pub struct Given<'a> {
    pub subjects: Vec<Subject<'a>>,
    pub projects: &'a [Project],
    pub boards: &'a [Board],
    pub written: &'a Written,
    pub now: u64,
    /// When today began for the person.
    pub today: u64,
}

fn many(count: usize, one: &str, more: &str) -> String {
    let named = count.checked_sub(2).and_then(|n| NUMBERS.get(n));
    match (count, named) {
        (1, _) => one.to_owned(),
        (_, Some(name)) => format!("{name} {more}"),
        (n, None) => format!("{n} {more}"),
    }
}

fn short(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

impl Given<'_> {
    fn name(&self, who: &Who) -> String {
        let of = |id: &String| self.subjects.iter().find(|s| s.thread.id == *id);
        let titled = who.thread.as_ref().and_then(of).map(|s| s.thread.title.clone());
        titled.unwrap_or_else(|| who.name.clone())
    }

    fn project(&self, thread: &Thread) -> String {
        if let Some(own) = self.projects.iter().find(|p| Some(&p.id) == thread.project.as_ref()) {
            return own.name.clone();
        }
        let folder = fmt::folder_name(&thread.cwd);
        if folder == fmt::NO_PROJECT { "" } else { folder }.to_owned()
    }

    fn said(&self, thread: &Thread, (stand, since): (Stand, u64)) -> Option<String> {
        let line = self.written.lines.get(&thread.id).filter(|l| l.until > self.now)?;
        let begun = thread.working_since.unwrap_or_default();
        let stale = match stand {
            Stand::NeedsYou | Stand::Failed => line.at < since,
            _ => line.at < begun,
        };
        (!stale).then(|| line.text.clone())
    }

    fn entry(&self, thread: &Thread, stood: (Stand, u64), word: &str, line: &str) -> Happening {
        let (said, own) = (self.said(thread, stood), plain(line, LINE));
        let wrong = matches!(stood.0, Stand::NeedsYou | Stand::Failed);
        Happening {
            id: format!("thread/{}", thread.id),
            stand: stood.0,
            word: word.to_owned(),
            project: self.project(thread),
            title: thread.title.clone(),
            why: if wrong && said.is_some() {
                own.clone()
            } else {
                String::new()
            },
            line: said.unwrap_or(own),
            since: stood.1,
            thread: Some(thread.id.clone()),
            ..Happening::default()
        }
    }

    fn own(&self, own: &Own) -> Happening {
        let stand = if own.wrong { Stand::Failed } else { Stand::Done };
        let gone = Action::new("Remove", "home.drop").arg("id", &own.id);
        Happening {
            id: format!("own/{}", own.id),
            stand,
            word: if own.word.is_empty() {
                stand.word().to_owned()
            } else {
                own.word.clone()
            },
            project: own.project.clone(),
            title: own.title.clone(),
            line: own.line.clone(),
            since: own.at,
            link: own.link.clone(),
            by: Some(self.name(&own.by)),
            actions: vec![gone],
            ..Happening::default()
        }
    }

    fn merged(&self, thread: &Thread, pull: &Pull, at: u64) -> Happening {
        Happening {
            id: format!("pull/{}", pull.link),
            stand: Stand::Done,
            word: "Merged".into(),
            project: self.project(thread),
            title: pull.title.clone(),
            line: pull.name.clone(),
            since: at,
            thread: Some(thread.id.clone()),
            place: pull.place.clone(),
            link: Some(pull.link.clone()),
            ..Happening::default()
        }
    }

    fn trouble(&self, subject: &Subject<'_>, top: &Thread) -> Option<Happening> {
        let thread = subject.thread;
        let stood = thread.stand();
        let away = |t: &Thread| t.settled || t.snoozed.is_some();
        let why = match stood.0 {
            Stand::NeedsYou => match thread.held_up() {
                Some(_) if away(top) => return None,
                Some((why, _)) => why,
                None => subject.asks.as_deref().unwrap_or_default(),
            },
            Stand::Failed if !away(thread) && !away(top) => thread.error.as_deref().unwrap_or_default(),
            _ => return None,
        };
        let entry = self.entry(thread, stood, stood.0.word(), why);
        Some(Happening {
            project: self.project(top),
            title: top.title.clone(),
            thread: Some(top.id.clone()),
            ..entry
        })
    }

    fn finished(&self, thread: &Thread, pulls: &[(Pull, u64)]) -> Option<Happening> {
        let rests = thread.status == Status::Idle && thread.limit.is_none();
        let ended = thread.finished.filter(|at| rests && *at >= self.today);
        let last = pulls.iter().map(|(_, at)| *at).max();
        let since = ended.max(last)?;
        let names: Vec<&str> = pulls.iter().map(|(p, _)| p.name.as_str()).collect();
        let word = if names.is_empty() { "Done" } else { "Merged" };
        let mut entry = self.entry(thread, (Stand::Done, since), word, &names.join(", "));
        entry.place = pulls.first().and_then(|(p, _)| p.place.clone());
        Some(entry)
    }

    fn headline(&self, home: &Home) -> Headline {
        let count = home.count;
        let own = Headline {
            text: match (count.failed, count.asking) {
                (0, 0) => "All good".into(),
                (0, asking) => many(
                    asking.try_into().unwrap_or(0),
                    "One thread needs you",
                    "threads need you",
                ),
                (failed, _) => many(
                    failed.try_into().unwrap_or(0),
                    "One thing went wrong",
                    "things went wrong",
                ),
            },
            ..Headline::default()
        };
        let newer = |e: &Happening, said: &Saying| e.since > said.at || !said.knew.contains(&e.id);
        let said = self.written.headline.as_ref().filter(|said| {
            let over = !said.knew.is_empty() && home.wrong.is_empty();
            said.until > self.now && !over && !home.wrong.iter().any(|e| newer(e, said))
        });
        let Some(said) = said else { return own };
        Headline {
            text: said.text.clone(),
            still: (!home.wrong.is_empty() && own.text != said.text).then_some(own.text),
            by: Some(self.name(&said.by)),
            thread: said.by.thread.clone(),
            at: Some(said.at),
            actions: vec![Action::new("Remove", "home.quiet")],
        }
    }

    fn cards(&self) -> Vec<Card> {
        let mut boards: Vec<&Board> = self.boards.iter().collect();
        boards.sort_by_key(|b| Reverse(b.written));
        let about = |board: &Board| {
            let thread = self.subjects.iter().find(|s| s.thread.id == board.thread);
            let app = || self.written.cards.get(&board.id).map(|w| w.name.clone());
            thread.map(|s| self.project(s.thread)).or_else(app).unwrap_or_default()
        };
        let gone = |board: &Board| {
            Action::new("Delete", "home.card")
                .arg("id", &board.id)
                .tone(Tone::Bad)
                .confirm("Delete this card? It goes from every Home Screen too.")
        };
        let card = |board: &&Board| Card {
            board: (*board).clone(),
            about: about(board),
            actions: vec![gone(board)],
        };
        boards.iter().map(card).collect()
    }
}

type Known<'a, 'b> = BTreeMap<&'a str, &'b Subject<'a>>;

fn top<'a>(of: &Subject<'a>, known: &Known<'a, '_>) -> &'a Thread {
    let above = |t: &&'a Thread| Some(known.get(t.parent.as_deref()?)?.thread);
    std::iter::successors(Some(of.thread), |t| above(t))
        .take(DEEP)
        .last()
        .unwrap_or(of.thread)
}

fn listed(thread: &Thread) -> bool {
    !thread.archived && thread.moved.is_none()
}

fn wrong<'a>(given: &Given<'a>) -> (Vec<Happening>, BTreeSet<&'a str>) {
    let known: Known<'a, '_> = given.subjects.iter().map(|s| (s.thread.id.as_str(), s)).collect();
    let (mut all, mut taken) = (Vec::new(), BTreeSet::new());
    for subject in given.subjects.iter().filter(|s| listed(s.thread)) {
        let top = top(subject, &known);
        let Some(entry) = given.trouble(subject, top).filter(|_| listed(top)) else {
            continue;
        };
        if entry.stand == Stand::NeedsYou || top.id == subject.thread.id {
            taken.insert(top.id.as_str());
        }
        all.push(entry);
    }
    (all, taken)
}

fn rest(given: &Given<'_>, taken: &BTreeSet<&str>) -> (Vec<Happening>, Vec<Happening>) {
    let threads = given.subjects.iter().map(|s| s.thread);
    let threads = threads.filter(|t| listed(t) && t.parent.is_none());
    let (idle, busy): (Vec<_>, Vec<_>) = threads.partition(|t| !taken.contains(t.id.as_str()) && !t.status.busy());
    let mut links: Vec<String> = Vec::new();
    let mut fresh = |thread: &Thread| -> Vec<(Pull, u64)> {
        let new = |p: Pull| {
            let at = p.merged.filter(|at| *at >= given.today)?;
            let seen = links.iter().any(|l| same_item(l, &p.link));
            links.push(p.link.clone());
            (!seen).then_some((p, at))
        };
        thread.pulls().into_iter().filter_map(new).collect()
    };
    let mut done: Vec<Happening> = Vec::new();
    for thread in idle {
        done.extend(given.finished(thread, &fresh(thread)));
    }
    let mut now = Vec::new();
    for thread in busy {
        done.extend(fresh(thread).iter().map(|(p, at)| given.merged(thread, p, *at)));
        if !taken.contains(thread.id.as_str()) {
            let stood = thread.stand();
            let begun = thread.working_since.unwrap_or(stood.1);
            now.push((begun, given.entry(thread, stood, stood.0.word(), "")));
        }
    }
    now.sort_by_key(|(begun, e): &(u64, Happening)| (*begun, e.id.clone()));
    (now.into_iter().map(|(_, e)| e).collect(), done)
}

fn whole(given: &Given<'_>) -> Home {
    let mut out = Home::default();
    let (troubles, taken) = wrong(given);
    out.wrong = troubles;
    (out.now, out.done) = rest(given, &taken);
    let live = given.written.entries.iter().filter(|e| e.until > given.now);
    for own in live {
        if own.wrong {
            out.wrong.push(given.own(own));
        } else if own.at >= given.today {
            out.done.push(given.own(own));
        }
    }
    let kind = |e: &Happening| (e.by.is_some(), e.stand != Stand::Failed);
    out.wrong.sort_by_key(|e| (kind(e), Reverse(e.since), e.id.clone()));
    out.done.sort_by_key(|e| (Reverse(e.since), e.id.clone()));
    let failed = out.wrong.iter().filter(|e| e.stand == Stand::Failed).count();
    out.count = Tally {
        failed: short(failed),
        asking: short(out.wrong.len() - failed),
        now: short(out.now.len()),
        done: short(out.done.len()),
    };
    out.headline = given.headline(&out);
    out.cards = given.cards();
    out
}

fn cut(all: &mut Vec<Happening>) -> usize {
    let (before, mut seen) = (all.len(), BTreeMap::new());
    all.retain(|e| {
        let count: &mut usize = seen.entry((e.by.is_some(), e.stand == Stand::Failed)).or_default();
        *count += 1;
        *count <= LISTED
    });
    before - all.len()
}

/// The ids of everything that is wrong, also of what is not listed.
#[must_use]
pub fn troubles(given: &Given<'_>) -> Vec<String> {
    whole(given).wrong.into_iter().map(|e| e.id).collect()
}

/// What Home shows. The states come from the threads and pull requests; what was written only adds to them. What a helper or a side chat needs shows at the thread it belongs to.
#[must_use]
pub fn home(given: &Given<'_>) -> Home {
    let mut out = whole(given);
    let failed = |all: &[Happening]| short(all.iter().filter(|e| e.stand == Stand::Failed).count());
    cut(&mut out.wrong);
    out.more = Tally {
        failed: out.count.failed - failed(&out.wrong),
        asking: out.count.asking - (short(out.wrong.len()) - failed(&out.wrong)),
        now: short(cut(&mut out.now)),
        done: short(cut(&mut out.done)),
    };
    out
}
