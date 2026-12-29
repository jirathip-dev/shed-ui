use std::sync::atomic::Ordering;

use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::call::StartThread;
use shed_ui_core::{Stand, Status, ThreadCall, Tone, Warning};
use shed_ui_forge::fit::Unfit;
use shed_ui_service::{Hub, Reading, now};

use crate::astray::Road;
use crate::computers::{link, link_at};
use crate::helpers::pair;
use crate::rig::{Rig, kept, opened, rig, rows, until};

const GB: u64 = 1_000_000_000;

fn has(hub: &Hub, disk: u64) {
    hub.feel(Reading {
        disk: Some(disk),
        ..Reading::default()
    });
}

fn all(hub: &Hub) -> Vec<Warning> {
    hub.snapshot().warnings
}

fn says(hub: &Hub) -> Vec<(String, String, String)> {
    all(hub).into_iter().map(|w| (w.text, w.about, w.place)).collect()
}

fn asks(hub: &Hub, far: &str, times: usize) {
    (0..times).for_each(|_| assert!(hub.ask_how(far) > now()));
}

#[test]
fn an_almost_full_disk_warns_once_until_there_is_room_again() {
    let rig = rig();
    rig.shed.answer(Method::MachineLs, json!([]));
    let name = rig.hub.config.called();
    has(&rig.hub, 5 * GB);
    assert_eq!(all(&rig.hub), []);
    has(&rig.hub, 4 * GB);
    let want = |left: &str| {
        (
            format!("{name} is almost full"),
            format!("{left} left on its disk"),
            "machine/".into(),
        )
    };
    assert_eq!(says(&rig.hub), [want("4.0 GB")]);
    let first = all(&rig.hub)[0].id.clone();
    has(&rig.hub, 3 * GB);
    assert_eq!((says(&rig.hub), &all(&rig.hub)[0].id), (vec![want("3.0 GB")], &first));
    until("the app", || {
        let store = rig.session.store();
        (store.snapshot.warnings == all(&rig.hub)).then_some(())
    });
    let page = rig.page("machines");
    let here = rows(&page)[0];
    assert_eq!(
        (here.about.as_str(), here.tone),
        ("This computer · 3.0 GB left on its disk", Tone::Warn)
    );
    assert!(here.tags.iter().any(|t| t.text == "Disk is low"));
    let page = rig.page("machine/");
    assert_eq!(rows(&page)[0].place.as_deref(), Some("storage"));

    let again = opened(&rig.shed, &kept(&rig), 1).unwrap();
    has(&again, 5 * GB);
    assert_eq!(all(&again)[0].id, first, "it lasts");
    again.feel(Reading::default());
    assert_eq!(all(&again).len(), 1, "nobody could read the disk");
    has(&again, 6 * GB);
    assert_eq!(all(&again), []);
    has(&again, 4 * GB);
    assert_ne!(all(&again)[0].id, first);
}

#[test]
fn work_and_memory_warn_nobody_and_a_git_that_does_not_work_does() {
    let rig = rig();
    rig.hub.feel(Reading {
        load: Some(90.),
        lately: Some(90.),
        memory: Some(1.),
        pressed: true,
        disk: Some(900 * GB),
        ..Reading::default()
    });
    assert_eq!(all(&rig.hub), []);
    rig.hub.feel(Reading {
        git: Some(Unfit {
            why: "Git cannot be started".into(),
            said: "no tools at /some/folder".into(),
        }),
        ..Reading::default()
    });
    let want = ("Git does not work here", "Git cannot be started", "source");
    assert_eq!(says(&rig.hub), [(want.0.into(), want.1.into(), want.2.into())]);
    rig.hub.feel(Reading::default());
    assert_eq!(all(&rig.hub), []);
}

#[test]
fn a_linked_computer_tells_that_its_disk_is_almost_full_and_an_older_one_does_not() {
    let (here, there) = (rig(), rig());
    let (road, url) = Road::to(&there);
    let far = link_at(&here, &there, &url, "read");
    has(&there.hub, 4 * GB);
    road.old.store(true, Ordering::SeqCst);
    asks(&here.hub, &far, 1);
    assert_eq!(all(&here.hub), []);
    road.old.store(false, Ordering::SeqCst);
    asks(&here.hub, &far, 1);
    let name = there.hub.config.called();
    let place = format!("computer/{far}");
    let want = (
        format!("{name} is almost full"),
        "4.0 GB left on its disk".into(),
        place.clone(),
    );
    assert_eq!(says(&here.hub), [want]);
    let page = here.page(&place);
    assert_eq!(rows(&page)[0].title, format!("{name} is almost full"));
    here.shed.answer(Method::MachineLs, json!([]));
    let page = here.page("machines");
    let row = rows(&page)
        .into_iter()
        .find(|r| r.place.as_ref() == Some(&place))
        .unwrap();
    assert!(row.tags.iter().any(|t| t.text == "Disk is low") && row.tone == Tone::Warn);

    road.shut.store(true, Ordering::SeqCst);
    asks(&here.hub, &far, 4);
    assert_eq!(
        all(&here.hub).len(),
        1,
        "nothing of ours runs there, and its disk is as full as before"
    );
    here.act("computer.forget", &[("id", &far)]).unwrap();
    assert_eq!(all(&here.hub), []);
}

#[test]
fn a_computer_that_falls_silent_warns_only_while_an_agent_of_ours_works_there() {
    let pair = pair();
    let hub = &pair.here.hub;
    let silent = |on| pair.road.shut.store(on, Ordering::SeqCst);
    silent(true);
    asks(hub, &pair.far, 5);
    assert_eq!(all(hub), [], "it may just sleep");
    silent(false);
    asks(hub, &pair.far, 1);

    let thread = pair.hands_over();
    pair.begins(&thread);
    assert_eq!(pair.look(), Stand::Working);
    silent(true);
    asks(hub, &pair.far, 2);
    assert_eq!(all(hub), [], "it may just start again");
    asks(hub, &pair.far, 1);
    let want = (
        format!("{} cannot be reached", pair.there.hub.config.called()),
        "“Slow tests” was running there".to_owned(),
        format!("computer/{}", pair.far),
    );
    assert_eq!(says(hub), [want]);
    let first = all(hub)[0].id.clone();
    asks(hub, &pair.far, 3);
    assert_eq!((all(hub).len(), &all(hub)[0].id), (1, &first));
    silent(false);
    asks(hub, &pair.far, 1);
    assert_eq!(all(hub), []);
    silent(true);
    asks(hub, &pair.far, 3);
    assert_ne!(all(hub)[0].id, first);
    silent(false);
    pair.ends(&thread);
    assert_eq!(pair.look(), Stand::Done);
    assert_eq!(hub.world().troubles.ours[&pair.far].len(), 1, "it was not asked since");
    silent(true);
    asks(hub, &pair.far, 4);
    assert_eq!(all(hub), [], "its work was done");
}

fn started(here: &Rig, far: &str) {
    let given = [
        ("computer", far),
        ("text", "Look around"),
        ("project", ""),
        ("worktree", ""),
    ];
    here.act("far.start", &given).unwrap();
}

#[test]
fn a_thread_that_the_person_started_there_counts_and_is_known_after_a_restart() {
    let (here, there) = (rig(), rig());
    let (road, url) = Road::to(&there);
    let far = link_at(&here, &there, &url, "ask");
    started(&here, &far);
    until("the start", || {
        there.prompts().iter().any(|p| p.contains("Look around")).then_some(())
    });
    asks(&here.hub, &far, 1);
    road.shut.store(true, Ordering::SeqCst);
    let again = opened(&here.shed, &kept(&here), 1).unwrap();
    asks(&again, &far, 3);
    assert_eq!(says(&again)[0].1, "“Look around” was running there");
}

#[test]
fn a_computer_hears_only_of_the_work_that_was_started_from_there() {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "ask");
    let own = there.start(&there.project(false), false).id;
    asks(&here.hub, &far, 1);
    assert!(here.hub.world().troubles.ours.is_empty());
    started(&here, &far);
    asks(&here.hub, &far, 1);
    let ours = here.hub.world().troubles.ours[&far].clone();
    assert!(ours.len() == 1 && !ours.contains_key(&own), "{ours:?}");
}

#[test]
fn a_restart_does_not_forget_how_often_a_computer_was_silent_already() {
    let (here, there) = (rig(), rig());
    let (road, url) = Road::to(&there);
    let far = link_at(&here, &there, &url, "ask");
    started(&here, &far);
    asks(&here.hub, &far, 1);
    road.shut.store(true, Ordering::SeqCst);
    asks(&here.hub, &far, 2);
    let again = opened(&here.shed, &kept(&here), 1).unwrap();
    assert_eq!(all(&again), []);
    asks(&again, &far, 1);
    assert_eq!(all(&again).len(), 1);
    road.shut.store(false, Ordering::SeqCst);
    asks(&again, &far, 1);
    assert!(all(&again).is_empty() && again.world().troubles.silent.is_empty());
}

#[test]
fn work_started_there_counts_at_once_and_on_an_older_computer_until_it_ends() {
    for old in [false, true] {
        let (here, there) = (rig(), rig());
        let (road, url) = Road::to(&there);
        let far = link_at(&here, &there, &url, "ask");
        road.old.store(old, Ordering::SeqCst);
        started(&here, &far);
        let silent = |on| road.shut.store(on, Ordering::SeqCst);
        silent(true);
        asks(&here.hub, &far, 3);
        assert_eq!(says(&here.hub)[0].1, "“Look around” was running there", "{old}");
        silent(false);
        asks(&here.hub, &far, 1);
        assert_eq!(all(&here.hub), []);
        assert_eq!(here.hub.world().troubles.ours[&far].len(), 1, "{old}");
        let id = there.hub.snapshot().threads[0].id.clone();
        there.finish(&id, "Look around", "Done");
        asks(&here.hub, &far, 1);
        silent(true);
        asks(&here.hub, &far, 3);
        assert_eq!(all(&here.hub), [], "{old}");
    }
}

fn does(here: &Rig, act: &str, far: &str, thread: &str) {
    let given = [("computer", far), ("thread", thread), ("text", "And the hall")];
    here.act(act, &given).unwrap();
}

#[test]
fn an_answer_to_the_person_starts_the_count_anew_and_a_stop_ends_the_work() {
    for old in [false, true] {
        let (here, there) = (rig(), rig());
        let (road, url) = Road::to(&there);
        let far = link_at(&here, &there, &url, "ask");
        road.old.store(old, Ordering::SeqCst);
        let silent = |on| road.shut.store(on, Ordering::SeqCst);
        silent(true);
        asks(&here.hub, &far, 2);
        silent(false);
        started(&here, &far);
        silent(true);
        asks(&here.hub, &far, 2);
        assert_eq!(all(&here.hub), [], "{old}");
        silent(false);
        let id = there.hub.snapshot().threads[0].id.clone();
        there.finish(&id, "Look around", "Done");
        asks(&here.hub, &far, 1);
        assert!(here.hub.world().troubles.ours.is_empty(), "{old}");
        does(&here, "far.send", &far, &id);
        silent(true);
        asks(&here.hub, &far, 3);
        assert_eq!(says(&here.hub)[0].1, "“And the hall” was running there", "{old}");
        silent(false);
        does(&here, "far.stop", &far, &id);
        assert_eq!(all(&here.hub), [], "{old}");
        silent(true);
        asks(&here.hub, &far, 4);
        assert_eq!(all(&here.hub), [], "{old}");
    }
}

#[test]
fn a_thread_that_was_put_away_there_still_counts_while_its_agent_waits() {
    for old in [false, true] {
        let (here, there) = (rig(), rig());
        let (road, url) = Road::to(&there);
        let far = link_at(&here, &there, &url, "ask");
        road.old.store(old, Ordering::SeqCst);
        here.call(ThreadCall::Start(StartThread {
            text: "Look around\nin the attic".into(),
            agent: "claude-acp".into(),
            on: Some(far.clone()),
            ..StartThread::default()
        }));
        assert_eq!(here.hub.world().troubles.ours[&far].len(), 1, "{old}");
        let id = there.hub.snapshot().threads[0].id.clone();
        there.hub.edit(&id, |r| r.thread.status = Status::Approval).unwrap();
        does(&here, "far.settle", &far, &id);
        assert!(there.hub.world().thread(&id).unwrap().settled);
        asks(&here.hub, &far, 1);
        road.shut.store(true, Ordering::SeqCst);
        asks(&here.hub, &far, 3);
        assert_eq!(says(&here.hub)[0].1, "“Look around” was running there", "{old}");
    }
}

#[test]
fn an_answer_from_before_a_stop_does_not_bring_the_work_back() {
    let (here, there) = (rig(), rig());
    let (road, url) = Road::to(&there);
    let far = link_at(&here, &there, &url, "ask");
    started(&here, &far);
    let id = there.hub.snapshot().threads[0].id.clone();
    road.only_first.store(true, Ordering::SeqCst);
    road.answered.store(true, Ordering::SeqCst);
    road.waits.store(false, Ordering::SeqCst);
    let gate = road.gate.lock().unwrap();
    std::thread::scope(|scope| {
        let asked = scope.spawn(|| here.hub.ask_how(&far));
        until("the answer on its way", || {
            road.waits.load(Ordering::SeqCst).then_some(())
        });
        does(&here, "far.stop", &far, &id);
        started(&here, &far);
        assert_eq!(here.hub.world().troubles.ours[&far].len(), 1);
        road.shut.store(true, Ordering::SeqCst);
        asks(&here.hub, &far, 3);
        assert_eq!(all(&here.hub).len(), 1);
        drop(gate);
        assert_eq!(asked.join().unwrap(), 0, "it asks again at once");
    });
    assert_eq!(all(&here.hub).len(), 1, "an old answer ends no newer warning");
    assert!(!here.hub.world().troubles.ours[&far].contains_key(&id));
}
