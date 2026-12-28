use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::queue::{cancelled, send, working};
use crate::rig::{Rig, fake, kept, opened, rig, serve, texts, until};
use crate::turns::{idle, sent};
use serde_json::{Value, json};
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Reply, Status, ThreadCall};

const AFTER_THE_REPLAY: usize = 2;

pub fn steers(rig: &Rig, id: &str) {
    rig.shed.with(|w| {
        let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
        session.capabilities.steer = Some(true);
    });
}

pub fn steer_id(rig: &Rig, text: &str) -> String {
    let seen = rig.shed.seen();
    let own = |p: &Value| p["steer"] == json!(true) && p["text"].as_str().is_some_and(|t| t.contains(text));
    let sent = seen.iter().rfind(|(m, p)| *m == Method::Send && own(p));
    sent.unwrap().1["id"].as_str().unwrap().to_owned()
}

pub fn heard(rig: &Rig, id: &str) -> u64 {
    rig.hub.world().live(id).unwrap().heard
}

pub fn handed(rig: &Rig, id: &str, prompt: &str) {
    until("the handover", || {
        let out = rig.hub.world().live(id).unwrap().record.out.clone();
        let sent = rig.prompts().iter().any(|p| p.contains(prompt));
        (sent && out.is_none_or(|o| o.handed)).then_some(())
    });
}

pub fn end(rig: &Rig, id: &str) {
    rig.emit(id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
}

fn ends_late(after: bool) {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, "second", false);
    send(&rig, &id, "third", false);
    let launching = Arc::clone(&rig.hub.world().live(&id).unwrap().launching);
    let mut door = Some(launching.lock().unwrap());
    let turn = rig.hub.world().live(&id).unwrap().turn;
    rig.hub.bury(&id, turn).unwrap();
    if rig.hub.world().thread(&id).unwrap().status != Status::Starting {
        rig.call(ThreadCall::Resume { thread: id.clone() });
    }
    if after {
        door.take();
        until("the receipt", || {
            let out = rig.hub.world().live(&id).unwrap().record.out.clone();
            out.filter(|o| o.handed).map(drop)
        });
    }
    let before = heard(&rig, &id);
    end(&rig, &id);
    until("the late end", || (heard(&rig, &id) > before).then_some(()));
    drop(door);
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
    assert_eq!(rig.hub.world().live(&id).unwrap().record.queued(), ["third"]);
    assert_eq!(sent(&rig, "third"), 0);
    rig.turn(&id, "second", "Done");
    until("the third", || (sent(&rig, "third") == 1).then_some(()));
    rig.finish(&id, "third", "Done too");
    assert_eq!(rig.prompts().len(), 3);
}

#[test]
fn the_late_end_of_a_turn_takes_nothing_from_the_next_one() {
    ends_late(false);
}

#[test]
fn the_late_end_of_a_turn_does_not_end_one_whose_agent_has_its_prompt() {
    ends_late(true);
}

#[test]
fn a_second_try_after_a_restart_hears_everything_the_first_one_was_to_hear() {
    let rig = rig();
    let project = rig.project(false);
    let doubtful = rig.start(&project, false).id;
    until("the receipt", || {
        let out = rig.hub.world().live(&doubtful).unwrap().record.out.clone();
        out.filter(|o| o.handed).map(drop)
    });
    rig.hub
        .edit(&doubtful, |r| r.out.iter_mut().for_each(|o| o.handed = false))
        .unwrap();
    let gone = rig.start(&project, false).id;
    until("both prompts", || (rig.prompts().len() == 2).then_some(()));
    rig.emit(
        &gone,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    until("the turn", || {
        (rig.detail(&gone).thread.status == Status::Working).then_some(())
    });
    let data = kept(&rig);
    rig.finish(&doubtful, "Fix the login page", "Done here");
    rig.emit(&gone, json!({"event": "text", "text": "Done there"}));
    end(&rig, &gone);
    until("the end", || {
        (rig.detail(&gone).thread.status == Status::Idle).then_some(())
    });
    rig.shed.with(|w| w.exit(&format!("ui-{gone}"), 0)).unwrap();
    let looks = Arc::new(AtomicUsize::new(0));
    let asked = Arc::clone(&looks);
    let left = format!("ui-{doubtful}");
    rig.shed.handle(Method::Ls, move |w, _| {
        if asked.fetch_add(1, Ordering::SeqCst) == AFTER_THE_REPLAY {
            return Err(RpcError::new(ErrorCode::SpawnFailed, "shed is busy"));
        }
        Ok(json!([w.terminal(&left)?]))
    });
    let (hub, _url, session, _runtime) = serve(&rig.shed, &data);
    session
        .call(ThreadCall::Open {
            thread: doubtful.clone(),
        })
        .unwrap();
    let detail = || session.store().details[&doubtful].clone();
    until("the answer", || (detail().thread.status == Status::Idle).then_some(()));
    assert_eq!(texts(&detail()), ["Fix the login page", "Done here"]);
    assert_eq!(detail().queued, [""; 0]);
    hub.send_left();
    assert_eq!(rig.prompts().len(), 2);
    assert_eq!(looks.load(Ordering::SeqCst), AFTER_THE_REPLAY + 2);
}

#[test]
fn a_service_that_outlives_its_shed_finds_no_other_one() {
    let shed = fake();
    let dir = tempfile::tempdir().unwrap();
    let hub = opened(&shed, &dir.path().join("data"), 0).unwrap();
    assert!(hub.shed().hello().is_ok());
    let place = shed.socket().to_owned();
    drop(shed);
    let taken = place.parent().unwrap();
    let other = std::fs::create_dir(taken).and_then(|()| std::os::unix::net::UnixListener::bind(&place));
    let shut = || std::os::unix::net::UnixStream::connect(&hub.config.shed).is_err();
    until("the end of its own shed", || shut().then_some(()));
    if other.is_ok() {
        std::fs::remove_dir_all(taken).unwrap();
    }
}

pub fn late_message(rig: &Rig) -> (String, String) {
    let id = working(rig);
    steers(rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(rig, &id, "Use the new form", true);
    let steer = steer_id(rig, "Use the new form");
    send(rig, &id, "second", false);
    send(rig, &id, "third", false);
    let before = heard(rig, &id);
    end(rig, &id);
    until("the end", || (heard(rig, &id) > before).then_some(()));
    is(rig, &id, Status::Working);
    holds(rig, &id);
    (id, steer)
}

pub fn is(rig: &Rig, id: &str, status: Status) {
    until("the state", || {
        (rig.hub.world().thread(id).unwrap().status == status).then_some(())
    });
}

pub fn holds(rig: &Rig, id: &str) {
    assert!(!rig.hub.send_due(id).unwrap());
    assert_eq!(rig.hub.world().live(id).unwrap().record.queued(), ["second", "third"]);
    assert_eq!(sent(rig, "second"), 0);
}

pub fn fate(rig: &Rig, id: &str, steer: &str, outcome: &str) {
    let before = heard(rig, id);
    rig.emit(
        id,
        json!({"event": "steer", "prompt": "Use the new form", "id": steer, "outcome": outcome}),
    );
    until("the outcome", || (heard(rig, id) > before).then_some(()));
}

fn overtakes(rig: &Rig) -> String {
    let (id, steer) = late_message(rig);
    fate(rig, &id, &steer, "new_turn");
    holds(rig, &id);
    rig.emit(&id, json!({"event": "turn", "prompt": "Use the new form", "agent": []}));
    is(rig, &id, Status::Working);
    holds(rig, &id);
    id
}

pub fn once_each(rig: &Rig, id: &str) {
    until("the second", || (sent(rig, "second") == 1).then_some(()));
    rig.turn(id, "second", "Done");
    until("the third", || (sent(rig, "third") == 1).then_some(()));
    rig.finish(id, "third", "Done too");
    let said = texts(&rig.detail(id));
    for text in ["Use the new form", "second", "third"] {
        assert_eq!(
            (sent(rig, text), said.iter().filter(|t| *t == text).count()),
            (1, 1),
            "{said:?}"
        );
    }
}

#[test]
fn a_waiting_message_goes_out_after_the_turn_of_one_that_came_too_late() {
    let rig = rig();
    let id = overtakes(&rig);
    end(&rig, &id);
    once_each(&rig, &id);
}

#[test]
fn a_waiting_message_goes_out_when_the_one_before_it_joined_or_failed_late() {
    for outcome in ["joined", "failed"] {
        let rig = rig();
        let (id, steer) = late_message(&rig);
        fate(&rig, &id, &steer, outcome);
        once_each(&rig, &id);
    }
}

#[test]
fn a_waiting_message_that_is_refused_after_a_late_one_waits_again() {
    let rig = rig();
    let id = overtakes(&rig);
    let refused = || RpcError::new(ErrorCode::SpawnFailed, "the agent is gone");
    rig.shed.handle(Method::Send, move |_, _| Err(refused()));
    end(&rig, &id);
    is(&rig, &id, Status::Failed);
    let queued = || rig.hub.world().live(&id).unwrap().record.queued();
    assert_eq!(
        (queued(), sent(&rig, "second")),
        (vec!["second".into(), "third".into()], 1)
    );
    rig.shed.handle(Method::Send, |_, _| Ok(json!({})));
    rig.call(ThreadCall::Resume { thread: id.clone() });
    until("the second", || (sent(&rig, "second") == 2).then_some(()));
    rig.turn(&id, "second", "Done");
    until("the third", || (sent(&rig, "third") == 1).then_some(()));
}

#[test]
fn a_waiting_message_goes_out_when_the_agent_dies_in_the_turn_of_a_late_one() {
    for code in [Some(0), None] {
        let rig = rig();
        let id = overtakes(&rig);
        match code {
            Some(code) => drop(rig.shed.with(|w| w.exit(&format!("ui-{id}"), code)).unwrap()),
            None => rig.emit(&id, json!({"event": "killed"})),
        }
        once_each(&rig, &id);
    }
}

#[test]
fn a_late_message_that_meets_the_usage_limit_shows_it() {
    let rig = rig();
    let id = overtakes(&rig);
    rig.emit(
        &id,
        json!({"event": "reply", "text": "You hit your limit", "stop_reason": "rate_limited"}),
    );
    until("the limit", || rig.detail(&id).thread.limit.map(drop));
    holds(&rig, &id);
    rig.call(ThreadCall::Resume { thread: id.clone() });
    once_each(&rig, &id);
}

#[test]
fn a_message_for_an_agent_that_does_not_tell_what_becomes_of_it_waits_for_the_next_turn() {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, "Use the new form", true);
    until("the queue", || (rig.detail(&id).queued.len() == 1).then_some(()));
    assert_eq!(rig.prompts().len(), 1);
    end(&rig, &id);
    until("the message", || (sent(&rig, "Use the new form") == 1).then_some(()));
    rig.finish(&id, "Use the new form", "It is new");
}

fn parts(rig: &Rig, id: &str, text: &str) {
    end(rig, id);
    let steer = steer_id(rig, text);
    let before = heard(rig, id);
    rig.emit(
        id,
        json!({"event": "steer", "prompt": text, "id": steer, "outcome": "new_turn"}),
    );
    until("the outcome", || (heard(rig, id) > before).then_some(()));
}

#[test]
fn a_message_that_died_with_its_agent_takes_no_later_turn() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, "Use the new form", true);
    parts(&rig, &id, "Use the new form");
    let status = |status| until("the state", || (rig.detail(&id).thread.status == status).then_some(()));
    rig.shed.with(|w| w.exit(&format!("ui-{id}"), 1)).unwrap();
    status(Status::Idle);
    assert_eq!(rig.detail(&id).queued, ["Use the new form"]);
    send(&rig, &id, "second", false);
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
    rig.emit(&id, json!({"event": "turn", "prompt": "second", "agent": []}));
    status(Status::Working);
    assert_eq!(rig.hub.world().live(&id).unwrap().record.out, None);
}

#[test]
fn a_waiting_message_goes_out_when_the_one_before_it_died_with_its_agent() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, "second", false);
    rig.shed.hold(Method::Send, None);
    std::thread::scope(|scope| {
        scope.spawn(|| send(&rig, &id, "Use the new form", true));
        until("the message", || (sent(&rig, "Use the new form") == 1).then_some(()));
        parts(&rig, &id, "Use the new form");
        assert_eq!(sent(&rig, "second"), 0);
        rig.shed.with(|w| w.exit(&format!("ui-{id}"), 1)).unwrap();
        until("the start", || {
            (rig.hub.world().thread(&id).unwrap().status == Status::Starting).then_some(())
        });
        rig.shed.release(Method::Send, None);
    });
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
}

fn refused_after(news: &dyn Fn(&str) -> Vec<Value>) {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, "Use the new form", true);
    let first = steer_id(&rig, "Use the new form");
    let file = rig.hub.keep_upload("notes.txt", b"Look here").unwrap();
    rig.call(ThreadCall::Send {
        thread: id.clone(),
        text: "And the hall".into(),
        files: vec![file.clone()],
        now: false,
    });
    rig.shed.hold(Method::Upload, None);
    std::thread::scope(|scope| {
        let hurry = ThreadCall::Hurry {
            thread: id.clone(),
            index: 0,
            key: None,
        };
        let hurried = scope.spawn(|| rig.hub.call(hurry, "local"));
        until("the upload", || {
            let world = rig.hub.world();
            let mut open = world.threads[&id].record.joining.iter();
            open.any(|j| !j.handed).then_some(())
        });
        let before = heard(&rig, &id);
        let last = news(&first).into_iter().map(|one| rig.emit(&id, one)).count();
        let all = before + u64::try_from(last).unwrap();
        until("the first", || (heard(&rig, &id) >= all).then_some(()));
        rig.shed.fail(
            Method::Upload,
            RpcError::new(ErrorCode::SpawnFailed, "the agent is gone"),
        );
        rig.shed.release(Method::Upload, None);
        assert!(hurried.join().unwrap().is_err());
    });
    until("the queue", || {
        (rig.detail(&id).queued == ["And the hall"]).then_some(())
    });
    until("the timeline", || {
        (texts(&rig.detail(&id)) == ["Fix the login page", "Looking", "Use the new form"]).then_some(())
    });
    let back = rig.call(ThreadCall::Unqueue {
        thread: id,
        index: 0,
        key: None,
    });
    let (text, files) = ("And the hall".into(), vec![file]);
    assert_eq!(back, Reply::Prompt { text, files });
}

#[test]
fn an_older_message_for_the_turn_does_not_settle_a_newer_one() {
    refused_after(&|first| {
        vec![json!({"event": "steer", "prompt": "Use the new form", "id": first, "outcome": "joined"})]
    });
}

#[test]
fn an_older_message_that_begins_the_next_turn_does_not_settle_a_newer_one() {
    refused_after(&|first| {
        vec![
            json!({"event": "reply", "text": "", "stop_reason": "end_turn"}),
            json!({"event": "steer", "prompt": "Use the new form", "id": first, "outcome": "new_turn"}),
            json!({"event": "turn", "prompt": "Use the new form", "agent": []}),
        ]
    });
}

pub fn deaf(rig: &Rig) -> Arc<AtomicBool> {
    let deaf = Arc::new(AtomicBool::new(true));
    let own = Arc::clone(&deaf);
    rig.shed.handle(Method::Kill, move |w, p| {
        if own.load(Ordering::SeqCst) {
            return Err(RpcError::new(ErrorCode::SpawnFailed, "shed is busy"));
        }
        w.exit(p["name"].as_str().unwrap(), 143).map(|t| json!(t))
    });
    deaf
}

pub fn kills(rig: &Rig) -> usize {
    rig.shed.seen().iter().filter(|(m, _)| *m == Method::Kill).count()
}

#[test]
fn a_stop_that_shed_did_not_hear_is_said_again() {
    let rig = rig();
    let id = idle(&rig);
    let deaf = deaf(&rig);
    send(&rig, &id, "Go on", false);
    until("the prompt", || (sent(&rig, "Go on") == 1).then_some(()));
    assert!(rig.hub.stop(&id).is_err());
    assert_eq!(
        (rig.hub.world().thread(&id).unwrap().status, kills(&rig)),
        (Status::Starting, 1)
    );
    rig.emit(&id, json!({"event": "turn", "prompt": "Go on", "agent": []}));
    until("the turn", || {
        (rig.detail(&id).thread.status == Status::Working).then_some(())
    });
    deaf.store(false, Ordering::SeqCst);
    rig.hub.stop(&id).unwrap();
    assert!(cancelled(&rig));
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "cancelled"}));
    until("the end", || (!rig.detail(&id).thread.status.busy()).then_some(()));
    assert_eq!(kills(&rig), 1);
}

#[test]
fn a_stop_ends_a_turn_that_began_while_shed_was_asked() {
    let rig = rig();
    let id = idle(&rig);
    send(&rig, &id, "Go on", false);
    until("the prompt", || (sent(&rig, "Go on") == 1).then_some(()));
    rig.shed.hold(Method::Kill, None);
    std::thread::scope(|scope| {
        let stop = scope.spawn(|| rig.hub.stop(&id));
        until("the kill", || (kills(&rig) == 1).then_some(()));
        rig.emit(&id, json!({"event": "turn", "prompt": "Go on", "agent": []}));
        is(&rig, &id, Status::Working);
        rig.shed.release(Method::Kill, None);
        stop.join().unwrap().unwrap();
    });
    until("the end", || (!rig.detail(&id).thread.status.busy()).then_some(()));
    assert_eq!(kills(&rig), 1);
}
