use super::tests::{shows, thread};
use super::*;
use crate::Status;

fn read(id: &str, status: Status, at: u64) -> Detail {
    Detail {
        thread: thread(id, status, at),
        at,
        ..Detail::default()
    }
}

fn told(id: &str, status: Status, n: u64) -> (u64, Event) {
    let thread = Box::new(thread(id, status, n));
    (n, Event::Thread { thread })
}

fn knows(store: &Store, id: &str) -> (Option<Status>, Option<Status>) {
    let detail = store.details.get(id).map(|d| d.thread.status);
    (store.thread(id).map(|t| t.status), detail)
}

#[test]
fn an_older_answer_does_not_take_the_place_of_a_newer_one() {
    let mut store = Store::default();
    shows(&mut store, read("t", Status::Idle, 5));
    shows(&mut store, read("t", Status::Working, 4));
    assert_eq!(store.details["t"].thread.status, Status::Idle);
    shows(&mut store, read("t", Status::Failed, 6));
    assert_eq!(store.details["t"].thread.status, Status::Failed);
}

#[test]
fn an_answer_from_before_everything_was_loaded_again_is_dropped() {
    let mut store = Store::default();
    let (n, event) = told("t", Status::Idle, 7);
    store.hear(n, event);
    let asked = store.asks();
    store.hear(0, Event::Resync);
    assert!(!store.current(asked));
    assert!(!store.open(read("t", Status::Working, 900), asked));
    store.answered(told("t", Status::Working, 900).1, asked);
    assert_eq!(knows(&store, "t"), (Some(Status::Idle), None));
    shows(&mut store, read("t", Status::Failed, 1));
    assert_eq!(knows(&store, "t").1, Some(Status::Failed));
}

#[test]
fn a_removed_thread_stays_away_from_the_list_and_the_details() {
    let mut store = Store::default();
    let asked = store.asks();
    for id in ["t", "other"] {
        let (n, event) = told(id, Status::Working, 39);
        store.hear(n, event);
    }
    store.hear(40, Event::ThreadRemoved { id: "t".into() });
    assert!(store.open(read("t", Status::Working, 38), asked));
    store.answered(told("t", Status::Working, 38).1, asked);
    assert_eq!(knows(&store, "t"), (None, None));
    assert!(store.is_removed("t") && !store.is_removed("other"));
    assert_eq!(knows(&store, "other"), (Some(Status::Working), None));
}

#[test]
fn a_thread_that_comes_back_is_there_whichever_word_of_it_is_first() {
    let removed = || Event::ThreadRemoved { id: "t".into() };
    let here = (Some(Status::Idle), Some(Status::Idle));

    let mut store = Store::default();
    store.hear(40, removed());
    let (n, event) = told("t", Status::Idle, 42);
    store.hear(n, event);
    shows(&mut store, read("t", Status::Idle, 42));
    assert_eq!(knows(&store, "t"), here);
    assert!(!store.is_removed("t"));

    let mut store = Store::default();
    store.hear(40, removed());
    let asked = store.asks();
    store.answered(told("t", Status::Idle, 41).1, asked);
    assert_eq!(knows(&store, "t").0, Some(Status::Idle));

    let mut store = Store::default();
    shows(&mut store, read("t", Status::Idle, 42));
    let (n, event) = told("t", Status::Working, 39);
    store.hear(n, event);
    store.hear(40, removed());
    assert_eq!(knows(&store, "t"), here);
    store.hear(43, removed());
    assert_eq!(knows(&store, "t"), (None, None));
}

#[test]
fn the_list_never_goes_back_behind_the_open_thread() {
    let mut store = Store::default();
    store.snapshot.threads = vec![thread("t", Status::Idle, 3)];
    shows(&mut store, read("t", Status::Idle, 3));
    for (n, event) in [told("t", Status::Working, 2), told("t", Status::Idle, 3)] {
        store.hear(n, event);
        assert_eq!(knows(&store, "t"), (Some(Status::Idle), Some(Status::Idle)));
    }
    let (n, event) = told("t", Status::Working, 4);
    store.hear(n, event);
    assert_eq!(knows(&store, "t"), (Some(Status::Working), Some(Status::Working)));
}

#[test]
fn an_answer_counts_only_when_the_stream_told_nothing_of_it_since() {
    let both = |status| (Some(status), Some(status));
    let mut store = Store::default();
    shows(&mut store, read("t", Status::Working, 3));
    let early = store.asks();
    let (n, event) = told("other", Status::Idle, 4);
    store.hear(n, event);
    store.answered(told("t", Status::Approval, 5).1, early);
    assert_eq!(knows(&store, "t"), both(Status::Approval));
    let (n, event) = told("t", Status::Idle, 6);
    store.hear(n, event);
    store.answered(told("t", Status::Working, 5).1, early);
    assert_eq!(knows(&store, "t"), both(Status::Idle));

    let asked = store.asks();
    shows(&mut store, read("t", Status::Failed, 8));
    store.answered(told("t", Status::Working, 7).1, asked);
    let (n, event) = told("t", Status::Working, 7);
    store.hear(n, event);
    assert_eq!(knows(&store, "t"), both(Status::Failed));
    let asked = store.asks();
    store.answered(told("t", Status::Working, 9).1, asked);
    assert_eq!(knows(&store, "t"), both(Status::Working));
}

#[test]
fn a_project_does_not_come_back_with_an_old_answer() {
    let project = |name: &str| Event::Project {
        project: Box::new(Project {
            id: "p".into(),
            name: name.into(),
            ..Project::default()
        }),
    };
    let mut store = Store::default();
    store.hear(1, project("Old"));
    let asked = store.asks();
    store.hear(2, project("New"));
    store.answered(project("Old"), asked);
    assert_eq!(store.snapshot.projects[0].name, "New");
    let asked = store.asks();
    store.hear(3, Event::ProjectRemoved { id: "p".into() });
    store.answered(project("New"), asked);
    assert_eq!(store.snapshot.projects, []);
}

#[test]
fn an_answer_older_than_the_memory_is_asked_for_again() {
    let queue = |queued: &str, key| Event::Queue {
        thread: "t".into(),
        queued: vec![queued.into()],
        keys: vec![key],
    };
    let mut store = Store::default();
    let asked = store.asks();
    store.hear(2, queue("New", 8));
    let rest = |store: &mut Store, from: u64| {
        for n in (from..).take(HEARD) {
            let (n, event) = told("other", Status::Working, n);
            store.hear(n, event);
        }
    };
    let old = |at| Detail {
        queued: vec!["Old".into()],
        keys: vec![7],
        ..read("t", Status::Working, at)
    };
    assert!(store.clone().open(old(1), asked));
    rest(&mut store, 3);
    assert!(!store.open(old(1), asked));
    assert!(!store.details.contains_key("t"));
    rest(&mut store, 2_000);
    assert!(store.open(read("t", Status::Working, 2), asked));
    store.hear(0, Event::Resync);
    shows(&mut store, old(1));
    assert_eq!(store.details["t"].keys, [7]);
}

#[test]
fn the_list_hears_what_the_open_thread_holds_already() {
    let mut store = Store::default();
    store.snapshot.threads = vec![thread("t", Status::Starting, 1)];
    shows(
        &mut store,
        Detail {
            thread: thread("t", Status::Idle, 3),
            at: 3,
            ..Detail::default()
        },
    );
    for (n, status) in [(2, Status::Working), (3, Status::Idle)] {
        let thread = Box::new(thread("t", status, n));
        store.hear(n, Event::Thread { thread });
        assert_eq!(store.details["t"].thread.status, Status::Idle);
    }
    assert_eq!(store.thread("t").unwrap().status, Status::Idle);
}

#[test]
fn the_list_shows_what_an_opened_thread_knows_and_what_came_later() {
    let mut store = Store::default();
    store.snapshot.threads = vec![thread("t", Status::Starting, 1)];
    let told = |status, updated| Event::Thread {
        thread: Box::new(thread("t", status, updated)),
    };
    let known = |status, at| Detail {
        thread: thread("t", status, at),
        at,
        ..Detail::default()
    };
    shows(&mut store, known(Status::Idle, 38));
    store.hear(38, told(Status::Idle, 38));
    assert_eq!(store.snapshot.threads[0].status, Status::Idle);
    store.hear(39, told(Status::Working, 39));
    shows(&mut store, known(Status::Idle, 38));
    assert_eq!(store.snapshot.threads[0].status, Status::Working);
}
