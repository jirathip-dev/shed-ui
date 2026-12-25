use std::cmp::Reverse;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::Thread;

const SECOND: u64 = 1_000_000;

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

/// Order a list: what is pinned first, then groups whole, then the rest.
pub fn arrange(threads: &mut [&Thread]) {
    let mut tops: BTreeMap<(bool, String), u64> = BTreeMap::new();
    for thread in threads.iter() {
        if let Some(group) = &thread.group {
            let top = tops.entry((thread.pinned, group.clone())).or_default();
            *top = thread.height().max(*top);
        }
    }
    threads.sort_by_cached_key(|t| {
        let group = t.group.clone().unwrap_or_default();
        let top = tops.get(&(t.pinned, group.clone())).copied();
        (
            Reverse(t.pinned),
            Reverse(top),
            group,
            Reverse(t.height()),
            t.id.clone(),
        )
    });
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

#[cfg(test)]
mod tests {
    use super::*;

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
