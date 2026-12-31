use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::fmt;
use crate::folders::sorted;
use crate::model::{Project, Thread};
use crate::needs::{Raised, sort, step};
use crate::repos::RepoTag;
use crate::row::{Row, Section};
use crate::shelf::Heights;

/// How the list of threads is ordered. Each app keeps its own choice; one it does not know reads as by state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListOrder {
    Project,
    Newest,
    #[default]
    #[serde(other)]
    State,
}

impl ListOrder {
    /// The choices of the menu, from the top down.
    pub const ALL: [Self; 3] = [Self::State, Self::Project, Self::Newest];

    /// What the menu calls it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::State => "By state",
            Self::Project => "By project",
            Self::Newest => "Newest first",
        }
    }
}

/// What the threads of a part have in common.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ListKind {
    Control,
    Pinned,
    NeedsYou,
    Group,
    Working,
    Unseen,
    #[default]
    Quiet,
    Project,
    Newest,
    Snoozed,
    Settled,
}

impl ListKind {
    /// What stands above it. All groups share one heading, and a project has its own name.
    #[must_use]
    pub const fn heading(self) -> &'static str {
        match self {
            Self::Control => crate::control::NAME,
            Self::Pinned => "Pinned",
            Self::NeedsYou => "Needs you",
            Self::Group => "My groups",
            Self::Working => "Working",
            Self::Unseen => "Done, not looked at",
            Self::Quiet => "Quiet",
            Self::Project => "Projects",
            Self::Newest => "Newest first",
            Self::Snoozed => "Snoozed",
            Self::Settled => "Settled",
        }
    }
}

/// A part of the list of threads. No thread is in two of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListPart {
    pub kind: ListKind,
    /// The group or the project, else its heading.
    pub name: String,
    /// The id of its project; none: no project, or another kind of part.
    pub project: Option<String>,
    pub threads: Vec<Thread>,
    /// How many there are. A group also counts those that are listed as pinned or as needing the person.
    pub count: u32,
    /// How many of these work.
    pub working: u32,
    /// Where the threads of a group work.
    pub repos: Vec<RepoTag>,
}

fn many(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn part(kind: ListKind, rows: &[Row<'_>]) -> Option<ListPart> {
    (!rows.is_empty()).then(|| ListPart {
        name: kind.heading().to_owned(),
        count: many(rows.len()),
        working: many(rows.iter().filter(|r| r.works()).count()),
        kind,
        threads: rows.iter().map(Row::shown).collect(),
        ..ListPart::default()
    })
}

fn split<'a>(from: &mut Vec<Row<'a>>, takes: impl Fn(&Row<'a>) -> bool) -> Vec<Row<'a>> {
    from.extract_if(.., |row| takes(step(row))).collect()
}

fn grouped(open: &[Row<'_>], left: &mut Vec<Row<'_>>, projects: &[Project]) -> Vec<ListPart> {
    let mut out: Vec<ListPart> = Vec::new();
    let mut places: BTreeMap<&str, usize> = BTreeMap::new();
    let threads = open.iter().map(|r| r.thread);
    for name in threads.filter(|t| !t.pinned).filter_map(|t| t.group.as_deref()) {
        places.entry(step(name)).or_insert_with(|| {
            out.push(ListPart {
                kind: ListKind::Group,
                name: name.to_owned(),
                ..ListPart::default()
            });
            out.len() - 1
        });
    }
    let paths: BTreeMap<&str, &Project> = projects.iter().rev().map(|p| (p.path.as_str(), p)).collect();
    let ids: BTreeMap<&str, &Project> = projects.iter().rev().map(|p| (p.id.as_str(), p)).collect();
    let place = |row: &Row<'_>| places.get(row.thread.group.as_deref()?).copied();
    let mut seen = BTreeSet::new();
    for row in open {
        if let Some(at) = place(step(row))
            && let Some(part) = out.get_mut(at)
        {
            part.count += 1;
            part.working += u32::from(row.works());
            let (at_path, by_id) = (
                |p: &str| paths.get(p).copied().filter(|_| !p.is_empty()),
                |id: &str| ids.get(id).copied(),
            );
            let repos = row.thread.tagged(at_path, by_id).into_iter();
            part.repos.extend(repos.filter(|r| seen.insert((at, r.name.clone()))));
        }
    }
    for row in split(left, |r| r.thread.group.is_some()) {
        if let Some(part) = place(&row).and_then(|at| out.get_mut(at)) {
            part.threads.push(row.shown());
        }
    }
    out
}

fn ordered(rows: &mut [Row<'_>], heights: &Heights<'_>) {
    rows.sort_by_cached_key(|r| heights.key(r.thread));
}

pub(crate) fn parts(rows: &[Row<'_>], calls: &Raised<'_>, projects: &[Project], order: ListOrder) -> Vec<ListPart> {
    let all = Heights::new(rows.iter().map(|r| r.thread));
    let of = |section: Section| {
        let mut own: Vec<Row<'_>> = rows.iter().filter(|r| r.section() == section).copied().collect();
        ordered(&mut own, &all);
        own
    };
    let (snoozed, settled) = (of(Section::Snoozed), of(Section::Settled));
    let open = rows
        .iter()
        .filter(|r| matches!(r.section(), Section::Open | Section::Working));
    let mut open: Vec<Row<'_>> = open.copied().collect();
    let control: Vec<Row<'_>> = open.extract_if(.., |r| r.thread.control).collect();
    let heights = Heights::new(open.iter().map(|r| r.thread));
    if order == ListOrder::State {
        ordered(&mut open, &heights);
    }
    let mut left = open.clone();
    let mut pinned = split(&mut left, |r| r.thread.pinned);
    if order != ListOrder::State {
        ordered(&mut pinned, &heights);
    }
    let mut out: Vec<ListPart> = part(ListKind::Control, &control).into_iter().collect();
    out.extend(part(ListKind::Pinned, &pinned));
    match order {
        ListOrder::State => {
            let mut waits = split(&mut left, |r| calls.holds(r.thread));
            waits.sort_by(|a, b| a.urgent().cmp(&b.urgent()));
            out.extend(part(ListKind::NeedsYou, &waits));
            out.extend(grouped(&open, &mut left, projects));
            out.extend(part(ListKind::Working, &split(&mut left, Row::works)));
            out.extend(part(ListKind::Unseen, &split(&mut left, Row::unseen)));
            out.extend(part(ListKind::Quiet, &left));
        }
        ListOrder::Project => {
            for (project, rows) in sorted(left, |r| r.thread, projects) {
                out.extend(part(ListKind::Project, &rows).map(|part| ListPart {
                    name: project.map_or(fmt::NO_PROJECT, |p| &p.name).to_owned(),
                    project: project.map(|p| p.id.clone()),
                    ..part
                }));
            }
        }
        ListOrder::Newest => {
            left.sort_by_cached_key(|r| (Reverse(sort(r.thread).updated), &r.thread.id));
            out.extend(part(ListKind::Newest, &left));
        }
    }
    out.extend(part(ListKind::Snoozed, &snoozed));
    out.extend(part(ListKind::Settled, &settled));
    out
}

#[cfg(test)]
mod charge;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deed::Stand;
    use crate::model::{Limit, Status};
    use crate::{Reach, Store, WorkedIn};

    pub fn store(threads: Vec<Thread>) -> Store {
        let project = |id: &str| Project {
            id: id.into(),
            name: id.to_uppercase(),
            path: format!("/code/{id}"),
            ..Project::default()
        };
        let mut store = Store::default();
        store.snapshot.projects = ["a", "b", "c"].map(project).to_vec();
        store.snapshot.threads = threads;
        store
    }

    pub fn thread(id: &str, project: &str, status: Status, group: &str) -> Thread {
        Thread {
            id: id.into(),
            title: id.into(),
            project: Some(project.into()),
            status,
            group: Some(group.to_owned()).filter(|g| !g.is_empty()),
            updated: u64::from(id.bytes().next_back().unwrap_or_default()),
            ..Thread::default()
        }
    }

    pub fn shown(store: &Store, order: ListOrder) -> Vec<String> {
        let ids = |p: &ListPart| p.threads.iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join(" ");
        let all = store.parts(&Reach::Here, "", None, order);
        all.iter().map(|p| format!("{}: {}", p.name, ids(p))).collect()
    }

    #[test]
    fn a_group_is_whole_but_for_the_thread_that_needs_the_person_and_still_counts_it() {
        let works_in = |name: &str| WorkedIn {
            name: name.into(),
            path: format!("/code/{name}"),
        };
        let store = store(vec![
            thread("g1", "a", Status::Working, "Launch"),
            Thread {
                repos: vec![works_in("tools"), works_in("b")],
                ..thread("g2", "b", Status::Approval, "Launch")
            },
            thread("g3", "c", Status::Idle, "Launch"),
            Thread {
                pinned: true,
                ..thread("g4", "a", Status::Starting, "Launch")
            },
            thread("h1", "a", Status::Approval, "Alone"),
            thread("w1", "a", Status::Working, ""),
        ]);
        let want = [
            "Pinned: g4",
            "Needs you: g2 h1",
            "Launch: g3 g1",
            "Alone: ",
            "Working: w1",
        ];
        assert_eq!(shown(&store, ListOrder::State), want);
        let all = store.parts(&Reach::Here, "", None, ListOrder::State);
        assert_eq!(all[1].threads[0].group.as_deref(), Some("Launch"));
        let names: Vec<&str> = all[2].repos.iter().map(|r| r.name.as_str()).collect();
        assert_eq!((all[2].count, all[2].working), (4, 2));
        assert_eq!(
            (names, all[2].kind.heading()),
            (vec!["A", "C", "tools", "B"], "My groups")
        );
    }

    #[test]
    fn the_newest_first_is_one_list_whatever_the_groups_and_places() {
        let at = |id: &str, group: &str, updated| Thread {
            updated,
            rank: Some(9 - updated),
            ..thread(id, "a", Status::Idle, group)
        };
        let store = store(vec![
            at("t1", "Launch", 1),
            at("t4", "", 4),
            at("t3", "Launch", 3),
            Thread {
                pinned: true,
                ..at("p0", "Launch", 0)
            },
            at("t5", "Alone", 5),
            Thread {
                status: Status::Working,
                ..at("t2", "", 2)
            },
        ]);
        let want = ["Pinned: p0", "Newest first: t5 t4 t3 t2 t1"];
        assert_eq!(shown(&store, ListOrder::Newest), want);
        let all = store.parts(&Reach::Here, "", None, ListOrder::Newest);
        assert_eq!(all[1].threads[0].group.as_deref(), Some("Alone"));
    }

    #[test]
    fn by_state_each_thread_is_where_it_stands() {
        let limit = |resume| {
            Some(Limit {
                resume,
                ..Limit::default()
            })
        };
        let helper = Thread {
            parent: Some("w1".into()),
            task: true,
            stood: Some(500),
            ..thread("x1", "a", Status::Approval, "")
        };
        let new = Thread {
            unread: true,
            finished: Some(3),
            ..thread("u1", "a", Status::Idle, "")
        };
        let store = store(vec![
            thread("w1", "a", Status::Working, ""),
            helper,
            thread("w2", "b", Status::Starting, ""),
            Thread {
                limit: limit(None),
                ..thread("l1", "a", Status::Idle, "")
            },
            Thread {
                limit: limit(Some(9)),
                unread: true,
                ..thread("l2", "a", Status::Idle, "")
            },
            new.clone(),
            thread("q1", "c", Status::Idle, ""),
            Thread {
                unsent: Some(5),
                ..thread("m1", "b", Status::Idle, "")
            },
            Thread {
                settled: true,
                id: "s1".into(),
                ..new.clone()
            },
            Thread {
                snoozed: Some(99),
                id: "z1".into(),
                ..new
            },
        ]);
        let want = [
            "Needs you: w1 m1 l1",
            "Working: w2",
            "Done, not looked at: u1",
            "Quiet: l2 q1",
            "Snoozed: z1",
            "Settled: s1",
        ];
        assert_eq!(shown(&store, ListOrder::State), want);
        let want = ["A: l2 w1 u1 l1", "B: w2 m1", "C: q1", "Snoozed: z1", "Settled: s1"];
        assert_eq!(shown(&store, ListOrder::Project), want);
        let by = store.parts(&Reach::Here, "", None, ListOrder::Project);
        assert_eq!((by[0].project.as_deref(), by[0].working), (Some("a"), 0));
    }

    #[test]
    fn only_work_that_is_done_and_not_looked_at_stands_under_done() {
        let new = |id: &str, finished, limit| Thread {
            unread: true,
            finished,
            limit,
            ..thread(id, "a", Status::Idle, "")
        };
        let goes_on = Limit {
            resume: Some(9),
            ..Limit::default()
        };
        let store = store(vec![
            new("t1", Some(3), None),
            new("t2", None, None),
            new("t3", None, Some(goes_on)),
        ]);
        assert_eq!(
            shown(&store, ListOrder::State),
            ["Done, not looked at: t1", "Quiet: t3 t2"]
        );
    }

    #[test]
    fn a_thread_whose_side_chat_or_helper_asks_needs_the_person() {
        let child = |id: &str, of: &str, task, stood| Thread {
            parent: Some(of.into()),
            stood: Some(stood),
            task,
            ..thread(id, "a", Status::Approval, "")
        };
        let settled = Thread {
            settled: true,
            ..thread("t3", "a", Status::Idle, "")
        };
        let aside = Thread {
            status: Status::Idle,
            ..child("s2", "t2", false, 0)
        };
        let gone = Thread {
            archived: true,
            ..child("s4", "t4", false, 900)
        };
        let store = store(vec![
            thread("t1", "a", Status::Idle, ""),
            child("s1", "t1", false, 300),
            thread("t2", "a", Status::Working, ""),
            aside,
            child("h2", "s2", true, 500),
            settled,
            child("s3", "t3", false, 400),
            thread("t4", "a", Status::Idle, ""),
            gone,
        ]);
        assert_eq!(shown(&store, ListOrder::State), ["Needs you: t2 t3 t1", "Quiet: t4"]);
        let since = |p: &ListPart| p.threads.iter().map(|t| t.stand().1).collect::<Vec<_>>();
        assert_eq!(
            since(&store.parts(&Reach::Here, "", None, ListOrder::State)[0]),
            [500, 400, 300]
        );
    }

    #[test]
    fn an_app_can_keep_the_order_it_was_given() {
        for order in ListOrder::ALL {
            let kept = serde_json::to_string(&order).unwrap();
            assert_eq!(serde_json::from_str::<ListOrder>(&kept).unwrap(), order);
        }
        assert_eq!(
            serde_json::from_str::<ListOrder>(r#""by_mood""#).unwrap(),
            ListOrder::State
        );
        assert_eq!(
            ListOrder::ALL.map(ListOrder::name),
            ["By state", "By project", "Newest first"]
        );
    }

    #[test]
    fn a_failed_thread_needs_the_person_until_it_is_put_away_or_works_again() {
        let failed = |id: &str, group: &str| thread(id, "a", Status::Failed, group);
        let child = |of: &str, stood| Thread {
            parent: Some(of.into()),
            stood: Some(stood),
            ..failed("x", "")
        };
        let all = vec![
            failed("f1", ""),
            failed("g1", "Launch"),
            thread("g2", "a", Status::Working, "Launch"),
            thread("a1", "a", Status::Approval, ""),
            thread("p1", "a", Status::Idle, ""),
            child("p1", 700),
            thread("w1", "a", Status::Working, ""),
            Thread {
                id: "y".into(),
                ..child("w1", 600)
            },
            Thread {
                settled: true,
                ..failed("s1", "")
            },
            Thread {
                snoozed: Some(9),
                ..failed("z1", "")
            },
        ];
        let mut store = store(all);
        let want = ["Needs you: p1 w1 f1 g1 a1", "Launch: g2", "Snoozed: z1", "Settled: s1"];
        assert_eq!(shown(&store, ListOrder::State), want);
        let parts = store.parts(&Reach::Here, "", None, ListOrder::State);
        let stands: Vec<Stand> = parts[0].threads.iter().map(|t| t.stand().0).collect();
        let mut want = [Stand::Failed; 5];
        want[4] = Stand::NeedsYou;
        assert_eq!((stands, parts[1].count, parts[1].working), (want.to_vec(), 2, 1));
        store.snapshot.threads[0].status = Status::Working;
        assert!(shown(&store, ListOrder::State).contains(&"Working: f1".to_owned()));
    }

    #[test]
    fn the_list_shows_every_thread_that_needs_the_person_where_it_says_so() {
        let mut all = sixty();
        let half = all.len() / 2;
        for at in half..all.len() {
            all[at].parent = Some(all[at - half].id.clone());
            all[at].task = at.is_multiple_of(2);
            all[at].status = all[(at + 2) % half].status;
        }
        let store = store(all);
        let threads: Vec<&Thread> = store.snapshot.threads.iter().collect();
        let wrong: BTreeSet<String> = crate::needs::needs(&threads).iter().map(|n| n.at.id.clone()).collect();
        let parts = store.parts(&Reach::Here, "", None, ListOrder::State);
        let of = |kind| parts.iter().filter(move |p| p.kind == kind).flat_map(|p| &p.threads);
        let calls = |t: &&Thread| matches!(t.stand().0, Stand::NeedsYou | Stand::Failed);
        let pinned: Vec<&Thread> = of(ListKind::Pinned).filter(calls).collect();
        let listed: BTreeSet<String> = of(ListKind::NeedsYou)
            .chain(pinned.iter().copied())
            .map(|t| t.id.clone())
            .collect();
        assert!(pinned.len() > 1 && listed.len() > 10);
        assert_eq!(listed, wrong);
        let count = store.need_you(&Reach::Here).count;
        assert_eq!(usize::try_from(count).unwrap(), wrong.len());
        assert!(of(ListKind::NeedsYou).all(|t| calls(&t) && t.why.is_some()));
        let own = [ListKind::Group, ListKind::Working, ListKind::Unseen, ListKind::Quiet];
        let others = parts.iter().filter(|p| own.contains(&p.kind));
        assert!(others.flat_map(|p| &p.threads).all(|t| !calls(&t) && t.why.is_none()));
    }

    fn sixty() -> Vec<Thread> {
        let all = [
            Status::Idle,
            Status::Working,
            Status::Approval,
            Status::Failed,
            Status::Starting,
        ];
        let one = |n: usize| Thread {
            id: format!("{n:02}"),
            project: ["a", "b", "gone"].get(n % 3).map(|p| (*p).to_owned()),
            group: ["One", "Two"].get(n % 7).map(|g| (*g).to_owned()),
            pinned: n.is_multiple_of(11),
            unread: n.is_multiple_of(2),
            settled: n.is_multiple_of(13),
            snoozed: n.is_multiple_of(17).then_some(99),
            updated: 1_000 - u64::try_from(n).unwrap_or_default(),
            rank: n.is_multiple_of(4).then_some(5),
            status: all[n % 5],
            ..Thread::default()
        };
        (0..60).map(one).collect()
    }

    #[test]
    fn no_thread_is_missing_or_twice_in_any_order() {
        let store = store(sixty());
        let want: Vec<String> = (0..60).map(|n| format!("{n:02}")).collect();
        for order in ListOrder::ALL {
            let all = store.parts(&Reach::Here, "", None, order);
            let mut ids: Vec<String> = all.iter().flat_map(|p| &p.threads).map(|t| t.id.clone()).collect();
            ids.sort();
            assert_eq!(ids, want, "{order:?}");
            assert_eq!(all[0].kind, ListKind::Pinned);
            let last: Vec<ListKind> = all.iter().rev().take(2).map(|p| p.kind).collect();
            assert_eq!(last, [ListKind::Settled, ListKind::Snoozed], "{order:?}");
        }
        assert_eq!(store.parts(&Reach::Here, "no such thread", None, ListOrder::State), []);
        let one = store.parts(&Reach::Here, "", Some("a"), ListOrder::Newest);
        assert_eq!(one.iter().map(|p| p.threads.len()).sum::<usize>(), 20);
    }
}
