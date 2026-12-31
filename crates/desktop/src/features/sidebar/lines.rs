use std::collections::{BTreeMap, BTreeSet};

use shed_ui_core::{ListKind, ListPart, RepoTag, Stand, Status, Thread, ThreadCall};

/// What the person opened or shut, by the key of the part.
pub type Folds = BTreeMap<String, bool>;

/// What stands on one line of the list. The numbers are places in the parts and in their threads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Title(&'static str),
    Head(usize),
    Row(usize, usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub key: String,
    pub what: What,
}

pub fn key(part: &ListPart) -> String {
    let own = match part.kind {
        ListKind::Project => part.project.as_deref().unwrap_or_default(),
        _ => &part.name,
    };
    format!("{:?}/{own}", part.kind)
}

pub const fn folds(kind: ListKind) -> bool {
    matches!(
        kind,
        ListKind::Group
            | ListKind::Project
            | ListKind::Unseen
            | ListKind::Quiet
            | ListKind::Snoozed
            | ListKind::Settled
    )
}

fn opens(part: &ListPart) -> bool {
    let calls = |t: &Thread| t.unread || matches!(t.stand().0, Stand::NeedsYou | Stand::Failed);
    match part.kind {
        ListKind::Quiet | ListKind::Snoozed | ListKind::Settled => false,
        ListKind::Project => part.working > 0 || part.threads.iter().any(calls),
        _ => true,
    }
}

pub(crate) fn is_open(part: &ListPart, own: &Folds) -> bool {
    let usual = || opens(part);
    if folds(part.kind) {
        own.get(&key(part)).copied().unwrap_or_else(usual)
    } else {
        true
    }
}

/// The lines of the list. Of a part that is shut only the thread that is open now shows.
pub fn lines(parts: &[ListPart], own: &Folds, here: Option<&str>) -> Vec<Line> {
    let mut out = Vec::new();
    for (at, part) in parts.iter().enumerate() {
        let first = at.checked_sub(1).and_then(|before| parts.get(before));
        if part.kind == ListKind::Group && first.is_none_or(|p| p.kind != ListKind::Group) {
            let title = part.kind.heading();
            out.push(Line {
                key: format!("title/{title}"),
                what: What::Title(title),
            });
        }
        if part.kind != ListKind::Control {
            out.push(Line {
                key: key(part),
                what: What::Head(at),
            });
        }
        let open = is_open(part, own);
        let shown = part.threads.iter().enumerate();
        let shown = shown.filter(|(_, t)| open || here == Some(t.id.as_str()));
        out.extend(shown.map(|(row, thread)| Line {
            key: format!("thread/{}", thread.id),
            what: What::Row(at, row),
        }));
    }
    out
}

/// Where a thread works, as its row says it: `Launch · atlas, also tools`.
pub fn place(group: Option<&str>, repos: &[RepoTag]) -> String {
    let repos = match repos {
        [] => None,
        [one] => Some(one.name.clone()),
        [one, two] => Some(format!("{}, also {}", one.name, two.name)),
        [one, rest @ ..] => Some(format!("{} +{}", one.name, rest.len())),
    };
    let all: Vec<String> = group.map(str::to_owned).into_iter().chain(repos).collect();
    all.join(" · ")
}

pub(crate) fn free_name(groups: &[String]) -> String {
    let taken = |name: &str| groups.iter().any(|g| g == name);
    let names = (1_u32..).map(|n| match n {
        1 => "New group".to_owned(),
        n => format!("New group {n}"),
    });
    names.into_iter().find(|name| !taken(name)).unwrap_or_default()
}

/// Those of a group on which an action works: what the list shows of it, and of that what it showed when the menu was opened.
pub fn shown(parts: &[ListPart], group: &str, fixed: Option<&BTreeSet<String>>) -> Vec<Thread> {
    let open = |p: &&ListPart| !matches!(p.kind, ListKind::Control | ListKind::Settled | ListKind::Snoozed);
    let all = parts.iter().filter(open).flat_map(|p| &p.threads);
    let own = all.filter(|t| t.group.as_deref() == Some(group) && fixed.is_none_or(|ids| ids.contains(&t.id)));
    own.cloned().collect()
}

/// What brings threads back that the person saw settled or snoozed and dropped somewhere else.
pub fn wakes(threads: &[Thread]) -> Vec<ThreadCall> {
    let of = |t: &Thread| {
        let (id, asked) = (t.id.clone(), t.status == Status::Approval);
        let settled = t.settled.then(|| ThreadCall::Settle {
            thread: id.clone(),
            settled: false,
        });
        let snoozed = t.snoozed.filter(|_| !asked).map(|_| ThreadCall::Snooze {
            thread: id,
            until: None,
        });
        settled.into_iter().chain(snoozed)
    };
    threads.iter().flat_map(of).collect()
}

pub(crate) fn placeable(threads: &[Thread]) -> Vec<Thread> {
    threads.iter().filter(|t| !t.control).cloned().collect()
}

/// Those that can be settled and snoozed.
pub fn leaving(threads: &[Thread]) -> Vec<Thread> {
    threads.iter().filter(|t| t.can_be_put_away()).cloned().collect()
}

pub(crate) fn still_here(threads: &[Thread]) -> Vec<Thread> {
    let mut all = leaving(threads);
    all.retain(|t| !t.settled && t.snoozed.is_none());
    all
}

/// Whether the heading of a part takes threads that are dropped there, or a whole group. No heading ends a group.
pub const fn takes(kind: ListKind, whole: bool) -> bool {
    if whole {
        matches!(kind, ListKind::Pinned | ListKind::Settled)
    } else {
        !matches!(
            kind,
            ListKind::Control | ListKind::NeedsYou | ListKind::Snoozed | ListKind::Newest
        )
    }
}

/// Whether a group shows in the list, by state, when this thread is in it.
pub const fn shows(thread: &Thread) -> bool {
    thread.is_shelved() && !thread.pinned
}

/// Keep a group open or shut when its name changes.
pub fn rename(own: &mut Folds, old: &str, new: &str) {
    let key = |name: &str| format!("Group/{name}");
    let kept = own.remove(&key(old));
    own.remove(&key(new));
    own.extend(kept.map(|open| (key(new), open)));
}

/// Where a thread goes that moves one place up or down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spot {
    Above(String),
    Last,
}

/// The next place among the others of its part; none: it is at the end already.
pub fn beside(part: &ListPart, thread: &str, down: bool) -> Option<Spot> {
    let all: Vec<&str> = part.threads.iter().map(|t| t.id.as_str()).collect();
    let at = all.iter().position(|id| *id == thread)?;
    if down {
        let after = || all.get(at + 2).map_or(Spot::Last, |id| Spot::Above((*id).to_owned()));
        (at + 1 < all.len()).then(after)
    } else {
        let above = at.checked_sub(1).and_then(|at| all.get(at))?;
        Some(Spot::Above((*above).to_owned()))
    }
}

/// The next line that can be chosen with the arrow keys.
pub fn next(parts: &[ListPart], lines: &[Line], from: Option<&str>, down: bool) -> Option<String> {
    let takes = |line: &&Line| match line.what {
        What::Title(_) => false,
        What::Head(at) => parts.get(at).is_some_and(|part| folds(part.kind)),
        What::Row(..) => true,
    };
    let all: Vec<&Line> = lines.iter().filter(takes).collect();
    let at = from.and_then(|from| all.iter().position(|line| line.key == from));
    let to = match (at, down) {
        (Some(at), true) => (at + 1).min(all.len().saturating_sub(1)),
        (Some(at), false) => at.saturating_sub(1),
        (None, _) => 0,
    };
    all.get(to).map(|line| line.key.clone())
}

#[cfg(test)]
mod tests {
    use shed_ui_core::{ListOrder, Project, Reach, Store};

    use super::*;

    fn thread(id: &str, status: Status, group: &str) -> Thread {
        Thread {
            id: id.into(),
            title: id.into(),
            project: Some("p".into()),
            status,
            group: Some(group.to_owned()).filter(|g| !g.is_empty()),
            ..Thread::default()
        }
    }

    fn parts(threads: Vec<Thread>, order: ListOrder) -> Vec<ListPart> {
        let mut store = Store::default();
        store.snapshot.projects = vec![Project {
            id: "p".into(),
            name: "atlas".into(),
            ..Project::default()
        }];
        store.snapshot.threads = threads;
        store.parts(&Reach::Here, "", None, order)
    }

    fn keys(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|line| line.key.as_str()).collect()
    }

    fn some() -> Vec<Thread> {
        vec![
            thread("w", Status::Working, ""),
            thread("q", Status::Idle, ""),
            thread("a", Status::Idle, "Launch"),
            thread("b", Status::Working, "Spring"),
        ]
    }

    #[test]
    fn groups_share_a_title_and_quiet_is_shut_but_for_the_open_thread() {
        let all = parts(some(), ListOrder::State);
        let mut own = Folds::new();
        let shut = lines(&all, &own, None);
        let names = keys(&shut);
        assert_eq!(names.iter().filter(|k| **k == "title/My groups").count(), 1);
        assert!(names.contains(&"thread/a") && names.contains(&"thread/w") && !names.contains(&"thread/q"));
        assert!(keys(&lines(&all, &own, Some("q"))).contains(&"thread/q"));
        own.insert("Quiet/Quiet".into(), true);
        own.insert("Group/Launch".into(), false);
        let turned = lines(&all, &own, None);
        assert!(keys(&turned).contains(&"thread/q") && !keys(&turned).contains(&"thread/a"));
        assert!(keys(&turned).contains(&"Group/Launch"));
    }

    #[test]
    fn a_project_is_shut_while_nothing_happens_there_until_the_person_opens_it() {
        let mut calm = parts(vec![thread("q", Status::Idle, "")], ListOrder::Project);
        assert!(!is_open(&calm[0], &Folds::new()));
        assert!(is_open(&calm[0], &Folds::from([("Project/p".to_owned(), true)])));
        calm[0].threads[0].unread = true;
        assert!(is_open(&calm[0], &Folds::new()));
        let busy = parts(some(), ListOrder::Project);
        assert!(is_open(&busy[0], &Folds::new()));
        assert!(!is_open(&busy[0], &Folds::from([("Project/p".to_owned(), false)])));
    }

    #[test]
    fn every_line_has_its_own_key_in_every_order() {
        for order in ListOrder::ALL {
            let all = parts(some(), order);
            let every = all.iter().map(|part| (key(part), true)).collect();
            let shown = lines(&all, &every, None);
            let mut names = keys(&shown);
            assert_eq!(
                names.iter().filter(|k| k.starts_with("thread/")).count(),
                4,
                "{order:?}"
            );
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), shown.len(), "{order:?}");
        }
    }

    #[test]
    fn a_row_says_its_group_and_every_repository() {
        let tags = |names: &[&str]| -> Vec<RepoTag> {
            let one = |name: &&str| RepoTag {
                name: (*name).into(),
                tint: 0,
            };
            names.iter().map(one).collect()
        };
        assert_eq!(place(None, &tags(&["atlas"])), "atlas");
        assert_eq!(
            place(Some("Launch"), &tags(&["atlas", "tools"])),
            "Launch · atlas, also tools"
        );
        assert_eq!(place(None, &tags(&["atlas", "tools", "web"])), "atlas +2");
        assert_eq!(place(Some("Launch"), &[]), "Launch");
    }

    #[test]
    fn an_action_on_a_group_leaves_out_what_a_filter_hides_and_what_came_later() {
        let mut store = Store::default();
        let one = |id: &str, project: &str, pinned| Thread {
            project: Some(project.into()),
            pinned,
            ..thread(id, Status::Idle, "Launch")
        };
        store.snapshot.threads = vec![one("a", "p", false), one("b", "q", false), one("c", "p", true)];
        let ids = |project: Option<&str>, fixed: Option<&BTreeSet<String>>| {
            let parts = store.parts(&Reach::Here, "", project, ListOrder::State);
            let mut all: Vec<String> = shown(&parts, "Launch", fixed).into_iter().map(|t| t.id).collect();
            all.sort_unstable();
            all
        };
        assert_eq!(ids(None, None), ["a", "b", "c"]);
        assert_eq!(ids(Some("p"), None), ["a", "c"]);
        assert_eq!(store.members("Launch").len(), 3);
        let fixed = BTreeSet::from(["a".to_owned(), "gone".to_owned()]);
        assert_eq!(ids(None, Some(&fixed)), ["a"]);
    }

    #[test]
    fn a_thread_that_stands_open_only_for_its_side_chat_is_away_already() {
        let mut store = Store::default();
        let settled = Thread {
            settled: true,
            ..thread("a", Status::Idle, "Launch")
        };
        let snoozed = Thread {
            snoozed: Some(u64::MAX),
            ..thread("b", Status::Idle, "Launch")
        };
        let side = |of: &str| Thread {
            parent: Some(of.into()),
            ..thread(&format!("side of {of}"), Status::Approval, "")
        };
        store.snapshot.threads = vec![
            settled,
            snoozed,
            side("a"),
            side("b"),
            thread("c", Status::Idle, "Launch"),
        ];
        let parts = store.parts(&Reach::Here, "", None, ListOrder::State);
        let ids = |all: Vec<Thread>| all.into_iter().map(|t| t.id).collect::<BTreeSet<_>>();
        let all = shown(&parts, "Launch", None);
        assert_eq!(ids(still_here(&all)), BTreeSet::from(["c".to_owned()]));
        assert_eq!(ids(all).len(), 3);
    }

    #[test]
    fn the_control_thread_keeps_its_place_and_stays_among_several() {
        let control = Thread {
            control: true,
            ..thread("c", Status::Idle, "Launch")
        };
        let all = [thread("a", Status::Idle, "Launch"), control];
        for those in [placeable(&all), leaving(&all)] {
            assert_eq!(those.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["a"]);
        }
        assert_eq!(placeable(&all[1..]).len(), 0);
        let parts = parts(all.to_vec(), ListOrder::State);
        let first = lines(&parts, &Folds::new(), None);
        assert_eq!(keys(&first)[..2], ["thread/c", "title/My groups"]);
    }

    #[test]
    fn only_what_was_seen_put_away_is_woken() {
        let plain = thread("a", Status::Idle, "");
        let settled = Thread {
            settled: true,
            ..thread("b", Status::Idle, "")
        };
        let snoozed = Thread {
            snoozed: Some(9),
            ..thread("c", Status::Idle, "")
        };
        let calls = wakes(&[plain, settled, snoozed]);
        assert!(matches!(&calls[..], [
            ThreadCall::Settle { thread: b, settled: false },
            ThreadCall::Snooze { thread: c, until: None },
        ] if b == "b" && c == "c"));
    }

    #[test]
    fn no_heading_takes_a_whole_group_apart() {
        use ListKind::{Newest, Pinned, Project, Quiet, Settled, Unseen, Working};
        assert!([Pinned, Settled].iter().all(|kind| takes(*kind, true)));
        assert!(
            [Working, Unseen, Quiet, Project, Newest]
                .iter()
                .all(|kind| !takes(*kind, true))
        );
        assert!(
            [Pinned, Working, Unseen, Quiet, Settled]
                .iter()
                .all(|kind| takes(*kind, false))
        );
        assert!(!takes(ListKind::NeedsYou, false));
        assert!(![false, true].iter().any(|whole| takes(ListKind::Control, *whole)));
        assert!(!folds(ListKind::Control));
    }

    #[test]
    fn a_new_group_gets_a_name_of_its_own() {
        let taken = ["New group", "New group 2", "Launch"].map(str::to_owned);
        assert_eq!(free_name(&[]), "New group");
        assert_eq!(free_name(&taken), "New group 3");
    }

    #[test]
    fn a_new_group_is_named_in_the_list_only_when_it_shows_there() {
        let mut one = thread("a", Status::Idle, "Launch");
        let mut agrees = |change: fn(&mut Thread)| {
            change(&mut one);
            let all = parts(vec![one.clone()], ListOrder::State);
            assert_eq!(all.iter().any(|p| p.kind == ListKind::Group), shows(&one), "{one:?}");
            shows(&one)
        };
        assert!(agrees(|_| ()) && agrees(|t| t.status = Status::Approval));
        assert!(!agrees(|t| (t.status, t.pinned) = (Status::Idle, true)));
        assert!(!agrees(|t| (t.pinned, t.settled) = (false, true)));
        assert!(!agrees(|t| (t.settled, t.snoozed) = (false, Some(9))));
    }

    #[test]
    fn a_group_stays_shut_under_its_new_name() {
        let mut own = Folds::from([("Group/New group".to_owned(), false), ("Group/Launch".to_owned(), true)]);
        rename(&mut own, "New group", "Launch");
        assert_eq!(own, Folds::from([("Group/Launch".to_owned(), false)]));
        rename(&mut own, "Other", "Launch");
        assert_eq!(own, Folds::new());
    }

    #[test]
    fn a_thread_moves_one_place_and_not_past_the_ends() {
        let part = ListPart {
            threads: ["a", "b", "c"].map(|id| thread(id, Status::Idle, "")).to_vec(),
            ..ListPart::default()
        };
        let to = |id, down| beside(&part, id, down);
        let above = |id: &str| Some(Spot::Above(id.into()));
        assert_eq!((to("a", false), to("c", true), to("x", true)), (None, None, None));
        assert_eq!((to("b", false), to("a", true)), (above("a"), above("c")));
        assert_eq!(to("b", true), Some(Spot::Last));
    }

    #[test]
    fn the_arrows_skip_what_cannot_be_chosen_and_stop_at_the_ends() {
        let all = parts(some(), ListOrder::State);
        let shown = lines(&all, &Folds::new(), None);
        let mut at = None;
        let mut seen = Vec::new();
        for _ in 0..20 {
            at = next(&all, &shown, at.as_deref(), true);
            seen.extend(at.clone());
        }
        seen.dedup();
        assert!(
            seen.iter().all(|k| !k.starts_with("title/") && k != "Working/Working"),
            "{seen:?}"
        );
        assert_eq!(seen.last().map(String::as_str), Some("Quiet/Quiet"));
        assert_eq!(next(&all, &shown, Some(&seen[0]), false).as_ref(), Some(&seen[0]));
    }
}
