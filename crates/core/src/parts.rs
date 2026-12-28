use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::deed::Stand;
use crate::folders::folders;
use crate::model::{Project, Status, Thread};
use crate::needs::{Raised, step};
use crate::repos::RepoTag;
use crate::shelf::arrange;
use crate::store::Sections;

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

const fn works(thread: &Thread) -> bool {
    matches!(thread.status, Status::Starting | Status::Working)
}

const fn unseen(thread: &Thread) -> bool {
    thread.unread && thread.finished.is_some()
}

fn urgent(thread: &Thread) -> (bool, Reverse<u64>, String) {
    let (stand, since) = thread.stand();
    (stand == Stand::NeedsYou, Reverse(since), thread.id.clone())
}

fn many(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn part(kind: ListKind, threads: Vec<Thread>) -> Option<ListPart> {
    (!threads.is_empty()).then(|| ListPart {
        name: kind.heading().to_owned(),
        count: many(threads.len()),
        working: many(threads.iter().filter(|t| works(t)).count()),
        kind,
        threads,
        ..ListPart::default()
    })
}

fn split(from: &mut Vec<Thread>, takes: impl Fn(&Thread) -> bool) -> Vec<Thread> {
    from.extract_if(.., |t| takes(step(t))).collect()
}

fn grouped(open: &[Thread], left: &mut Vec<Thread>, projects: &[Project]) -> Vec<ListPart> {
    let mut out: Vec<ListPart> = Vec::new();
    let mut places: BTreeMap<&str, usize> = BTreeMap::new();
    for name in open.iter().filter(|t| !t.pinned).filter_map(|t| t.group.as_deref()) {
        places.entry(step(name)).or_insert_with(|| {
            out.push(ListPart {
                kind: ListKind::Group,
                name: name.to_owned(),
                ..ListPart::default()
            });
            out.len() - 1
        });
    }
    let place = |t: &Thread| places.get(t.group.as_deref()?).copied();
    let mut seen = BTreeSet::new();
    for thread in open {
        if let Some(at) = place(step(thread))
            && let Some(part) = out.get_mut(at)
        {
            part.count += 1;
            part.working += u32::from(works(thread));
            let repos = thread.repositories(projects).into_iter();
            part.repos.extend(repos.filter(|r| seen.insert((at, r.name.clone()))));
        }
    }
    for thread in split(left, |t| t.group.is_some()) {
        if let Some(part) = place(&thread).and_then(|at| out.get_mut(at)) {
            part.threads.push(thread);
        }
    }
    out
}

/// The parts of the list, from the top down. Every thread of the sections is in exactly one of them.
#[must_use]
pub fn parts(sections: &Sections, calls: &Raised<'_>, projects: &[Project], order: ListOrder) -> Vec<ListPart> {
    let mut sections = sections.clone();
    let mut control = split(&mut sections.open, |t| t.control);
    control.extend(split(&mut sections.working, |t| t.control));
    let mut ordered: Vec<&Thread> = sections.open.iter().chain(&sections.working).collect();
    arrange(&mut ordered);
    let open: Vec<Thread> = ordered.into_iter().cloned().collect();
    let mut left = open.clone();
    let mut out: Vec<ListPart> = part(ListKind::Control, control).into_iter().collect();
    out.extend(part(ListKind::Pinned, split(&mut left, |t| t.pinned)));
    match order {
        ListOrder::State => {
            let mut waits = split(&mut left, |t| calls.holds(t));
            waits.sort_by_cached_key(urgent);
            out.extend(part(ListKind::NeedsYou, waits));
            out.extend(grouped(&open, &mut left, projects));
            out.extend(part(ListKind::Working, split(&mut left, works)));
            out.extend(part(ListKind::Unseen, split(&mut left, unseen)));
            out.extend(part(ListKind::Quiet, left));
        }
        ListOrder::Project => {
            let own = |f: crate::folders::Folder| {
                Some(ListPart {
                    name: f.name,
                    project: f.project,
                    ..part(ListKind::Project, f.threads)?
                })
            };
            out.extend(folders(&sections, projects).into_iter().filter_map(own));
        }
        ListOrder::Newest => {
            left.sort_by_cached_key(|t| (Reverse(t.updated), t.id.clone()));
            out.extend(part(ListKind::Newest, left));
        }
    }
    out.extend(part(ListKind::Snoozed, sections.snoozed.clone()));
    out.extend(part(ListKind::Settled, sections.settled.clone()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::{Given, Subject, Written, home};
    use crate::model::Limit;
    use crate::{Store, WorkedIn};

    fn store(threads: Vec<Thread>) -> Store {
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

    fn thread(id: &str, project: &str, status: Status, group: &str) -> Thread {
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

    fn shown(store: &Store, order: ListOrder) -> Vec<String> {
        let ids = |p: &ListPart| p.threads.iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join(" ");
        let all = store.parts("", None, order);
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
        let all = store.parts("", None, ListOrder::State);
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
        let all = store.parts("", None, ListOrder::Newest);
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
        let by = store.parts("", None, ListOrder::Project);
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
        assert_eq!(since(&store.parts("", None, ListOrder::State)[0]), [500, 400, 300]);
    }

    #[test]
    fn the_control_thread_is_above_everything_in_every_order_and_nowhere_else() {
        for status in [Status::Working, Status::Idle, Status::Approval, Status::Failed] {
            let control = Thread {
                control: true,
                ..thread("c1", "a", status, "Launch")
            };
            let pinned = Thread {
                pinned: true,
                ..thread("p1", "a", Status::Idle, "")
            };
            let store = store(vec![pinned, control, thread("g1", "a", Status::Idle, "Launch")]);
            for order in ListOrder::ALL {
                let all = store.parts("", None, order);
                assert_eq!((all[0].kind, all[1].kind), (ListKind::Control, ListKind::Pinned));
                let ids: Vec<&str> = all.iter().flat_map(|p| &p.threads).map(|t| t.id.as_str()).collect();
                assert_eq!(ids, ["c1", "p1", "g1"], "{order:?} {status:?}");
                assert_eq!(all[2].count, 1);
            }
        }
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
        let parts = store.parts("", None, ListOrder::State);
        let stands: Vec<Stand> = parts[0].threads.iter().map(|t| t.stand().0).collect();
        let mut want = [Stand::Failed; 5];
        want[4] = Stand::NeedsYou;
        assert_eq!((stands, parts[1].count, parts[1].working), (want.to_vec(), 2, 1));
        store.snapshot.threads[0].status = Status::Working;
        assert!(shown(&store, ListOrder::State).contains(&"Working: f1".to_owned()));
    }

    #[test]
    fn the_list_and_home_name_the_same_threads() {
        let mut all = sixty();
        let half = all.len() / 2;
        for at in half..all.len() {
            all[at].parent = Some(all[at - half].id.clone());
            all[at].task = at.is_multiple_of(2);
            all[at].status = all[(at + 2) % half].status;
        }
        let store = store(all);
        let threads = &store.snapshot.threads;
        let subjects = threads.iter().map(|thread| Subject { thread, asks: None });
        let home = home(&Given {
            subjects: subjects.collect(),
            projects: &[],
            boards: &[],
            written: &Written::default(),
            now: 9_000,
            today: 0,
        });
        let wrong: BTreeSet<String> = home.wrong.into_iter().filter_map(|e| e.thread).collect();
        let parts = store.parts("", None, ListOrder::State);
        let of = |kind| parts.iter().filter(move |p| p.kind == kind).flat_map(|p| &p.threads);
        let calls = |t: &&Thread| matches!(t.stand().0, Stand::NeedsYou | Stand::Failed);
        let pinned: Vec<&Thread> = of(ListKind::Pinned).filter(calls).collect();
        let listed: BTreeSet<String> = of(ListKind::NeedsYou)
            .chain(pinned.iter().copied())
            .map(|t| t.id.clone())
            .collect();
        assert!(pinned.len() > 1 && listed.len() > 10);
        assert_eq!(listed, wrong);
        assert!(of(ListKind::NeedsYou).all(|t| calls(&t)));
        let own = [ListKind::Group, ListKind::Working, ListKind::Unseen, ListKind::Quiet];
        let others = parts.iter().filter(|p| own.contains(&p.kind));
        assert!(others.flat_map(|p| &p.threads).all(|t| !calls(&t)));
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
            let all = store.parts("", None, order);
            let mut ids: Vec<String> = all.iter().flat_map(|p| &p.threads).map(|t| t.id.clone()).collect();
            ids.sort();
            assert_eq!(ids, want, "{order:?}");
            assert_eq!(all[0].kind, ListKind::Pinned);
            let last: Vec<ListKind> = all.iter().rev().take(2).map(|p| p.kind).collect();
            assert_eq!(last, [ListKind::Settled, ListKind::Snoozed], "{order:?}");
        }
        assert_eq!(store.parts("no such thread", None, ListOrder::State), []);
        let one = store.parts("", Some("a"), ListOrder::Newest);
        assert_eq!(one.iter().map(|p| p.threads.len()).sum::<usize>(), 20);
    }
}
