use serde_json::json;
use shed_client::proto::{ErrorCode, Method};
use shed_ui_core::{Access, Change, Cloud, Stage, Status, ThreadCall};

use crate::answers::ends;
use crate::control::control;
use crate::late::{fate, is, steer_id, steers};
use crate::laters::{ask, away, busy, change, kinds, made, of, restarts, with_full_access};
use crate::over::{begins, queued, says};
use crate::own::Agent;
use crate::queue::{cancelled, send};
use crate::rig::{Rig, kept, serve, takes_all, until};
use crate::schedules::{FAR, once};

const WAITS: &str = "So messages wait here";
const SENDS: &str = "sends that one anyway, with full access";

fn cloudy() -> (Rig, String) {
    let (rig, id) = busy();
    let up = Cloud {
        stage: Stage::Runs,
        ..Cloud::default()
    };
    rig.hub
        .edit(&id, |r| (r.thread.cloud, r.thread.access) = (Some(up), Access::Full))
        .unwrap();
    rig.shed.answer(Method::Send, json!({}));
    (rig, id)
}

fn refused() -> (Rig, String) {
    let (rig, id) = cloudy();
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    away(&rig, Method::Set, ErrorCode::InvalidParams);
    assert_eq!(kinds(&change(&rig, &id, ask())), ["access"]);
    (rig, id)
}

fn hurry(rig: &Rig, id: &str, index: u32) {
    rig.call(ThreadCall::Hurry {
        thread: id.into(),
        index,
        key: None,
    });
}

fn told(rig: &Rig, id: &str, count: usize) -> String {
    until("the prompt", || {
        let told = rig.told(id);
        (told.len() == count).then(|| told[count - 1].clone())
    })
}

fn takes(rig: &Rig, id: &str, count: usize, text: &str) {
    assert!(told(rig, id, count).contains(text), "{:?}", rig.told(id));
    begins(rig, id, text);
    is(rig, id, Status::Working);
    ends(rig, id);
}

#[test]
fn nothing_goes_to_a_cloud_agent_that_keeps_more_access_than_the_person_chose() {
    let (rig, id) = refused();
    assert_eq!((says(&rig, &id, WAITS), says(&rig, &id, SENDS)), (1, 1));
    send(&rig, &id, "And the footer?", false);
    send(&rig, &id, "And the header?", true);
    rig.hub.send_itself(&id, "Look at the clock").unwrap();
    rig.call(ThreadCall::Resume { thread: id.clone() });
    for _ in 0..3 {
        rig.hub.mind_kept();
        rig.hub.send_left();
        rig.hub.send_due(&id).unwrap();
    }
    let thread = of(&rig, &id);
    assert_eq!((thread.status, thread.access), (Status::Idle, Access::Full));
    assert!(thread.kept[0].line().contains("so messages wait"), "{:?}", thread.kept);
    assert!(thread.unsent.is_some(), "it does not need the person");
    assert_eq!(rig.told(&id).len(), 1);
    assert_eq!((says(&rig, &id, WAITS), says(&rig, &id, "was not done")), (1, 0));
    let all = ["And the footer?", "And the header?", "Look at the clock"];
    assert_eq!(queued(&rig, &id), all);
    restarts(&rig);
    until("the change", || {
        rig.hub.mind_kept();
        of(&rig, &id).kept.is_empty().then_some(())
    });
    for (at, text) in all.into_iter().enumerate() {
        takes(&rig, &id, at + 2, text);
    }
    is(&rig, &id, Status::Idle);
    let thread = of(&rig, &id);
    assert_eq!((thread.access, thread.unsent), (Access::Ask, None));
    assert_eq!(rig.starts(&id).len(), 1, "the machine stays");
}

#[test]
fn send_now_lets_one_message_go_with_full_access_and_no_other() {
    let (rig, id) = refused();
    for text in ["And the footer?", "And the header?", "And the menu?"] {
        send(&rig, &id, text, false);
    }
    hurry(&rig, &id, 1);
    assert!(told(&rig, &id, 2).contains("header"));
    begins(&rig, &id, "And the header?");
    is(&rig, &id, Status::Working);
    steers(&rig, &id);
    send(&rig, &id, "Use the new form", true);
    assert_eq!(rig.told(&id).len(), 2, "it joined the turn");
    hurry(&rig, &id, 2);
    assert!(told(&rig, &id, 3).contains("Use the new form"));
    ends(&rig, &id);
    rig.hub.mind_kept();
    assert_eq!((rig.told(&id).len(), queued(&rig, &id).len()), (3, 2));
    assert!(!cancelled(&rig));
    assert_eq!((of(&rig, &id).access, says(&rig, &id, WAITS)), (Access::Full, 1));
}

#[test]
fn a_running_turn_goes_on_and_takes_nothing_more_until_the_person_sends_it() {
    let (rig, id) = cloudy();
    steers(&rig, &id);
    away(&rig, Method::Set, ErrorCode::Internal);
    assert_eq!(kinds(&change(&rig, &id, ask())), ["access"]);
    assert!(of(&rig, &id).status.busy());
    assert_eq!(
        says(&rig, &id, WAITS),
        1,
        "the turn has full access and nothing says so"
    );
    send(&rig, &id, "Use the new form", true);
    assert_eq!((rig.told(&id).len(), says(&rig, &id, WAITS)), (1, 1));
    assert_eq!(queued(&rig, &id), ["Use the new form"]);
    once(&rig, &[("to", "one"), ("thread", &id), ("joins", "true")]);
    rig.hub.run_due(FAR);
    until("the task", || (queued(&rig, &id).len() == 2).then_some(()));
    let lead = control(&rig);
    with_full_access(&rig, &lead);
    let urgent = json!({"thread": id, "text": "Hold on", "urgent": true});
    let (fine, said) = Agent::of(&rig, &lead).call("thread_send", &urgent);
    assert!(fine && said.contains("It waits there"), "{said}");
    assert_eq!((rig.told(&id).len(), queued(&rig, &id).len()), (1, 3));
    hurry(&rig, &id, 0);
    assert!(told(&rig, &id, 2).contains("Use the new form"));
    assert_eq!(queued(&rig, &id).len(), 2);
    let steer = steer_id(&rig, "Use the new form");
    fate(&rig, &id, &steer, "joined");
    rig.call(ThreadCall::Stop { thread: id.clone() });
    until("the stop", || cancelled(&rig).then_some(()));
}

#[test]
fn a_second_message_that_the_person_sends_anyway_takes_nothing_from_the_first() {
    let (rig, id) = refused();
    for text in ["And the footer?", "And the header?", "And the menu?"] {
        send(&rig, &id, text, false);
    }
    let keys = rig.hub.world().live(&id).unwrap().record.keys();
    let anyway = || rig.hub.world().live(&id).unwrap().anyway.clone();
    rig.shed.hold(Method::Send, None);
    hurry(&rig, &id, 0);
    is(&rig, &id, Status::Starting);
    std::thread::scope(|scope| {
        let second = scope.spawn(|| hurry(&rig, &id, 0));
        until("the second tap", || anyway().contains(&keys[1]).then_some(()));
        assert!(anyway().contains(&keys[0]) && !anyway().contains(&keys[2]));
        rig.shed.release(Method::Send, None);
        second.join().unwrap();
    });
}

pub fn with_a_file(rig: &Rig, id: &str, text: &str) {
    let file = rig.hub.keep_upload("notes.txt", b"x").unwrap();
    let call = ThreadCall::Send {
        thread: id.into(),
        text: text.into(),
        files: vec![file],
        now: true,
    };
    rig.call(call);
}

pub fn attaches(rig: &Rig) {
    until("the file", || {
        let seen = rig.shed.seen();
        seen.iter().any(|(m, _)| *m == Method::Upload).then_some(())
    });
}

fn joining(rig: &Rig, id: &str) -> usize {
    rig.hub.world().live(id).unwrap().record.joining.len()
}

#[test]
fn less_access_that_is_chosen_while_a_message_joins_the_turn_keeps_it_out() {
    let (rig, id) = cloudy();
    steers(&rig, &id);
    away(&rig, Method::Set, ErrorCode::Internal);
    rig.shed.answer(Method::Upload, json!({"handle": "h", "size": 1}));
    rig.shed.hold(Method::Upload, None);
    std::thread::scope(|scope| {
        let sends = scope.spawn(|| with_a_file(&rig, &id, "Paint it"));
        attaches(&rig);
        assert_eq!(joining(&rig, &id), 1);
        change(&rig, &id, ask());
        rig.shed.release(Method::Upload, None);
        sends.join().unwrap();
    });
    assert_eq!(
        (queued(&rig, &id), joining(&rig, &id)),
        (vec!["Paint it".to_owned()], 0)
    );
    assert_eq!(rig.told(&id).len(), 1);
}

#[test]
fn less_access_that_is_chosen_while_a_message_with_a_file_starts_a_turn_keeps_it_out() {
    let (rig, id) = cloudy();
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    away(&rig, Method::Set, ErrorCode::Internal);
    rig.shed.answer(Method::Upload, json!({"handle": "h", "size": 1}));
    rig.shed.hold(Method::State, None);
    let states = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::State).count();
    std::thread::scope(|scope| {
        let sends = scope.spawn(|| with_a_file(&rig, &id, "Paint it"));
        until("the word that it works", || (states() == 1).then_some(()));
        change(&rig, &id, ask());
        rig.shed.release(Method::State, None);
        sends.join().unwrap();
    });
    until("the message", || {
        (queued(&rig, &id) == ["Paint it"] && states() == 2).then_some(())
    });
    assert_eq!(rig.told(&id).len(), 1);
}

#[test]
fn a_message_that_the_person_sends_anyway_joins_although_they_send_another_one_meanwhile() {
    let (rig, id) = cloudy();
    steers(&rig, &id);
    away(&rig, Method::Set, ErrorCode::Internal);
    change(&rig, &id, ask());
    with_a_file(&rig, &id, "Paint it");
    send(&rig, &id, "And the menu?", false);
    rig.shed.answer(Method::Upload, json!({"handle": "h", "size": 1}));
    rig.shed.hold(Method::Upload, None);
    std::thread::scope(|scope| {
        let first = scope.spawn(|| hurry(&rig, &id, 0));
        attaches(&rig);
        assert_eq!(queued(&rig, &id), ["And the menu?"]);
        hurry(&rig, &id, 0);
        rig.shed.release(Method::Upload, None);
        first.join().unwrap();
    });
    assert!(told(&rig, &id, 2).contains("Paint it"));
    assert_eq!(queued(&rig, &id), ["And the menu?"]);
}

#[test]
fn an_archive_that_was_chosen_too_does_not_wait_for_less_access() {
    let (rig, id) = cloudy();
    away(&rig, Method::Set, ErrorCode::InvalidParams);
    change(&rig, &id, ask());
    change(&rig, &id, Change::Archive);
    ends(&rig, &id);
    until("the archive", || of(&rig, &id).archived.then_some(()));
}

#[test]
fn a_settled_thread_stays_put_away_when_less_access_is_set() {
    let (rig, id) = refused();
    send(&rig, &id, "And the footer?", false);
    rig.hub.edit(&id, |r| r.thread.settled = true).unwrap();
    takes_all(&rig.shed);
    until("the change", || {
        rig.hub.mind_kept();
        of(&rig, &id).kept.is_empty().then_some(())
    });
    for _ in 0..3 {
        rig.hub.mind_kept();
        rig.hub.send_left();
    }
    assert!(of(&rig, &id).settled && rig.told(&id).len() == 1);
    rig.hub.edit(&id, |r| r.thread.settled = false).unwrap();
    rig.hub.send_left();
    assert!(told(&rig, &id, 2).contains("footer"));
}

#[test]
fn a_person_who_goes_back_to_full_access_lets_everything_go() {
    for back in [false, true] {
        let (rig, id) = refused();
        send(&rig, &id, "And the footer?", false);
        assert_eq!(rig.told(&id).len(), 1);
        takes_all(&rig.shed);
        if back {
            rig.call(ThreadCall::TakeBack {
                thread: id.clone(),
                kind: "access".into(),
            });
        } else {
            change(&rig, &id, Change::Access { access: Access::Full });
        }
        assert!(told(&rig, &id, 2).contains("footer"));
        assert_eq!(made(&rig, &id).access, Access::Full);
    }
}

#[test]
fn a_message_that_waits_for_less_access_still_waits_after_a_restart_of_the_service() {
    let (rig, id) = refused();
    send(&rig, &id, "And the footer?", false);
    let data = kept(&rig);
    let (hub, ..) = serve(&rig.shed, &data);
    for _ in 0..3 {
        hub.mind_kept();
        hub.send_left();
    }
    let record = hub.world().live(&id).unwrap().record.clone();
    assert_eq!(
        (record.queued(), rig.told(&id).len()),
        (vec!["And the footer?".to_owned()], 1)
    );
    assert!(record.thread.kept[0].refused);
}

#[test]
fn less_access_that_is_set_at_rest_is_kept_when_the_cloud_agent_refuses_it() {
    let (rig, id) = cloudy();
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    away(&rig, Method::Set, ErrorCode::InvalidParams);
    rig.call(ThreadCall::SetAccess {
        thread: id.clone(),
        access: Access::Ask,
    });
    assert_eq!((kinds(&of(&rig, &id)), says(&rig, &id, WAITS)), (vec!["access"], 1));
    restarts(&rig);
    send(&rig, &id, "And the footer?", false);
    assert!(told(&rig, &id, 2).contains("footer"));
    assert_eq!(made(&rig, &id).access, Access::Ask);
}
