use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use super::{Card, Happening, Headline, Home, Own, Saying, Tally, Who, Written, plain};
use crate::board::Board;
use crate::deed::Stand;
use crate::fmt;
use crate::helpers::Helper;
use crate::linked::{Pull, item};
use crate::model::{Project, Status, Thread};
use crate::needs::{Need, copy, needs, step};
use crate::page::{Action, Tone};

pub(super) const LISTED: usize = 50;
const LINE: usize = 120;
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
            id: format!("thread/{}", copy(thread).id),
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

    fn elsewhere(&self, helper: &Helper, top: &Thread) -> Happening {
        let line = format!("Its agent on {} asks. Answer it there: {}", helper.on, helper.title);
        Happening {
            id: format!("helper/{}/{}", top.id, helper.id),
            stand: Stand::NeedsYou,
            word: Stand::NeedsYou.word().to_owned(),
            project: self.project(top),
            title: top.title.clone(),
            line: plain(&line, LINE),
            since: helper.since,
            thread: Some(top.id.clone()),
            place: helper.place(),
            ..Happening::default()
        }
    }

    fn trouble(&self, need: &Need<'_>, asks: Option<&str>) -> Happening {
        if let Some(helper) = need.far {
            return self.elsewhere(helper, need.at);
        }
        let why = match (need.stand, need.of.held_up()) {
            (Stand::Failed, _) => need.of.error.as_deref(),
            (_, Some((why, _))) => Some(why),
            _ => asks,
        };
        let stood = (need.stand, need.since);
        Happening {
            project: self.project(need.at),
            title: need.at.title.clone(),
            thread: Some(need.at.id.clone()),
            ..self.entry(need.of, stood, need.stand.word(), why.unwrap_or_default())
        }
    }

    fn ended(&self, thread: &Thread, pulls: &[(Pull, u64)]) -> Option<u64> {
        let rests = thread.status == Status::Idle && thread.limit.is_none();
        let ended = thread.finished.filter(|at| rests && *at >= self.today);
        ended.max(pulls.iter().map(|(_, at)| *at).max())
    }

    fn finished(&self, thread: &Thread, pulls: &[(Pull, u64)], since: u64) -> Happening {
        let names: Vec<&str> = pulls.iter().map(|(p, _)| p.name.as_str()).collect();
        let word = if names.is_empty() { "Done" } else { "Merged" };
        let mut entry = self.entry(thread, (Stand::Done, since), word, &names.join(", "));
        entry.place = pulls.first().and_then(|(p, _)| p.place.clone());
        entry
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

fn listed(thread: &Thread) -> bool {
    !thread.archived && thread.moved.is_none()
}

fn wrong<'a>(given: &Given<'a>) -> (Vec<Happening>, BTreeSet<&'a str>) {
    let threads: Vec<&'a Thread> = given.subjects.iter().map(|s| s.thread).collect();
    let all = needs(&threads);
    let takes = |n: &&Need<'a>| n.stand == Stand::NeedsYou || n.at.id == n.of.id;
    let shown = all.iter().filter(takes).map(|n| n.at.id.as_str()).collect();
    let asks = given
        .subjects
        .iter()
        .filter_map(|s| Some((&s.thread.id, s.asks.as_deref()?)));
    let asks: BTreeMap<&String, &str> = asks.collect();
    let told = |n: &Need<'a>| given.trouble(n, asks.get(&n.of.id).copied());
    (all.iter().map(told).collect(), shown)
}

enum Late<'a> {
    Works(&'a Thread),
    Done(&'a Thread, Vec<(Pull, u64)>),
    Merged(&'a Thread, Pull),
}

impl Late<'_> {
    fn id(&self) -> String {
        match self {
            Self::Works(thread) | Self::Done(thread, _) => format!("thread/{}", thread.id),
            Self::Merged(_, pull) => format!("pull/{}", pull.link),
        }
    }

    fn written(&self, given: &Given<'_>, at: u64) -> Happening {
        match self {
            Self::Works(thread) => {
                let stood = thread.stand();
                given.entry(thread, stood, stood.0.word(), "")
            }
            Self::Done(thread, pulls) => given.finished(thread, pulls, at),
            Self::Merged(thread, pull) => given.merged(thread, pull, at),
        }
    }
}

type Found<'a> = Vec<(u64, String, Late<'a>)>;

fn found<'a>(all: &mut Found<'a>, at: u64, late: Late<'a>) {
    all.push((at, late.id(), late));
}

fn rest<'a>(given: &Given<'a>, taken: &BTreeSet<&str>) -> (Found<'a>, Found<'a>) {
    let threads = given.subjects.iter().map(|s| s.thread);
    let threads = threads.filter(|t| listed(t) && t.parent.is_none() && !t.control);
    let (idle, busy): (Vec<_>, Vec<_>) = threads.partition(|t| !taken.contains(t.id.as_str()) && !t.status.busy());
    let mut links: BTreeSet<String> = BTreeSet::new();
    let mut fresh = |thread: &Thread| -> Vec<(Pull, u64)> {
        let new = |merged: Option<u64>| merged.is_some_and(|at| at >= given.today);
        if !new(thread.merged) && !thread.linked.iter().any(|l| new(l.merged)) {
            return Vec::new();
        }
        let pulls = thread.pulls().into_iter().filter(|p| new(p.merged));
        let pulls = pulls.filter(|p| links.insert(step(item(&p.link))));
        pulls
            .filter_map(|p| Some((p.merged?, p)))
            .map(|(at, p)| (p, at))
            .collect()
    };
    let (mut now, mut done) = (Found::new(), Found::new());
    for thread in idle {
        let pulls = fresh(thread);
        if let Some(at) = given.ended(thread, &pulls) {
            found(&mut done, at, Late::Done(thread, pulls));
        }
    }
    for thread in busy {
        for (pull, at) in fresh(thread) {
            found(&mut done, at, Late::Merged(thread, pull));
        }
        if !taken.contains(thread.id.as_str()) {
            let begun = thread.working_since.unwrap_or_else(|| thread.stand().1);
            found(&mut now, begun, Late::Works(thread));
        }
    }
    now.sort_unstable_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    done.sort_unstable_by(|a, b| (Reverse(a.0), &a.1).cmp(&(Reverse(b.0), &b.1)));
    (now, done)
}

fn listing(given: &Given<'_>, all: &Found<'_>) -> Vec<Happening> {
    let first = all.iter().take(LISTED);
    first.map(|(at, _, late)| late.written(given, *at)).collect()
}

fn own<'a>(given: &'a Given<'_>, wrong: bool) -> impl Iterator<Item = &'a Own> {
    let live = given.written.entries.iter().filter(|e| e.until > given.now);
    live.filter(move |e| e.wrong == wrong)
}

fn all_wrong<'a>(given: &Given<'a>) -> (Vec<Happening>, BTreeSet<&'a str>) {
    let (mut all, taken) = wrong(given);
    all.extend(own(given, true).map(|e| given.own(e)));
    let kind = |e: &Happening| (e.by.is_some(), e.stand != Stand::Failed);
    all.sort_by_cached_key(|e| (kind(e), Reverse(e.since), e.id.clone()));
    (all, taken)
}

fn cut(all: &mut Vec<Happening>) {
    let mut seen = BTreeMap::new();
    all.retain(|e| {
        let count: &mut usize = seen.entry((e.by.is_some(), e.stand == Stand::Failed)).or_default();
        *count += 1;
        *count <= LISTED
    });
}

/// The ids of everything that is wrong, also of what is not listed.
#[must_use]
pub fn troubles(given: &Given<'_>) -> Vec<String> {
    all_wrong(given).0.into_iter().map(|e| e.id).collect()
}

/// What Home shows. The states come from the threads and pull requests; what was written only adds to them. What a helper or a side chat needs shows at the thread it belongs to.
#[must_use]
pub fn home(given: &Given<'_>) -> Home {
    let mut out = Home::default();
    let (wrong, taken) = all_wrong(given);
    out.wrong = wrong;
    let (now, done) = rest(given, &taken);
    (out.now, out.done) = (listing(given, &now), listing(given, &done));
    let own = own(given, false).filter(|e| e.at >= given.today);
    let own: Vec<Happening> = own.map(|e| given.own(e)).collect();
    let failed = |all: &[Happening]| all.iter().filter(|e| e.stand == Stand::Failed).count();
    out.count = Tally {
        failed: short(failed(&out.wrong)),
        asking: short(out.wrong.len() - failed(&out.wrong)),
        now: short(now.len()),
        done: short(done.len() + own.len()),
    };
    out.headline = given.headline(&out);
    out.cards = given.cards();
    out.done.extend(own);
    out.done.sort_by_cached_key(|e| (Reverse(e.since), e.id.clone()));
    cut(&mut out.wrong);
    cut(&mut out.done);
    out.more = Tally {
        failed: out.count.failed - short(failed(&out.wrong)),
        asking: out.count.asking - short(out.wrong.len() - failed(&out.wrong)),
        now: out.count.now - short(out.now.len()),
        done: out.count.done - short(out.done.len()),
    };
    out
}
