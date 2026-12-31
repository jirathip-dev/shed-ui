use crate::rig::{Rig, kept, opened, rig, until};
use shed_ui_core::call::StartThread;
use shed_ui_core::{Reach, Reply, ShelfCall, Thread, ThreadCall};

fn ready(rig: &Rig) -> Vec<String> {
    let project = rig.project(true);
    let threads: Vec<String> = (0..3).map(|_| rig.start(&project, false).id).collect();
    for id in &threads {
        rig.finish(id, "Fix the login page", "Done");
    }
    threads
}

fn now(rig: &Rig, id: &str) -> Thread {
    rig.hub.snapshot().threads.into_iter().find(|t| t.id == id).unwrap()
}

fn open(rig: &Rig) -> Vec<String> {
    let mut store = shed_ui_core::Store::default();
    store.snapshot = rig.hub.snapshot();
    store
        .sections(&Reach::Here, "", None)
        .open
        .into_iter()
        .map(|t| t.id)
        .collect()
}

fn join(rig: &Rig, ids: &[&String], group: Option<&str>) {
    rig.call(ShelfCall::Join {
        threads: ids.iter().map(|id| (*id).clone()).collect(),
        group: group.map(str::to_owned),
    });
}

#[test]
fn threads_share_a_group_and_what_starts_from_them_joins_it() {
    let rig = rig();
    let ids = ready(&rig);
    let [a, b, c] = &ids[..] else { panic!() };
    join(&rig, &[b, a], Some(" Login "));
    assert_eq!(open(&rig), [b, a, c].map(String::clone));
    assert_eq!(now(&rig, a).group.as_deref(), Some("Login"));
    let Reply::Thread { thread: fork } = rig.call(ThreadCall::Fork {
        thread: a.clone(),
        item: None,
    }) else {
        panic!()
    };
    assert_eq!(open(&rig), [b, a, &fork.id, c].map(String::clone));
    let start = StartThread {
        project: now(&rig, a).project,
        text: "More".into(),
        agent: "claude-acp".into(),
        group: Some("Login".into()),
        ..StartThread::default()
    };
    let Reply::Thread { thread: more } = rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    assert_eq!(open(&rig)[3], more.id);
    rig.finish(&more.id, "More", "Done");
    assert_eq!(open(&rig)[3], more.id);
    rig.call(ShelfCall::Regroup {
        group: "Login".into(),
        name: Some("Sign in".into()),
    });
    assert_eq!(now(&rig, &more.id).group.as_deref(), Some("Sign in"));
    rig.call(ShelfCall::Regroup {
        group: "Sign in".into(),
        name: None,
    });
    assert!(rig.hub.snapshot().threads.iter().all(|t| t.group.is_none()));
    let blank = ShelfCall::Join {
        threads: ids.clone(),
        group: Some(" ".into()),
    };
    assert!(rig.session.call(blank).is_err());
}

#[test]
fn a_whole_group_goes_above_another_and_changes_nothing_else() {
    let rig = rig();
    let ids = ready(&rig);
    let [a, b, c] = &ids[..] else { panic!() };
    join(&rig, &[a], Some("Login"));
    join(&rig, &[b, c], Some("Sign in"));
    let arrange = |group: &str, above: Option<&str>| {
        rig.call(ShelfCall::Arrange {
            group: group.into(),
            above: above.map(str::to_owned),
        });
        open(&rig)
    };
    let place = |of: &[String], id: &String| of.iter().position(|x| x == id);
    let up = arrange("Sign in", Some("Login"));
    assert_eq!((place(&up, a), up.len()), (Some(2), 3));
    let down = arrange("Sign in", None);
    assert_eq!(place(&down, a), Some(0));
    assert_eq!(place(&down, b) < place(&down, c), place(&up, b) < place(&up, c));
    assert_eq!(now(&rig, b).group.as_deref(), Some("Sign in"));
    let blank = ShelfCall::Arrange {
        group: " ".into(),
        above: None,
    };
    assert!(rig.session.call(blank).is_err());
}

#[test]
fn a_thread_stays_where_it_is_put_until_its_agent_finishes_again() {
    let rig = rig();
    let ids = ready(&rig);
    let put = |id: &String, pinned, above: Option<&String>| {
        rig.call(ShelfCall::Put {
            threads: vec![id.clone()],
            pinned,
            group: None,
            above: above.cloned(),
        });
    };
    let top = open(&rig);
    put(&top[2], false, Some(&top[0]));
    assert_eq!(open(&rig), [&top[2], &top[0], &top[1]].map(String::clone));
    put(&top[0], false, None);
    assert_eq!(open(&rig), [&top[2], &top[1], &top[0]].map(String::clone));
    rig.finish(&top[1], "Again", "Done");
    until("it to come up", || (open(&rig)[0] == top[1]).then_some(()));
    let shelf = now(&rig, &ids[0]).shelf();
    rig.call(ThreadCall::Archive {
        thread: ids[0].clone(),
        archived: true,
    });
    assert_eq!(open(&rig).len(), 2);
    let before = shelf.clone();
    rig.call(ShelfCall::Restore { shelves: vec![shelf] });
    assert_eq!((open(&rig).len(), now(&rig, &ids[0]).shelf()), (3, before));
    rig.call(ThreadCall::Settle {
        thread: ids[0].clone(),
        settled: true,
    });
    rig.call(ThreadCall::Snooze {
        thread: ids[1].clone(),
        until: Some(u64::MAX),
    });
    for id in &ids[..2] {
        put(id, true, None);
    }
    let [settled, snoozed] = [0, 1].map(|n| now(&rig, &ids[n]));
    assert!(settled.pinned && settled.settled);
    assert!(snoozed.pinned && snoozed.snoozed.is_some());
}

#[test]
fn what_was_said_is_found_in_every_thread_but_the_archived() {
    let rig = rig();
    let ids = ready(&rig);
    rig.finish(&ids[1], "And now the \"Logout\" link", "It is gone: 100% sure");
    let seek = |query: &str| {
        let Reply::Hits { hits } = rig.call(ShelfCall::Seek { query: query.into() }) else {
            panic!()
        };
        hits
    };
    assert_eq!(seek("login PAGE").len(), 3);
    let hits = seek("logout link");
    assert_eq!((hits.len(), hits[0].thread.as_str()), (1, ids[1].as_str()));
    assert_eq!(hits[0].text, "And now the \"Logout\" link");
    assert_eq!(seek("\"100% sure\"").len(), 1);
    assert_eq!((seek("\"link logout\"").len(), seek("  ").len()), (0, 0));
    rig.call(ThreadCall::Archive {
        thread: ids[1].clone(),
        archived: true,
    });
    assert_eq!((seek("logout").len(), seek("login").len()), (0, 2));
}

#[test]
fn a_side_chat_whose_thread_is_gone_or_put_away_stands_for_itself() {
    for way in ["delete", "archive", "rule", "restart"] {
        let rig = rig();
        let id = ready(&rig).remove(0);
        let start = StartThread {
            text: "Why?".into(),
            beside: Some(id.clone()),
            ..StartThread::default()
        };
        let Reply::Thread { thread: aside } = rig.call(ThreadCall::Start(start)) else {
            panic!()
        };
        rig.finish(&aside.id, "Why?", "So");
        let away = |archived| ThreadCall::Archive {
            thread: id.clone(),
            archived,
        };
        if way == "rule" {
            let rules = [("settle_days", "0"), ("archive_days", "3"), ("clean_days", "0")];
            rig.act("threads.rules", &rules).unwrap();
            let (thread, settled) = (id.clone(), true);
            rig.call(ThreadCall::Settle { thread, settled });
            rig.hub.tidy(shed_ui_service::now() + 4 * 86_400);
            assert!(now(&rig, &id).archived);
        } else if way == "restart" {
            rig.hub.archive(&id, true).unwrap();
            let again = opened(&rig.shed, &kept(&rig), 1).unwrap();
            let threads = again.snapshot().threads;
            let own = threads.iter().find(|t| t.id == aside.id).unwrap();
            assert!(own.parent.is_none() && !own.archived);
            continue;
        } else {
            rig.call(away(true));
            rig.call(away(false));
            assert_eq!(now(&rig, &aside.id).parent.as_ref(), Some(&id));
            rig.call(away(true));
        }
        if way == "delete" {
            rig.act("threads.delete", &[("id", &id)]).unwrap();
        }
        if way != "rule" {
            assert!(!open(&rig).contains(&aside.id));
            rig.act("threads.restore", &[("id", &aside.id)]).unwrap();
        }
        assert_eq!(now(&rig, &aside.id).parent, None);
        assert!(open(&rig).contains(&aside.id), "{way}");
    }
}
