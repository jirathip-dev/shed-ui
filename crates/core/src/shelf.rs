use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::fmt::plain;
use crate::model::Thread;
use crate::needs::{sort, standing, step};

const SECOND: u64 = 1_000_000;
const LONGEST: usize = 60;

/// Where a thread stood, to put it back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shelf {
    pub thread: String,
    pub pinned: bool,
    pub settled: bool,
    pub archived: bool,
    pub snoozed: Option<u64>,
    pub group: Option<String>,
    pub rank: Option<u64>,
}

/// Threads next to each other that share a group, or have none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Run {
    pub group: Option<String>,
    pub threads: Vec<Thread>,
}

impl Thread {
    #[must_use]
    pub fn shelf(&self) -> Shelf {
        Shelf {
            thread: self.id.clone(),
            pinned: self.pinned,
            settled: self.settled,
            archived: self.archived,
            snoozed: self.snoozed,
            group: self.group.clone(),
            rank: self.rank,
        }
    }

    /// Whether it is in the part of the list that a person orders.
    #[must_use]
    pub const fn is_shelved(&self) -> bool {
        !self.settled && !self.archived && self.snoozed.is_none() && self.parent.is_none()
    }

    /// Be a thread of the lists, and no side chat or helper any more.
    pub fn stand_alone(&mut self) {
        (self.parent, self.task) = (None, false);
    }

    /// Go to the top of the list, unless a person gave it a place that lasts.
    pub fn rise(&mut self, moment: u64) {
        if !self.pinned && self.group.is_none() {
            self.rank = Some(moment);
        }
    }

    /// A higher thread is nearer to the top. Without a place of its own, what happened last counts.
    #[must_use]
    pub fn height(&self) -> u64 {
        self.rank.unwrap_or_else(|| self.updated.saturating_mul(SECOND))
    }
}

/// The name of a group as every place writes it, so that two that look the same are the same; none when nothing is left.
#[must_use]
pub fn group_name(name: &str) -> Option<String> {
    Some(plain(name, LONGEST)).filter(|n| !n.is_empty())
}

/// The thread in the lists that a side chat or a helper belongs to; the thread itself when it is one. `known` finds a thread by its id.
#[must_use]
pub fn top<'a>(of: &'a Thread, known: impl Fn(&str) -> Option<&'a Thread>) -> &'a Thread {
    let mut seen = BTreeSet::from([of.id.as_str()]);
    let above = |t: &&'a Thread| known(t.parent.as_deref()?).filter(|p| seen.insert(&p.id));
    std::iter::successors(Some(of), above).last().unwrap_or(of)
}

/// Finds [`top`] for many threads. Every line of ancestors is walked once.
#[derive(Debug, Clone)]
pub struct Tops<'a> {
    known: Vec<&'a Thread>,
    found: BTreeMap<&'a str, &'a Thread>,
}

impl<'a> Tops<'a> {
    #[must_use]
    pub fn new(threads: &[&'a Thread]) -> Self {
        let mut known = threads.to_vec();
        known.sort_unstable_by_key(|t| t.id.as_str());
        Self {
            known,
            found: BTreeMap::new(),
        }
    }

    fn above(&self, thread: &'a Thread) -> Option<&'a Thread> {
        let id = thread.parent.as_deref()?;
        let at = self.known.binary_search_by(|t| t.id.as_str().cmp(id)).ok()?;
        self.known.get(at).copied()
    }

    /// The thread in the lists that this one belongs to; itself when it is one.
    pub fn of(&mut self, thread: &'a Thread) -> &'a Thread {
        let (mut line, mut seen, mut at) = (Vec::new(), BTreeSet::new(), thread);
        let top = loop {
            if let Some(top) = self.found.get(step(at.id.as_str())) {
                break *top;
            }
            if !seen.insert(at.id.as_str()) {
                break line.last().copied().unwrap_or(at);
            }
            line.push(at);
            match self.above(at) {
                Some(above) => at = above,
                None => break at,
            }
        };
        if line.len() > 1 {
            self.found.extend(line.iter().map(|t| (t.id.as_str(), top)));
        }
        top
    }
}

/// Which place each group of a list has: what is pinned first, then groups by their highest thread, then what has no group.
#[derive(Debug, Clone)]
pub struct Heights<'a> {
    places: BTreeMap<(bool, &'a str), usize>,
    pinned: usize,
}

impl<'a> Heights<'a> {
    pub fn new(threads: impl Iterator<Item = &'a Thread>) -> Self {
        let mut tops: BTreeMap<(bool, &str), u64> = BTreeMap::new();
        for thread in threads {
            if let Some(group) = &thread.group {
                let top = tops.entry((thread.pinned, group)).or_default();
                *top = thread.height().max(*top);
            }
        }
        let mut all: Vec<((bool, &str), u64)> = tops.into_iter().collect();
        all.sort_unstable_by_key(|((pinned, group), top)| (Reverse(*pinned), Reverse(*top), *group));
        let pinned = all.iter().filter(|((pinned, _), _)| *pinned).count();
        let place = |(at, (group, _)): (usize, _)| (group, at);
        Self {
            places: all.into_iter().enumerate().map(place).collect(),
            pinned,
        }
    }

    /// What a thread is sorted by. Mostly the two numbers decide.
    #[must_use]
    pub fn key(&self, thread: &'a Thread) -> (usize, usize, Reverse<u64>, &'a str) {
        let last = if thread.pinned { self.pinned } else { self.places.len() };
        let group = thread.group.as_deref();
        let place = group.and_then(|group| self.places.get(&(thread.pinned, group)).copied());
        let part = usize::from(!thread.pinned);
        (part, place.unwrap_or(last), Reverse(sort(thread).height()), &thread.id)
    }
}

/// Order a list as [`Heights::key`] says.
pub fn arrange(threads: &mut [&Thread]) {
    let heights = Heights::new(threads.iter().copied());
    threads.sort_by_cached_key(|t| heights.key(t));
}

/// A list in order, cut where the group changes.
#[must_use]
pub fn runs(threads: Vec<Thread>) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let fits = |run: &Run, thread: &Thread| {
        let pinned = run.threads.last().map(|t| t.pinned);
        run.group == thread.group && pinned == Some(thread.pinned)
    };
    for thread in threads {
        match out.last_mut() {
            Some(run) if fits(run, &thread) => run.threads.push(thread),
            _ => out.push(Run {
                group: thread.group.clone(),
                threads: vec![thread],
            }),
        }
    }
    out
}

/// The new heights that put `moving` into `group`, above another thread or below all others there.
#[must_use]
pub fn put(rest: &[&Thread], moving: &[&Thread], group: Option<&str>, above: Option<&str>) -> Vec<(String, u64)> {
    let mut rest: Vec<&Thread> = rest.to_vec();
    rest.retain(|t| moving.iter().all(|m| m.id != t.id));
    arrange(&mut rest);
    let spot = above.and_then(|id| rest.iter().position(|t| t.id == id));
    let last = |fits: &dyn Fn(&Thread) -> bool| rest.iter().rposition(|t| fits(t)).map(|i| i + 1);
    let end = || match group {
        Some(name) => last(&|t| t.group.as_deref() == Some(name)).or_else(|| last(&|t| t.group.is_some())),
        None => Some(rest.len()),
    };
    let at = spot.or_else(end).unwrap_or_default();
    let (before, after) = rest.split_at_checked(at).unwrap_or((&rest, &[]));
    let stays = |t: &&Thread| (t.id.clone(), t.group.clone(), Some(t.height()));
    let moves = |t: &&Thread| (t.id.clone(), group.map(str::to_owned), None);
    let mut flat: Vec<_> = before.iter().map(stays).collect();
    flat.extend(moving.iter().map(moves));
    flat.extend(after.iter().map(stays));
    let mut names: Vec<Option<String>> = Vec::new();
    for (_, group, _) in &flat {
        if group.is_some() && !names.contains(group) {
            names.push(group.clone());
        }
    }
    flat.sort_by_key(|(_, group, _)| names.iter().position(|n| n == group).unwrap_or(names.len()));
    let mut out = Vec::new();
    let mut floor = 0;
    for (id, _, height) in flat.into_iter().rev() {
        floor = match height {
            Some(height) if height > floor => height,
            _ => {
                out.push((id, floor + 1));
                floor + 1
            }
        };
    }
    out
}

/// The new heights that put a whole group above another one, or below all others: among the pinned threads and among the rest.
#[must_use]
pub fn put_group(all: &[&Thread], group: &str, above: Option<&str>) -> Vec<(String, u64)> {
    if above == Some(group) {
        return Vec::new();
    }
    let (open, mut out) = (standing(all), Vec::new());
    for pinned in [false, true] {
        let peers = open.iter().filter(|t| t.pinned == pinned);
        let mut peers: Vec<&Thread> = peers.copied().collect();
        arrange(&mut peers);
        let of = |t: &&&Thread, name: &str| t.group.as_deref() == Some(name);
        let moving: Vec<&Thread> = peers.iter().filter(|t| of(t, group)).copied().collect();
        let first = above.map(|name| peers.iter().find(|t| of(t, name)).map(|t| t.id.as_str()));
        if !moving.is_empty() && first != Some(None) {
            out.extend(put(&peers, &moving, Some(group), first.flatten()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Status;

    fn thread(id: &str, group: Option<&str>, updated: u64) -> Thread {
        Thread {
            id: id.into(),
            group: group.map(str::to_owned),
            updated,
            ..Thread::default()
        }
    }

    fn moved(all: &mut [Thread], ids: &[&str], group: Option<&str>, above: Option<&str>) -> String {
        let heights = {
            let rest: Vec<&Thread> = all.iter().collect();
            let moving: Vec<&Thread> = ids.iter().filter_map(|id| all.iter().find(|t| t.id == *id)).collect();
            put(&rest, &moving, group, above)
        };
        for thread in all.iter_mut() {
            if ids.contains(&thread.id.as_str()) {
                thread.group = group.map(str::to_owned);
            }
            if let Some((_, height)) = heights.iter().find(|(id, _)| *id == thread.id) {
                thread.rank = Some(*height);
            }
        }
        order(all)
    }

    fn order(all: &[Thread]) -> String {
        let mut all: Vec<&Thread> = all.iter().collect();
        arrange(&mut all);
        all.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn the_thread_at_the_top_is_found_however_far_up_it_is() {
        let one = |id: usize, parent: Option<usize>| Thread {
            id: id.to_string(),
            parent: parent.map(|p| p.to_string()),
            ..Thread::default()
        };
        let mut all: Vec<Thread> = (0..40).map(|n: usize| one(n, n.checked_sub(1))).collect();
        all.extend([
            one(50, Some(51)),
            one(51, Some(50)),
            one(60, Some(60)),
            one(70, Some(71)),
        ]);
        let find = |id: &str| all.iter().find(|t| t.id == id);
        let of = |id: &str| top(find(id).unwrap(), find).id.clone();
        assert_eq!(["0", "7", "39"].map(of), ["0", "0", "0"]);
        assert_eq!(["50", "51", "60", "70"].map(of), ["51", "50", "60", "70"]);
        for all in [all.iter().collect::<Vec<_>>(), all.iter().rev().collect()] {
            let mut tops = Tops::new(&all);
            let mut of = |id: &str| tops.of(find(id).unwrap());
            assert!((0..40).all(|n| of(&n.to_string()).id == "0"));
            assert_eq!(["60", "70"].map(|id| of(id).id.as_str()), ["60", "70"]);
            assert!(["50", "51"].iter().all(|id| of(id).parent.is_some()));
        }
    }

    #[test]
    fn two_names_of_a_group_that_look_the_same_are_the_same() {
        let same = ["Big launch", "  Big launch ", "Big   launch", "Big\n launch\t"];
        assert!(same.iter().all(|n| group_name(n).as_deref() == Some("Big launch")));
        assert_eq!(["", " \n "].map(group_name), [None, None]);
        let long = group_name(&"é x".repeat(40)).unwrap();
        assert!(long.chars().count() <= 60 && group_name(&long).as_ref() == Some(&long));
    }

    #[test]
    fn a_thread_goes_where_it_is_put_and_the_others_keep_their_order() {
        let mut all = [
            thread("a", None, 5),
            thread("b", None, 4),
            thread("c", None, 3),
            thread("x", Some("G"), 2),
            thread("y", Some("G"), 1),
            thread("z", Some("H"), 1),
        ];
        assert_eq!(order(&all), "xyzabc");
        assert_eq!(moved(&mut all, &["c"], None, Some("a")), "xyzcab");
        assert_eq!(moved(&mut all, &["c"], None, Some("b")), "xyzacb");
        assert_eq!(moved(&mut all, &["a"], Some("G"), None), "xyazcb");
        assert_eq!(moved(&mut all, &["b"], Some("G"), Some("x")), "bxyazc");
        assert_eq!(moved(&mut all, &["z"], Some("H"), Some("b")), "zbxyac");
        assert_eq!(moved(&mut all, &["b", "x", "y", "a"], Some("G"), Some("z")), "bxyazc");
        assert_eq!(moved(&mut all, &["x"], None, None), "byazcx");
        assert_eq!(moved(&mut all, &["c"], Some("New"), None), "byazcx");
    }

    #[test]
    fn a_group_goes_above_another_whatever_stands_of_that_in_the_list() {
        let calls = |t: Thread| Thread {
            status: Status::Approval,
            ..t
        };
        let mut all = vec![
            thread("a", Some("A"), 9),
            calls(thread("b", Some("B"), 8)),
            Thread {
                settled: true,
                ..calls(thread("c", Some("C"), 7))
            },
            thread("d", Some("D"), 6),
            thread("e", Some("D"), 5),
            thread("z", None, 1),
        ];
        let go = |all: &mut Vec<Thread>, group: &str, above: Option<&str>| {
            let heights = put_group(&all.iter().collect::<Vec<_>>(), group, above);
            for (id, height) in heights {
                all.iter_mut().find(|t| t.id == id).unwrap().rank = Some(height);
            }
            order(all)
        };
        assert_eq!(go(&mut all, "D", Some("B")), "adebcz");
        assert_eq!(go(&mut all, "A", Some("C")), "debacz");
        assert_eq!(go(&mut all, "D", None), "bacdez");
        assert_eq!(go(&mut all, "B", Some("B")), "bacdez");
        assert_eq!(go(&mut all, "B", Some("Nobody")), "bacdez");
        assert!(all[2].settled && all.iter().all(|t| !t.pinned));
        for id in [0, 3] {
            all[id].pinned = true;
        }
        assert_eq!(go(&mut all, "D", Some("A")), "dabcez");
        assert_eq!(go(&mut all, "A", Some("D")), "adbcez");
    }

    #[test]
    fn a_group_goes_above_one_that_shows_only_because_a_side_chat_needs_the_person() {
        let mut quiet = thread("q", Some("Quiet"), 9);
        for put_away in [(true, None), (false, Some(99))] {
            (quiet.settled, quiet.snoozed) = put_away;
            let side = Thread {
                parent: Some("q".into()),
                status: Status::Approval,
                ..thread("s", None, 1)
            };
            let all = [
                quiet.clone(),
                side,
                thread("a", Some("A"), 5),
                thread("b", Some("B"), 4),
            ];
            let all: Vec<&Thread> = all.iter().collect();
            let moved: Vec<String> = put_group(&all, "B", Some("Quiet"))
                .into_iter()
                .map(|(id, _)| id)
                .collect();
            assert_eq!(moved, ["b"], "{put_away:?}");
            assert_eq!(put_group(&all[..1], "Quiet", None), []);
            let mut store = crate::Store::default();
            store.snapshot.threads = all.into_iter().cloned().collect();
            assert_eq!(store.groups(), ["A", "B", "Quiet"]);
            assert_eq!(store.members("Quiet").len(), 1);
        }
    }

    #[test]
    fn a_list_is_cut_at_each_group() {
        let all = vec![
            thread("x", Some("G"), 2),
            thread("y", Some("G"), 1),
            thread("a", None, 5),
        ];
        let cut: Vec<_> = runs(all).into_iter().map(|r| (r.group, r.threads.len())).collect();
        assert_eq!(cut, [(Some("G".to_owned()), 2), (None, 1)]);
    }
}
