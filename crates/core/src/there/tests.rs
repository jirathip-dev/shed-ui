use super::*;
use crate::fleet::{Fleet, Moved};
use crate::store::Lists;
use crate::{Event, Helper, ListOrder, Status, Store};

fn thread(id: &str, status: Status) -> Thread {
    Thread {
        id: id.into(),
        title: id.into(),
        status,
        project: Some("p".into()),
        ..Thread::default()
    }
}

fn far(id: &str, status: Status) -> Thread {
    let page = format!("far/air/{id}");
    Thread {
        elsewhere: Some(Elsewhere {
            computer: "air".into(),
            page: page.clone(),
            may: true,
            ..Elsewhere::default()
        }),
        ..thread(&page, status)
    }
}

fn named(id: &str, name: &str) -> Named {
    Named {
        id: id.into(),
        name: name.into(),
    }
}

fn air(threads: Vec<Thread>) -> There {
    There {
        id: "air".into(),
        name: "Air".into(),
        since: 40,
        threads,
        projects: vec![named("p", "App"), named("far/air/q", "Site")],
        ..There::default()
    }
}

fn hears(store: &mut Store, there: There, gone: &[&str]) {
    store.apply(Event::There {
        there: Box::new(there),
        gone: gone.iter().map(|id| (*id).to_owned()).collect(),
    });
}

fn store() -> Store {
    let mut store = Store::default();
    store.snapshot.host = "Mini".into();
    store.snapshot.projects = vec![Project {
        id: "p".into(),
        name: "App".into(),
        ..Project::default()
    }];
    store.snapshot.threads = vec![thread("a", Status::Working), thread("b", Status::Idle)];
    hears(
        &mut store,
        air(vec![far("x", Status::Approval), far("y", Status::Idle)]),
        &[],
    );
    store
}

fn ids(lists: &Lists) -> Vec<String> {
    let part = |p: &crate::ListPart| {
        let all: Vec<&str> = p.threads.iter().map(|t| t.id.as_str()).collect();
        format!("{}: {}", p.name, all.join(" "))
    };
    lists.parts.iter().map(part).collect()
}

fn shown(store: &Store, reach: &Reach) -> Vec<String> {
    ids(&store.lists(reach, "", None, ListOrder::State))
}

#[test]
fn a_choice_of_projects_with_one_name_says_their_computers() {
    let mut store = store();
    store.snapshot.there[0].projects.push(named("far/air/r", "App"));
    let names = |store: &Store, reach: &Reach| -> Vec<String> {
        let all = store.snapshot.project_choices(reach);
        all.into_iter().map(|p| p.name).collect()
    };
    assert_eq!(names(&store, &Reach::All), ["App", "Site", "App on Air"]);
    assert_eq!(names(&store, &Reach::Here), ["App"]);
    assert_eq!(store.snapshot.projects_of(&Reach::All)[2].name, "App");
    store.snapshot.projects.clear();
    store.snapshot.there[0].projects.pop();
    store.snapshot.there.push(There {
        id: "studio".into(),
        name: "Studio".into(),
        projects: vec![named("far/studio/s", "Site"), named("p", "App")],
        ..There::default()
    });
    assert_eq!(names(&store, &Reach::All), ["App", "Site on Air", "Site on Studio"]);
    store.snapshot.there.reverse();
    assert_eq!(names(&store, &Reach::All), ["Site on Studio", "App", "Site on Air"]);
    store.snapshot.projects = vec![Project {
        id: "p".into(),
        name: "App".into(),
        archived: true,
        ..Project::default()
    }];
    assert_eq!(names(&store, &Reach::Here), [""; 0]);
}

#[test]
fn more_threads_counts_only_computers_in_reach_with_threads_left_out() {
    let mut snapshot = Snapshot::default();
    snapshot.there.push(air(vec![]));
    assert_eq!(snapshot.more_threads(&Reach::All), None);
    let linked = |name: &str, more| There {
        id: name.to_lowercase(),
        name: name.into(),
        more,
        ..There::default()
    };
    snapshot.there.insert(0, linked("Studio", 12));
    let all = |s: &Snapshot| s.more_threads(&Reach::All);
    assert_eq!(
        all(&snapshot).as_deref(),
        Some("12 more threads on Studio are not shown")
    );
    snapshot.there[1].more = 3;
    assert_eq!(
        all(&snapshot).as_deref(),
        Some("15 more threads on Studio and Air are not shown")
    );
    snapshot.there.push(linked("Mini", 5));
    assert_eq!(
        all(&snapshot).as_deref(),
        Some("20 more threads on 3 computers are not shown")
    );
    let only = Reach::Only { computer: "air".into() };
    assert_eq!(
        snapshot.more_threads(&only).as_deref(),
        Some("3 more threads on Air are not shown")
    );
    snapshot.there[1].more = 1;
    assert_eq!(
        snapshot.more_threads(&only).as_deref(),
        Some("1 more thread on Air is not shown")
    );
    assert_eq!(snapshot.more_threads(&Reach::Here), None);
    for (contact, counts) in [(Contact::Asleep, true), (Contact::Old, false), (Contact::Ended, false)] {
        snapshot.there[1].contact = contact;
        assert_eq!(snapshot.more_threads(&only).is_some(), counts, "{contact:?}");
    }
}

#[test]
fn one_list_has_the_threads_of_all_computers_and_the_old_one_only_its_own() {
    let store = store();
    assert_eq!(shown(&store, &Reach::Here), ["Working: a", "Quiet: b"]);
    let all = ["Needs you: far/air/x", "Working: a", "Quiet: b far/air/y"];
    assert_eq!(shown(&store, &Reach::All), all);
    let only = |id: &str| Reach::Only { computer: id.into() };
    assert_eq!(
        shown(&store, &only("air")),
        ["Needs you: far/air/x", "Quiet: far/air/y"]
    );
    assert_eq!(shown(&store, &only(HERE)), shown(&store, &Reach::Here));
    assert_eq!(shown(&store, &only("gone")), [""; 0]);
    let need = |reach| store.board(reach, "", None, ListOrder::State).need.count;
    assert_eq!((need(&Reach::Here), need(&Reach::All)), (0, 1));
    let found = store.lists(&Reach::All, "Y", None, ListOrder::State).sections;
    assert_eq!(found.open[0].id, "far/air/y");
}

#[test]
fn a_thread_is_in_the_list_once_also_when_it_moved_or_works_for_one_here() {
    let mut store = store();
    store.snapshot.threads[0].helpers = vec![Helper {
        computer: "air".into(),
        thread: Some("x".into()),
        ..Helper::default()
    }];
    store.snapshot.threads[1].moved = Some(Moved {
        name: "Air".into(),
        place: "far/air/y".into(),
    });
    assert_eq!(
        shown(&store, &Reach::All),
        ["Working: a", "Quiet: far/air/y", "Settled: b"]
    );
    assert_eq!(shown(&store, &Reach::Here), ["Working: a", "Quiet: b"]);
    store.snapshot.threads[0].archived = true;
    assert!(shown(&store, &Reach::All)[0].ends_with("far/air/x"));
}

#[test]
fn a_computer_that_sleeps_leaves_its_rows_and_says_since_when() {
    let mut store = store();
    let asleep = There {
        contact: Contact::Asleep,
        ..air(Vec::new())
    };
    let before = store.list_turn();
    hears(&mut store, asleep, &["far/air/y"]);
    assert!(store.list_turn() > before);
    let rows = &store.snapshot.there[0].threads;
    let place = rows[0].elsewhere.as_ref().unwrap();
    assert_eq!((rows.len(), place.asleep, place.name.as_str()), (1, Some(40), "Air"));
    hears(&mut store, air(vec![far("z", Status::Idle)]), &[]);
    let rows = &store.snapshot.there[0].threads;
    assert!(rows.iter().all(|t| t.elsewhere.as_ref().unwrap().asleep.is_none()) && rows.len() == 2);
}

#[test]
fn the_line_names_each_computer_with_its_state_and_is_empty_with_one() {
    let mut store = store();
    let line = store.computers();
    let spots = |line: &Computers| -> Vec<(String, Light, u32, u32)> {
        let spot = |s: &Station| (s.name.clone(), s.light, s.works, s.needs);
        line.all.iter().map(spot).collect()
    };
    let want = [
        ("Mini".to_owned(), Light::Good, 1, 0),
        ("Air".to_owned(), Light::Good, 0, 1),
    ];
    assert_eq!(spots(&line), want);
    assert_eq!(
        (line.short.as_str(), line.spoken.as_str()),
        ("2 of 2 online", "Mini: online. Air: online")
    );
    store.snapshot.warnings = vec![Warning {
        text: "Mini is almost full".into(),
        place: OWN.into(),
        ..Warning::default()
    }];
    store.snapshot.there[0].contact = Contact::Asleep;
    let line = store.computers();
    assert_eq!((line.all[0].light, line.all[1].light), (Light::Trouble, Light::Off));
    assert_eq!((line.all[1].since, line.short.as_str()), (Some(40), "1 of 2 online"));
    assert_eq!(line.spoken, "Mini: Mini is almost full. Air: asleep");
    for (contact, light) in [(Contact::Old, Light::Trouble), (Contact::Ended, Light::Trouble)] {
        store.snapshot.there[0].contact = contact;
        assert_eq!(store.computers().all[1].light, light);
        assert_eq!(store.computers().short, "1 of 2 online");
    }
    store.snapshot.there.clear();
    assert_eq!(store.computers(), Computers::default());
}

#[test]
fn a_project_is_one_entry_and_names_the_computers_that_have_it() {
    let mut store = store();
    store.snapshot.fleet = Fleet {
        computers: vec![named("air", "Air")],
        spread: false,
    };
    let names = |id: &str| -> Vec<String> { store.snapshot.places(id).into_iter().map(|c| c.name).collect() };
    assert_eq!(
        (names("p"), names("far/air/q")),
        (vec!["Mini".into(), "Air".into()], vec!["Air".into()])
    );
    let mut there = far("z", Status::Idle);
    there.project = Some("far/air/q".into());
    hears(&mut store, air(vec![there]), &["far/air/x"]);
    let parts = ids(&store.lists(&Reach::All, "", None, ListOrder::Project));
    assert_eq!(parts, ["App: far/air/y b a", "Site: far/air/z"]);
    let every = |reach: &Reach| -> Vec<String> {
        let all = store.snapshot.projects_of(reach);
        all.into_iter().map(|p| p.name).collect()
    };
    assert_eq!(
        (every(&Reach::Here), every(&Reach::All)),
        (vec!["App".into()], vec!["App".into(), "Site".into()])
    );
    store.snapshot.there[0].contact = Contact::Asleep;
    assert_eq!(store.snapshot.places("far/air/q"), []);
}

#[test]
fn an_older_service_tells_of_no_computers() {
    let json = serde_json::to_value(Snapshot::default()).unwrap();
    let mut old = json.as_object().unwrap().clone();
    old.remove("there");
    let read: Snapshot = serde_json::from_value(old.into()).unwrap();
    assert_eq!(read.there, []);
}

#[test]
fn a_row_elsewhere_settles_there_once_its_agent_is_done() {
    let mut thread = far("x", Status::Idle);
    let place = |t: &mut Thread, may, asleep| {
        let at = t.elsewhere.as_mut().unwrap();
        (at.may, at.asleep) = (may, asleep);
    };
    place(&mut thread, true, None);
    let settle = thread.settles_there().unwrap();
    let args: Vec<(&str, &str)> = settle.args.iter().map(|a| (a.key.as_str(), a.value.as_str())).collect();
    assert_eq!(settle.act, "far.settle");
    assert_eq!(args, [("computer", "air"), ("thread", "x"), ("stay", "true")]);
    assert!(!thread.can_be_put_away() && Thread::default().settles_there().is_none());
    thread.status = Status::Working;
    assert_eq!(thread.settles_there(), None);
    thread.status = Status::Failed;
    place(&mut thread, true, Some(9));
    assert_eq!(thread.settles_there(), None);
    place(&mut thread, false, None);
    assert_eq!(thread.settles_there(), None);
    place(&mut thread, true, None);
    thread.elsewhere.as_mut().unwrap().stays = true;
    assert_eq!(thread.settles_there(), None, "the control thread there");
}

#[test]
fn what_the_store_says_of_these_computers_is_the_same_alone_and_on_the_board() {
    let store = store();
    let air = Reach::Only { computer: "air".into() };
    for (reach, count) in [(Reach::Here, 2), (Reach::All, 4), (air, 2)] {
        let board = store.board(&reach, "", None, ListOrder::State);
        assert_eq!(store.raised(&reach).len(), count);
        assert_eq!(store.raised(&Reach::Here), board.raised);
        assert_eq!(store.need_you(&reach), board.need);
        assert_eq!(store.sections(&reach, "", None), board.lists.sections);
        assert_eq!(store.parts(&reach, "", None, ListOrder::State), board.lists.parts);
        assert_eq!(store.computers(), board.computers);
    }
    assert_eq!(store.computers().all.len(), 2);
}

#[test]
fn a_computer_says_what_goes_on_there_and_asleep_only_since_when() {
    let of = |light, words: &str, (works, needs), since| {
        let station = Station {
            light,
            words: words.into(),
            works,
            needs,
            ..Station::default()
        };
        station.about(since)
    };
    assert_eq!(of(Light::Good, "online", (0, 0), None), "online");
    assert_eq!(of(Light::Good, "online", (6, 1), None), "1 needs you · 6 at work");
    assert_eq!(of(Light::Good, "online", (0, 3), None), "3 need you");
    assert_eq!(of(Light::Off, "asleep", (1, 1), Some("3m")), "asleep 3m");
    let old = of(Light::Trouble, "has to be linked again", (1, 0), None);
    assert_eq!(old, "has to be linked again · 1 at work");
}

#[test]
fn one_light_for_all_shows_the_worst() {
    let of = |all: &[Light]| Light::worst(all.iter().copied());
    assert_eq!(of(&[Light::Good, Light::Good]), Light::Good);
    assert_eq!(of(&[Light::Good, Light::Off]), Light::Off);
    assert_eq!(of(&[Light::Off, Light::Trouble]), Light::Trouble);
}
