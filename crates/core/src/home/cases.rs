use super::draw::LISTED;
use super::*;
use crate::Helper;
use crate::linked::{Linked, Tie};
use crate::model::{Limit, Status, Thread};
use crate::needs::{COPIES, STEPS};

const TODAY: u64 = 1_000;
const NOW: u64 = 9_000;

fn thread(id: &str, status: Status, stood: u64) -> Thread {
    Thread {
        id: id.into(),
        title: format!("T{id}"),
        project: Some("p".into()),
        status,
        stood: Some(stood),
        working_since: status.busy().then_some(stood),
        ..Thread::default()
    }
}

fn done(id: &str, at: u64) -> Thread {
    Thread {
        finished: Some(at),
        ..thread(id, Status::Idle, at)
    }
}

fn shown(threads: &[Thread], written: &Written) -> Home {
    let project = crate::Project {
        id: "p".into(),
        name: "atlas".into(),
        ..crate::Project::default()
    };
    let asks = |t: &Thread| (t.status == Status::Approval).then(|| "Run ls".to_owned());
    let subjects = threads.iter().map(|thread| Subject {
        thread,
        asks: asks(thread),
    });
    home(&Given {
        subjects: subjects.collect(),
        projects: &[project],
        boards: &[],
        written,
        now: NOW,
        today: TODAY,
    })
}

fn ids(list: &[Happening]) -> String {
    let id = |e: &Happening| e.id.rsplit('/').next().unwrap_or_default().to_owned();
    list.iter().map(id).collect::<Vec<_>>().join(" ")
}

fn says(text: &str, at: u64) -> Saying {
    Saying {
        text: text.into(),
        at,
        until: NOW + 1,
        by: Who {
            name: "Old name".into(),
            thread: Some("c".into()),
            app: None,
        },
        knew: Vec::new(),
    }
}

#[test]
fn without_any_agent_the_threads_are_in_their_places_and_the_headline_is_right() {
    let none = Written::default();
    let mut all = vec![
        thread("w", Status::Working, 50),
        thread("v", Status::Starting, 20),
        done("d", 2_000),
        done("e", 3_000),
        done("old", 900),
    ];
    let home = shown(&all, &none);
    assert_eq!((ids(&home.now), ids(&home.done)), ("v w".into(), "e d".into()));
    assert_eq!((home.headline.text.as_str(), home.headline.by), ("All good", None));
    all.push(thread("a", Status::Approval, 70));
    assert_eq!(shown(&all, &none).headline.text, "One thread needs you");
    all.push(thread("b", Status::Approval, 80));
    assert_eq!(shown(&all, &none).headline.text, "Two threads need you");
    all.push(Thread {
        error: Some("It broke\n\u{202e}badly".into()),
        ..thread("f", Status::Failed, 60)
    });
    let home = shown(&all, &none);
    assert_eq!(
        (ids(&home.wrong), home.headline.text.as_str()),
        ("f b a".into(), "One thing went wrong")
    );
    assert_eq!((home.count.failed, home.count.asking, home.count.now), (1, 2, 2));
    let [failed, asks, _] = &home.wrong[..] else { panic!() };
    assert_eq!(
        (failed.word.as_str(), failed.line.as_str()),
        ("Failed", "It broke badly")
    );
    assert_eq!((asks.project.as_str(), asks.line.as_str()), ("atlas", "Run ls"));
    assert_eq!((asks.stand, asks.since), (Stand::NeedsYou, 80));
}

#[test]
fn what_a_person_put_away_is_no_trouble_but_a_question_always_shows() {
    let failed = thread("f", Status::Failed, 60);
    let away = [
        Thread {
            settled: true,
            ..failed.clone()
        },
        Thread {
            snoozed: Some(NOW * 2),
            ..failed.clone()
        },
        Thread {
            archived: true,
            ..failed
        },
    ];
    assert_eq!(shown(&away, &Written::default()), shown(&[], &Written::default()));
    let helper = Thread {
        parent: Some("w".into()),
        task: true,
        ..thread("h", Status::Approval, 90)
    };
    let limited = Thread {
        limit: Some(Limit {
            since: 40,
            ..Limit::default()
        }),
        ..done("l", 2_000)
    };
    let home = shown(
        &[thread("w", Status::Working, 50), helper, limited],
        &Written::default(),
    );
    assert_eq!((ids(&home.wrong), home.now.len()), ("h l".into(), 0));
    let [asks, limit] = &home.wrong[..] else { panic!() };
    assert_eq!(
        (asks.thread.as_deref(), asks.title.as_str(), asks.since),
        (Some("w"), "Tw", 90)
    );
    assert_eq!(
        (limit.stand, limit.line.contains("usage limit")),
        (Stand::NeedsYou, true)
    );
}

#[test]
fn a_pull_request_merged_today_is_there_once() {
    let pull = |n: u32, at| Linked {
        link: format!("https://example.com/pull/{n}"),
        kind: Tie::Pull,
        title: "Other".into(),
        merged: at,
        ..Linked::default()
    };
    let quiet = Thread {
        linked: vec![pull(7, Some(4_000)), pull(8, Some(10)), pull(9, None)],
        ..done("q", 500)
    };
    let busy = Thread {
        linked: vec![pull(7, Some(4_100)), pull(5, Some(5_000))],
        ..thread("b", Status::Working, 60)
    };
    let home = shown(&[quiet, busy], &Written::default());
    let all: Vec<_> = home
        .done
        .iter()
        .map(|e| (e.title.as_str(), e.word.as_str(), e.line.as_str(), e.since))
        .collect();
    assert_eq!(all, [("Other", "Merged", "#5", 5_000), ("Tq", "Merged", "#7", 4_000)]);
}

#[test]
fn an_older_headline_never_hides_a_newer_failure_or_question() {
    let control = Thread {
        title: "Control".into(),
        ..done("c", 10)
    };
    let of = |more: Option<Thread>, said: Saying| {
        let written = Written {
            headline: Some(said),
            ..Written::default()
        };
        let all: Vec<Thread> = std::iter::once(control.clone()).chain(more).collect();
        let headline = shown(&all, &written).headline;
        (headline.text, headline.by, headline.at)
    };
    let shows = |text: &str| (text.to_owned(), Some("Control".to_owned()), Some(100));
    assert_eq!(of(None, says("Calm", 100)), shows("Calm"));
    let knows = |at| Saying {
        knew: vec!["thread/f".into()],
        ..says("One is being fixed", at)
    };
    let failed = |at| Some(thread("f", Status::Failed, at));
    assert_eq!(of(failed(100), knows(100)).0, "One is being fixed");
    assert_eq!(of(failed(101), knows(100)).0, "One thing went wrong");
    assert_eq!(of(failed(100), says("Calm", 100)).0, "One thing went wrong");
    let asks = Some(thread("a", Status::Approval, 101));
    assert_eq!(of(asks, says("Calm", 100)).0, "One thread needs you");
    let ended = Saying {
        until: NOW,
        ..says("Calm", 100)
    };
    assert_eq!(of(None, ended), ("All good".into(), None, None));
    assert_eq!(of(None, knows(100)).0, "All good");
}

#[test]
fn a_line_stays_until_its_thread_begins_anew_fails_or_asks() {
    let written = Written {
        lines: [("t".to_owned(), says("616 tests passed", 100))].into(),
        ..Written::default()
    };
    let line = |t: Thread| {
        let home = shown(&[t], &written);
        let all = home.wrong.iter().chain(&home.now).chain(&home.done);
        all.map(|e| e.line.clone()).collect::<String>()
    };
    assert_eq!(line(thread("t", Status::Working, 90)), "616 tests passed");
    assert_eq!(line(done("t", 2_000)), "616 tests passed");
    assert_eq!(line(thread("t", Status::Working, 101)), "");
    assert_eq!(line(thread("t", Status::Failed, 101)), "");
    assert_eq!(line(thread("t", Status::Approval, 101)), "Run ls");
    assert_eq!(line(thread("t", Status::Failed, 99)), "616 tests passed");
}

#[test]
fn entries_for_other_work_count_and_end() {
    let own = |id: &str, wrong, at| Own {
        id: id.into(),
        wrong,
        at,
        until: NOW + 1,
        ..Own::default()
    };
    let gone = Own {
        until: NOW,
        ..own("gone", true, 5_000)
    };
    let written = Written {
        entries: vec![own("x", true, 5_000), gone, own("y", false, 6_000), own("z", false, 20)],
        ..Written::default()
    };
    let home = shown(&[], &written);
    assert_eq!((ids(&home.wrong), ids(&home.done)), ("x".into(), "y".into()));
    assert_eq!(home.headline.text, "One thing went wrong");
    assert_eq!(home.wrong[0].actions[0].act, "home.drop");
}

#[test]
fn only_the_first_of_many_are_listed_and_all_are_counted() {
    let all: Vec<Thread> = (0..300)
        .map(|n| thread(&format!("{n:03}"), Status::Failed, n))
        .collect();
    let home = shown(&all, &Written::default());
    assert_eq!((home.wrong.len(), home.count.failed), (LISTED, 300));
    assert_eq!(home.headline.text, "300 things went wrong");
}

#[test]
fn what_a_helper_or_a_side_chat_needs_shows_at_its_thread_beside_its_own_trouble() {
    let child = |id: &str, of: &str, task, status, stood| Thread {
        parent: Some(of.into()),
        task,
        error: Some(format!("{id} broke")),
        ..thread(id, status, stood)
    };
    let failed = Thread {
        error: Some("It broke".into()),
        ..thread("f", Status::Failed, 50)
    };
    let all = [
        failed.clone(),
        child("h", "f", true, Status::Approval, 60),
        done("i", 2_000),
        child("s", "i", false, Status::Approval, 70),
        done("k", 2_000),
        child("j", "k", true, Status::Failed, 80),
        thread("w", Status::Working, 10),
        child("v", "w", true, Status::Failed, 90),
    ];
    let home = shown(&all, &Written::default());
    let told: Vec<_> = home.wrong.iter().map(|e| (e.title.as_str(), e.line.as_str())).collect();
    let want = [
        ("Tw", "v broke"),
        ("Tk", "j broke"),
        ("Tf", "It broke"),
        ("Ti", "Run ls"),
        ("Tf", "Run ls"),
    ];
    assert_eq!(told, want);
    assert!(
        home.wrong
            .iter()
            .all(|e| e.thread.as_ref().is_some_and(|t| "fikw".contains(t.as_str())))
    );
    assert_eq!((home.count.failed, home.count.asking), (3, 2));
    assert_eq!((ids(&home.now), ids(&home.done)), ("w".into(), "k".into()));
    let settled = Thread {
        settled: true,
        ..failed
    };
    let away = [
        settled,
        child("j", "f", true, Status::Failed, 80),
        child("h", "f", true, Status::Approval, 60),
    ];
    assert_eq!(ids(&shown(&away, &Written::default()).wrong), "h");
}

#[test]
fn a_question_on_another_computer_shows_at_the_thread_it_works_for() {
    let helper = |id: &str, stand| Helper {
        id: id.into(),
        computer: "c1".into(),
        on: "Server".into(),
        thread: Some(format!("t-{id}")),
        title: "Slow tests".into(),
        stand,
        since: 60,
        ..Helper::default()
    };
    let works = Thread {
        helpers: vec![helper("a", Stand::NeedsYou), helper("b", Stand::Failed)],
        ..thread("w", Status::Working, 10)
    };
    let away = Thread {
        archived: true,
        ..works.clone()
    };
    let home = shown(&[works], &Written::default());
    let asks = &home.wrong[0];
    assert_eq!(
        (home.wrong.len(), home.count.asking, ids(&home.now)),
        (1, 1, String::new())
    );
    assert_eq!((asks.title.as_str(), asks.place.as_deref()), ("Tw", Some("far/c1/t-a")));
    assert_eq!(asks.line, "Its agent on Server asks. Answer it there: Slow tests");
    assert_eq!(shown(&[away], &Written::default()).wrong, []);
}

#[test]
fn an_agent_never_talks_over_what_is_wrong() {
    let failed = Thread {
        error: Some("Three tests fail".into()),
        ..thread("f", Status::Failed, 50)
    };
    let all = [
        failed,
        thread("a", Status::Approval, 60),
        thread("w", Status::Working, 10),
    ];
    let lines = ["f", "a", "w"].map(|id| (id.to_owned(), says("Tests passed", 100)));
    let written = Written {
        headline: Some(Saying {
            knew: vec!["thread/f".into(), "thread/a".into()],
            ..says("All good", 100)
        }),
        lines: lines.into(),
        ..Written::default()
    };
    let home = shown(&all, &written);
    assert_eq!(home.headline.text, "All good");
    assert_eq!(home.headline.still.as_deref(), Some("One thing went wrong"));
    let told: Vec<_> = home.wrong.iter().map(|e| (e.line.as_str(), e.why.as_str())).collect();
    assert_eq!(told, [("Tests passed", "Three tests fail"), ("Tests passed", "Run ls")]);
    assert_eq!(
        (home.now[0].line.as_str(), home.now[0].why.as_str()),
        ("Tests passed", "")
    );
    let bare = shown(&all, &Written::default());
    assert_eq!((bare.headline.still, bare.wrong[0].why.as_str()), (None, ""));
    let calm = Written {
        headline: Some(says("Calm", 100)),
        ..Written::default()
    };
    assert_eq!(shown(&all[2..], &calm).headline.still, None);
}

#[test]
fn home_says_nothing_twice_and_names_no_project_where_there_is_none() {
    let mut all = vec![thread("f", Status::Failed, 50), thread("w", Status::Working, 60)];
    (all[1].project, all[1].cwd) = (None, "/data/scratch/2030-01-01-try-1a2b".into());
    let same = Written {
        headline: Some(Saying {
            knew: vec!["thread/f".into()],
            ..says("One thing went wrong", 100)
        }),
        ..Written::default()
    };
    let home = shown(&all, &same);
    assert_eq!(
        (home.headline.text.as_str(), home.headline.still),
        ("One thing went wrong", None)
    );
    assert_eq!(
        [home.wrong[0].project.as_str(), home.now[0].project.as_str()],
        ["atlas", ""]
    );
}

#[test]
fn failures_never_cut_what_waits_for_the_person() {
    let mut all: Vec<Thread> = (0..60)
        .map(|n| thread(&format!("f{n:02}"), Status::Failed, 500 + n))
        .collect();
    all.push(thread("a", Status::Approval, 10));
    let waits = Thread {
        unsent: Some(20),
        ..done("m", 2_000)
    };
    all.push(waits);
    let home = shown(&all, &Written::default());
    let asks: Vec<_> = home.wrong.iter().filter(|e| e.stand == Stand::NeedsYou).collect();
    let told: Vec<_> = asks.iter().map(|e| (e.title.as_str(), e.line.as_str())).collect();
    assert_eq!(told, [("Tm", "A message waits for you"), ("Ta", "Run ls")]);
    assert_eq!(
        (home.wrong.len(), home.count.failed, home.more.failed),
        (LISTED + 2, 60, 10)
    );
    assert_eq!((home.more.asking, home.more.now, home.more.done), (0, 0, 0));
    let left = format!("and {} more", home.more.failed);
    assert_eq!(home.more.left_out(), [Some(left), None, None]);
}

#[test]
fn what_agents_wrote_never_takes_the_place_of_what_the_service_saw() {
    let own = |n: u64, wrong| Own {
        id: format!("o{n:02}"),
        wrong,
        at: 8_000 + n,
        until: NOW + 1,
        ..Own::default()
    };
    let written = Written {
        entries: (0..60)
            .map(|n| own(n, true))
            .chain((60..120).map(|n| own(n, false)))
            .collect(),
        ..Written::default()
    };
    let failed = (0..45).map(|n| thread(&format!("f{n:02}"), Status::Failed, 10 + n));
    let ended = (0..45).map(|n| done(&format!("d{n:02}"), 1_500 + n));
    let all: Vec<Thread> = failed.chain(ended).chain([thread("a", Status::Approval, 10)]).collect();
    let home = shown(&all, &written);
    let seen = |list: &[Happening]| list.iter().filter(|e| e.by.is_none()).count();
    assert_eq!((home.wrong.len(), seen(&home.wrong)), (LISTED + 46, 46));
    assert!(home.wrong[..46].iter().all(|e| e.by.is_none()));
    assert_eq!((home.done.len(), seen(&home.done)), (LISTED + 45, 45));
    assert_eq!(
        (home.count.failed, home.more.failed, home.more.asking, home.more.done),
        (105, 10, 0, 10)
    );
}

#[test]
fn a_headline_knows_of_everything_that_is_wrong_also_of_what_is_not_listed() {
    let all: Vec<Thread> = (0..60)
        .map(|n| thread(&format!("f{n:02}"), Status::Failed, 10))
        .collect();
    let nothing = Written::default();
    let subjects = all.iter().map(|thread| Subject { thread, asks: None }).collect();
    let knew = troubles(&Given {
        subjects,
        projects: &[],
        boards: &[],
        written: &nothing,
        now: NOW,
        today: TODAY,
    });
    assert_eq!(knew.len(), 60);
    let written = Written {
        headline: Some(Saying {
            knew,
            ..says("All are being fixed", 100)
        }),
        ..Written::default()
    };
    assert_eq!(shown(&all, &written).headline.text, "All are being fixed");
}

#[test]
fn a_long_day_writes_out_only_what_it_shows_and_looks_once_at_each_pull_request() {
    let merged = |n: u64| Thread {
        pull_request: Some(format!("https://github.com/o/r/pull/{}", n / 2)),
        merged: Some(TODAY + n),
        ..done(&n.to_string(), TODAY + n)
    };
    let all: Vec<Thread> = (0..2_000).map(merged).collect();
    COPIES.set(0);
    STEPS.set(0);
    let home = shown(&all, &Written::default());
    assert_eq!(
        (home.done.len(), home.count.done, home.more.done),
        (LISTED, 2_000, 1_950)
    );
    assert_eq!((COPIES.get(), STEPS.get()), (LISTED, 2_000));
    assert_eq!(home.done[0].id, "thread/1999");
}

#[test]
fn the_control_thread_shows_only_when_it_needs_the_person() {
    let control = |status| Thread {
        control: true,
        finished: Some(2_000),
        ..thread("c", status, 2_000)
    };
    for (status, wrong) in [
        (Status::Working, ""),
        (Status::Idle, ""),
        (Status::Failed, "c"),
        (Status::Approval, "c"),
    ] {
        let home = shown(&[control(status)], &Written::default());
        assert_eq!(
            (ids(&home.wrong).as_str(), home.now.len(), home.done.len()),
            (wrong, 0, 0)
        );
    }
}
