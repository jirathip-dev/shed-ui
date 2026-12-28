use std::collections::BTreeMap;

use crate::deed::Stand;
use crate::model::{Status, Thread};
use crate::shelf::tops;

/// Something for which the person has to do something: a question, a failure, or work that does not go on by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Need<'a> {
    /// The thread, helper or side chat that needs them.
    pub of: &'a Thread,
    /// The thread of the lists where that shows.
    pub at: &'a Thread,
    /// [`Stand::NeedsYou`] or [`Stand::Failed`].
    pub stand: Stand,
    pub since: u64,
}

const fn listed(thread: &Thread) -> bool {
    !thread.archived && thread.moved.is_none()
}

const fn away(thread: &Thread) -> bool {
    thread.settled || thread.snoozed.is_some()
}

/// Everything that needs the person, for Home and for every list. A question always counts. The rest ends when the thread is settled, snoozed or works again.
#[must_use]
pub fn needs<'a>(threads: &[&'a Thread]) -> Vec<Need<'a>> {
    let tops = tops(threads);
    let need = |of: &'a Thread| {
        let (at, (stand, since)) = (*tops.get(of.id.as_str())?, of.stand());
        let counts = match stand {
            Stand::NeedsYou => of.held_up().is_none() || !away(at),
            Stand::Failed => !away(of) && !away(at),
            _ => false,
        };
        (counts && listed(of) && listed(at)).then_some(Need { of, at, stand, since })
    };
    threads.iter().filter_map(|t| need(t)).collect()
}

/// Where a thread of the lists stands in them: `Open` is what a person orders, `Working` has no place of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Open,
    Working,
    Settled,
    Snoozed,
}

/// The threads that stand open in the lists, also one that was settled or snoozed and needs the person again. The apps show these and the service orders them.
#[must_use]
pub fn standing<'a>(threads: &[&'a Thread]) -> Vec<&'a Thread> {
    let calls = Raised::new(threads);
    let open = |t: &&&Thread| {
        let listed = !t.archived && t.parent.is_none();
        listed && matches!(calls.section(t).1, Section::Open | Section::Working)
    };
    threads.iter().filter(open).copied().collect()
}

/// What needs the person, by the thread of the lists where it shows. Every row that says how a thread stands asks here first.
#[derive(Debug, Clone, Default)]
pub struct Raised<'a>(BTreeMap<&'a str, Call>);

#[derive(Debug, Clone, Copy, Default)]
struct Call {
    asks: Option<u64>,
    failed: Option<u64>,
}

impl<'a> Raised<'a> {
    #[must_use]
    pub fn new(threads: &[&'a Thread]) -> Self {
        let mut all: BTreeMap<&str, Call> = BTreeMap::new();
        for need in needs(threads) {
            let call = all.entry(step(&need.at.id)).or_default();
            let since = match need.stand {
                Stand::Failed => &mut call.failed,
                _ if need.of.id == need.at.id => continue,
                _ => &mut call.asks,
            };
            *since = Some(need.since).max(*since);
        }
        Self(all)
    }

    /// Whether it, a side chat or a helper of it needs the person.
    #[must_use]
    pub fn holds(&self, thread: &Thread) -> bool {
        self.0.contains_key(step(thread.id.as_str()))
    }

    /// The thread as a list shows it, and the section it is in.
    #[must_use]
    pub fn section(&self, thread: &Thread) -> (Thread, Section) {
        let thread = self.raise(thread);
        let held = thread.status == Status::Approval;
        let section = if thread.snoozed.is_some() && !held {
            Section::Snoozed
        } else if thread.status.busy() && !held && !thread.pinned && thread.group.is_none() {
            Section::Working
        } else if thread.settled && !held {
            Section::Settled
        } else {
            Section::Open
        };
        (thread, section)
    }

    /// The thread as a list shows it: what needs the person wins over what it does itself.
    #[must_use]
    pub fn raise(&self, thread: &Thread) -> Thread {
        let mut out = thread.clone();
        let call = self.0.get(step(thread.id.as_str())).copied().unwrap_or_default();
        let own = matches!(thread.stand().0, Stand::NeedsYou | Stand::Failed);
        if let Some(since) = call.asks.filter(|_| thread.status != Status::Approval) {
            (out.status, out.stood) = (Status::Approval, Some(since));
        } else if let Some(since) = call.failed.filter(|_| !own) {
            (out.status, out.stood) = (Status::Failed, Some(since));
        }
        out
    }
}

#[cfg(test)]
thread_local! {
    pub static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn step<T>(it: T) -> T {
    #[cfg(test)]
    STEPS.set(STEPS.get() + 1);
    it
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ListOrder, Project, Store};

    fn store(threads: Vec<Thread>) -> Store {
        let mut store = Store::default();
        store.snapshot.threads = threads;
        store
    }

    #[test]
    fn a_row_says_what_needs_the_person_wherever_it_stands_and_whatever_it_does() {
        let child = |of: &str, status, stood| Thread {
            id: format!("{of} {stood}"),
            parent: Some(of.into()),
            stood: Some(stood),
            status,
            ..Thread::default()
        };
        let top = |id: &str, pinned, group: Option<&str>| Thread {
            id: id.into(),
            pinned,
            group: group.map(str::to_owned),
            status: Status::Working,
            updated: 52,
            ..Thread::default()
        };
        let store = store(vec![
            top("t1", true, None),
            child("t1", Status::Failed, 500),
            top("t2", false, Some("Launch")),
            child("t2", Status::Failed, 600),
            top("t3", true, None),
            child("t3", Status::Failed, 800),
            child("t3", Status::Approval, 700),
            top("t4", false, None),
        ]);
        let want = [
            ("t1", Stand::Failed, 500),
            ("t2", Stand::Failed, 600),
            ("t3", Stand::NeedsYou, 700),
            ("t4", Stand::Working, 52),
        ];
        let told = |all: Vec<Thread>| {
            let mut tops: Vec<Thread> = all.into_iter().filter(|t| t.parent.is_none()).collect();
            tops.sort_by(|a, b| a.id.cmp(&b.id));
            let of = |t: &Thread| (t.id.clone(), t.stand().0, t.stand().1);
            tops.iter().map(of).collect::<Vec<_>>()
        };
        let want = want.map(|(id, stand, since)| (id.to_owned(), stand, since));
        for order in ListOrder::ALL {
            let parts = store.parts("", None, order);
            assert_eq!(parts.iter().map(|p| p.working).sum::<u32>(), 1, "{order:?}");
            let rows = parts.into_iter().flat_map(|p| p.threads).collect();
            assert_eq!(told(rows), want, "{order:?}");
        }
        assert_eq!(told(store.raised()), want);
    }

    #[test]
    fn a_long_list_looks_a_few_times_at_each_thread_and_not_at_all_of_them() {
        let status = [Status::Idle, Status::Working, Status::Approval, Status::Failed];
        let one = |n: usize| Thread {
            id: n.to_string(),
            status: status[n % 4],
            pinned: n.is_multiple_of(11),
            group: n.is_multiple_of(2).then(|| (n % 100).to_string()),
            parent: (n >= 500).then(|| (n + 1).to_string()),
            project: Some((n % 300).to_string()),
            ..Thread::default()
        };
        let mut store = store((0..1_000).map(one).collect());
        store.snapshot.projects = (0..300)
            .map(|n: usize| Project {
                id: n.to_string(),
                ..Project::default()
            })
            .collect();
        for order in ListOrder::ALL {
            STEPS.set(0);
            assert!(store.parts("", None, order).len() > 1);
            let steps = STEPS.get();
            assert!((1_000..20_000).contains(&steps), "{order:?}: {steps}");
        }
    }
}
