use std::collections::{BTreeMap, BTreeSet};

use crate::deed::Stand;
use crate::helpers::Helper;
use crate::model::{Status, Thread};
use crate::row::{Row, Seat, Section};
use crate::shelf::Tops;
use crate::why::Why;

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
    /// The agent on another computer that asks, when it is one that works for `of`.
    pub far: Option<&'a Helper>,
}

const fn listed(thread: &Thread) -> bool {
    !thread.archived && thread.moved.is_none()
}

const fn away(thread: &Thread) -> bool {
    thread.settled || thread.snoozed.is_some()
}

/// Everything that needs the person, for every list. A question always counts. The rest ends when the thread is settled, snoozed or works again.
#[must_use]
pub fn needs<'a>(threads: &[&'a Thread]) -> Vec<Need<'a>> {
    let mut tops = Tops::new(threads);
    let need = |of: &'a Thread| {
        let (stand, since) = of.stand();
        if !matches!(stand, Stand::NeedsYou | Stand::Failed) || !listed(of) {
            return None;
        }
        let at = tops.of(of);
        let counts = match stand {
            Stand::NeedsYou => of.held_up().is_none() || !away(at),
            _ => !away(of) && !away(at),
        };
        (counts && listed(at)).then_some(Need {
            of,
            at,
            stand,
            since,
            far: None,
        })
    };
    let mut all: Vec<Need<'a>> = threads.iter().copied().filter_map(need).collect();
    for of in threads.iter().copied().filter(|t| listed(t)) {
        for helper in of.helpers.iter().filter(|h| h.asks()) {
            let at = tops.of(of);
            all.extend(listed(at).then_some(Need {
                of,
                at,
                stand: Stand::NeedsYou,
                since: helper.since,
                far: Some(helper),
            }));
        }
    }
    all
}

/// The threads that stand open in the lists, also one that was settled or snoozed and needs the person again. The apps show these and the service orders them.
#[must_use]
pub fn standing<'a>(threads: &[&'a Thread]) -> Vec<&'a Thread> {
    let calls = Raised::new(threads);
    let open = |t: &&&Thread| {
        let listed = !t.archived && t.parent.is_none();
        listed && matches!(calls.row(t).section(), Section::Open | Section::Working)
    };
    threads.iter().filter(open).copied().collect()
}

/// What needs the person and who works, by the thread of the lists where it shows. Every row that says how a thread stands asks here first.
#[derive(Debug, Clone, Default)]
pub struct Raised<'a>(
    BTreeMap<&'a str, Call<'a>>,
    BTreeMap<&'a str, Vec<Seat<'a>>>,
    BTreeSet<&'a str>,
);

#[derive(Debug, Clone, Copy, Default)]
struct Call<'a> {
    own: Option<Need<'a>>,
    asks: Option<Need<'a>>,
    failed: Option<Need<'a>>,
}

/// How many threads need the person, and what the row of the control thread says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeedYou {
    pub count: u32,
    pub text: String,
}

impl NeedYou {
    fn of(count: usize) -> Self {
        Self {
            count: u32::try_from(count).unwrap_or(u32::MAX),
            text: match count {
                0 => "Nothing needs you".to_owned(),
                1 => "1 needs you".to_owned(),
                n => format!("{n} need you"),
            },
        }
    }
}

fn at_work<'a>(threads: &[&'a Thread]) -> BTreeMap<&'a str, Vec<Seat<'a>>> {
    let mut all: BTreeMap<&str, Vec<Seat<'a>>> = BTreeMap::new();
    for thread in threads {
        let above = thread.parent.as_deref().filter(|_| thread.task && thread.active());
        if let Some(above) = above.filter(|_| !thread.archived) {
            let seat = Seat(&thread.agent, thread.model.as_deref());
            all.entry(step(above)).or_default().push(seat);
        }
        let mut far = thread.helpers.iter().filter(|h| h.runs()).peekable();
        if far.peek().is_some() {
            let own = all.entry(step(thread.id.as_str())).or_default();
            own.extend(far.map(|h| Seat(&h.agent, h.model.as_deref())));
        }
    }
    all
}

impl<'a> Raised<'a> {
    #[must_use]
    pub fn new(threads: &[&'a Thread]) -> Self {
        let mut all: BTreeMap<&str, Call<'a>> = BTreeMap::new();
        for need in needs(threads) {
            let call = all.entry(step(&need.at.id)).or_default();
            if need.far.is_none() && need.of.id == need.at.id {
                call.own = Some(need);
                if need.stand != Stand::Failed {
                    continue;
                }
            }
            let kind = match need.stand {
                Stand::Failed => &mut call.failed,
                _ => &mut call.asks,
            };
            if kind.is_none_or(|known| need.since > known.since) {
                *kind = Some(need);
            }
        }
        Self(all, at_work(threads), BTreeSet::new())
    }

    pub(crate) fn without(self, moved: BTreeSet<&'a str>) -> Self {
        Self(self.0, self.1, moved)
    }

    /// Whether it, a side chat or a helper of it needs the person.
    #[must_use]
    pub fn holds(&self, thread: &Thread) -> bool {
        self.0.contains_key(step(thread.id.as_str()))
    }

    /// How a list shows a thread that something else than its own work needs the person for: what needs them wins over what it does itself.
    #[must_use]
    pub fn over(&self, thread: &Thread) -> Option<(Status, u64)> {
        let call = self.0.get(step(thread.id.as_str()))?;
        if thread.status != Status::Approval
            && let Some(need) = call.asks
        {
            return Some((Status::Approval, need.since));
        }
        let own = matches!(thread.stand().0, Stand::NeedsYou | Stand::Failed);
        call.failed.filter(|_| !own).map(|need| (Status::Failed, need.since))
    }

    fn why(&self, thread: &Thread) -> Option<Need<'a>> {
        let call = self.0.get(step(thread.id.as_str()))?;
        let asks = call.asks.filter(|_| thread.status != Status::Approval);
        asks.or(call.own).or(call.failed)
    }

    pub(crate) fn need_you(&self) -> NeedYou {
        NeedYou::of(self.count())
    }

    fn count(&self) -> usize {
        let any = |call: &&Call<'_>| {
            [call.own, call.asks, call.failed]
                .iter()
                .flatten()
                .any(|n| n.at.parent.is_none())
        };
        self.0.values().filter(any).count()
    }

    fn seats(&self, thread: &Thread) -> &[Seat<'a>] {
        self.1.get(step(thread.id.as_str())).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn row<'t>(&'t self, thread: &'t Thread) -> Row<'t> {
        Row {
            thread,
            over: self.over(thread),
            seats: self.seats(thread),
            why: self.why(thread),
            left: self.2.contains(thread.id.as_str()),
        }
    }

    /// The thread as a list shows it.
    #[must_use]
    pub fn raise(&self, thread: &Thread) -> Thread {
        shown(thread, self.over(thread), self.seats(thread), self.why(thread).as_ref())
    }
}

pub(crate) fn shown(
    thread: &Thread,
    over: Option<(Status, u64)>,
    seats: &[Seat<'_>],
    why: Option<&Need<'_>>,
) -> Thread {
    let mut out = copy(thread).clone();
    out.why = why.map(Why::of);
    out.at_work = seats.iter().map(Seat::hand).collect();
    if let Some((status, since)) = over {
        (out.status, out.stood) = (status, Some(since));
    }
    out
}

#[cfg(test)]
thread_local! {
    pub static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static COPIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub static KEYS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn step<T>(it: T) -> T {
    #[cfg(test)]
    STEPS.set(STEPS.get() + 1);
    it
}

pub(crate) fn copy<T>(it: T) -> T {
    #[cfg(test)]
    COPIES.set(COPIES.get() + 1);
    it
}

pub(crate) fn sort<T>(it: T) -> T {
    #[cfg(test)]
    KEYS.set(KEYS.get() + 1);
    it
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ListOrder, Project, Reach, Store};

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
            let parts = store.parts(&Reach::Here, "", None, order);
            assert_eq!(parts.iter().map(|p| p.working).sum::<u32>(), 1, "{order:?}");
            let rows = parts.into_iter().flat_map(|p| p.threads).collect();
            assert_eq!(told(rows), want, "{order:?}");
        }
        assert_eq!(told(store.raised(&Reach::Here)), want);
    }

    #[test]
    fn a_row_knows_who_works_for_its_thread_here_and_elsewhere() {
        let task = |id: &str, agent: &str, status, task| Thread {
            id: id.into(),
            agent: agent.into(),
            parent: Some("t".into()),
            status,
            task,
            ..Thread::default()
        };
        let far = |agent: &str, stand| Helper {
            agent: agent.into(),
            stand,
            ..Helper::default()
        };
        let own = Thread {
            id: "t".into(),
            helpers: vec![far("codex-acp", Stand::Testing), far("gemini", Stand::Done)],
            ..Thread::default()
        };
        let store = store(vec![
            task("a", "claude-acp", Status::Working, true),
            task("b", "other", Status::Idle, true),
            task("c", "beside", Status::Working, false),
            own,
        ]);
        let row = &store.sections(&Reach::Here, "", None).open[0];
        let names: Vec<&str> = row.at_work.iter().map(|h| h.agent.as_str()).collect();
        assert_eq!(names, ["claude-acp", "codex-acp"]);
        assert_eq!(store.thread("t").unwrap().at_work, []);
    }

    #[test]
    fn threads_that_need_the_person_are_counted_once_and_only_where_a_list_shows_them() {
        let of = |id: &str, parent: Option<&str>, status| Thread {
            id: id.into(),
            parent: parent.map(str::to_owned),
            status,
            ..Thread::default()
        };
        let control = Thread {
            control: true,
            ..of("c", None, Status::Approval)
        };
        let mut all = vec![of("w", None, Status::Working)];
        let told = |all: &[Thread]| {
            let need = store(all.to_vec()).need_you(&Reach::Here);
            (need.count, need.text)
        };
        assert_eq!(told(&all), (0, "Nothing needs you".into()));
        all.push(of("lost", Some("gone"), Status::Failed));
        assert_eq!(told(&all).0, 0, "no list shows it");
        all.extend([
            of("w1", Some("w"), Status::Approval),
            of("w2", Some("w"), Status::Failed),
        ]);
        assert_eq!(told(&all), (1, "1 needs you".into()));
        all.push(control);
        assert_eq!(told(&all), (2, "2 need you".into()));
    }

    fn thousand() -> Store {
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
        store
    }

    #[test]
    fn a_long_list_copies_and_sorts_each_thread_once() {
        let store = thousand();
        for order in ListOrder::ALL {
            COPIES.set(0);
            KEYS.set(0);
            let shown: usize = store
                .parts(&Reach::Here, "", None, order)
                .iter()
                .map(|p| p.threads.len())
                .sum();
            assert_eq!((shown, COPIES.get(), KEYS.get()), (500, 500, 500), "{order:?}");
        }
        COPIES.set(0);
        KEYS.set(0);
        let all = store.sections(&Reach::Here, "", None);
        let shown = all.open.len() + all.working.len() + all.settled.len() + all.snoozed.len();
        assert_eq!((shown, COPIES.get(), KEYS.get()), (500, 500, 500));
        COPIES.set(0);
        let all: Vec<&Thread> = store.snapshot.threads.iter().collect();
        assert_eq!((standing(&all).len(), COPIES.get()), (500, 0));
    }

    #[test]
    fn the_agents_of_a_thread_are_copied_only_for_a_row_that_is_shown() {
        let mut store = thousand();
        for thread in &mut store.snapshot.threads {
            thread.helpers = vec![Helper {
                stand: Stand::Working,
                ..Helper::default()
            }];
        }
        COPIES.set(0);
        let rows = store.parts(&Reach::Here, "", None, ListOrder::State);
        let seats: usize = rows.iter().flat_map(|p| &p.threads).map(|t| t.at_work.len()).sum();
        assert_eq!((seats, COPIES.get()), (500, 1_000));
        COPIES.set(0);
        let all: Vec<&Thread> = store.snapshot.threads.iter().collect();
        assert_eq!((standing(&all).len(), COPIES.get()), (500, 0));
    }

    #[test]
    fn a_long_list_looks_a_few_times_at_each_thread_and_not_at_all_of_them() {
        let store = thousand();
        for order in ListOrder::ALL {
            STEPS.set(0);
            assert!(store.parts(&Reach::Here, "", None, order).len() > 1);
            let steps = STEPS.get();
            assert!((1_000..8_000).contains(&steps), "{order:?}: {steps}");
        }
    }
}
