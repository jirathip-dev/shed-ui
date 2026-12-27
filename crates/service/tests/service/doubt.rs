use std::sync::Arc;

use crate::late::steers;
use crate::queue::{send, working};
use crate::rig::{Rig, allow, kept, rig, serve, texts, until};
use crate::turns::{idle, sent};
use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Event, Status, ThreadCall};

fn rename(rig: &Rig, id: &str) {
    rig.call(ThreadCall::Rename {
        thread: id.into(),
        title: "New name".into(),
    });
}

fn status(rig: &Rig, id: &str) -> Status {
    rig.hub.world().thread(id).unwrap().status
}

fn unsaved(rig: &Rig, id: &str) {
    until("a refused write", || {
        rig.hub.world().live(id).unwrap().dirty.then_some(())
    });
}

fn times(all: &[String], text: &str) -> usize {
    all.iter().filter(|t| *t == text).count()
}

#[test]
fn an_agent_that_is_gone_ends_its_own_turn_and_none_that_began_since() {
    let rig = rig();
    let id = idle(&rig);
    let turn = || rig.hub.world().live(&id).unwrap().turn;
    let old = turn();
    send(&rig, &id, "Go on", false);
    until("the prompt", || (sent(&rig, "Go on") == 1).then_some(()));
    rig.emit(&id, json!({"event": "turn", "prompt": "Go on", "agent": []}));
    until("the turn", || (status(&rig, &id) == Status::Working).then_some(()));
    rig.hub.bury(&id, old);
    assert_eq!(status(&rig, &id), Status::Working);
    let now = turn();
    rig.hub.bury(&id, now);
    assert!(!status(&rig, &id).busy());
    rig.emit(&id, json!({"event": "text", "text": "All done"}));
    until("the answer it gave after all", || {
        texts(&rig.detail(&id)).contains(&"All done".into()).then_some(())
    });
}

#[test]
fn a_message_that_arrived_without_a_receipt_does_not_go_out_again() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    until("the receipt", || {
        let out = rig.hub.world().live(&id).unwrap().record.out.clone();
        out.filter(|o| o.handed).map(drop)
    });
    rig.hub
        .edit(&id, |r| r.out.iter_mut().for_each(|o| o.handed = false))
        .unwrap();
    let (hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    let detail = || session.store().details[&id].clone();
    assert_eq!(detail().queued, ["Fix the login page"]);
    rig.turn(&id, "Fix the login page", "All done");
    until("the answer", || (detail().thread.status == Status::Idle).then_some(()));
    assert_eq!(texts(&detail()), ["Fix the login page", "All done"]);
    assert_eq!(detail().queued, [""; 0]);
    hub.send_left();
    assert_eq!((status(&rig, &id), rig.prompts().len()), (Status::Idle, 1));
}

#[test]
fn nothing_takes_the_place_of_a_message_that_is_still_being_handed_over() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    send(&rig, &id, "Use the new form", false);
    rig.shed.hold(Method::Send, None);
    std::thread::scope(|scope| {
        let hurry = ThreadCall::Hurry {
            thread: id.clone(),
            index: 0,
        };
        let hurried = scope.spawn(|| rig.hub.call(hurry, "local"));
        until("the handover", || {
            rig.hub.world().live(&id).unwrap().record.joining.first().map(drop)
        });
        rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
        until("the end", || rig.hub.world().live(&id).unwrap().record.end.map(drop));
        assert_eq!(status(&rig, &id), Status::Working);
        send(&rig, &id, "And the hall", false);
        assert_eq!(rig.hub.world().live(&id).unwrap().record.queued(), ["And the hall"]);
        rig.shed
            .fail(Method::Send, RpcError::new(ErrorCode::SpawnFailed, "the agent is gone"));
        rig.shed.release(Method::Send, None);
        assert!(hurried.join().unwrap().is_err());
    });
    until("both", || {
        (rig.detail(&id).queued == ["Use the new form", "And the hall"]).then_some(())
    });
    until("the failure", || (status(&rig, &id) == Status::Failed).then_some(()));
    until("a timeline without them", || {
        (texts(&rig.detail(&id)) == ["Fix the login page", "Looking"]).then_some(())
    });
}

#[test]
fn what_an_agent_said_is_there_once_when_the_message_after_it_was_not_saved() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    let disk = rig.refuse("INSERT ON items WHEN NEW.json LIKE '%the new form%'");
    let now = ThreadCall::Send {
        thread: id.clone(),
        text: "Use the new form".into(),
        files: Vec::new(),
        now: true,
    };
    assert!(rig.session.call(now).is_err());
    allow(&disk);
    rename(&rig, &id);
    let (_hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    rig.emit(&id, json!({"event": "text", "text": " again"}));
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    let detail = || session.store().details[&id].clone();
    until("the end", || (detail().thread.status == Status::Idle).then_some(()));
    assert_eq!(texts(&detail()).concat(), "Fix the login pageLooking again");
}

#[test]
fn a_message_that_waits_again_leaves_the_timeline_although_the_disk_refused_that_first() {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, "second", false);
    rig.shed
        .fail(Method::Send, RpcError::new(ErrorCode::SpawnFailed, "the agent is gone"));
    let disk = rig.refuse("DELETE ON items");
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    until("the failure", || (status(&rig, &id) == Status::Failed).then_some(()));
    unsaved(&rig, &id);
    allow(&disk);
    rename(&rig, &id);
    let (_hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    let again = session.store().details[&id].clone();
    assert_eq!((again.queued.len(), times(&texts(&again), "second")), (1, 0));
}

#[test]
fn after_a_stop_nothing_that_was_due_goes_out() {
    let rig = rig();
    let id = idle(&rig);
    let waiting = vec![serde_json::from_value(json!({"text": "And the hall", "files": []})).unwrap()];
    rig.hub.edit(&id, |r| (r.held, r.due) = (waiting, true)).unwrap();
    rig.hub.stop(&id).unwrap();
    assert!(!rig.hub.send_due(&id).unwrap());
    rig.hub.send_left();
    assert_eq!((status(&rig, &id), sent(&rig, "And the hall")), (Status::Idle, 0));
    rig.call(ThreadCall::Resume { thread: id });
    until("the prompt", || (sent(&rig, "And the hall") == 1).then_some(()));
}

#[test]
fn a_message_goes_to_the_agent_only_when_nobody_is_stopping_it() {
    let rig = rig();
    let id = idle(&rig);
    let stopping = Arc::clone(&rig.hub.world().live(&id).unwrap().stopping);
    let stops = stopping.lock().unwrap();
    send(&rig, &id, "Go on", false);
    let other = rig.start(&rig.project(false), false).id;
    until("another prompt", || {
        (sent(&rig, "Fix the login page") == 2).then_some(())
    });
    rig.finish(&other, "Fix the login page", "Done");
    assert_eq!(sent(&rig, "Go on"), 0);
    drop(stops);
    until("the prompt", || (sent(&rig, "Go on") == 1).then_some(()));
}

#[test]
fn a_full_disk_is_told_about_the_thread_it_concerns() {
    let rig = rig();
    let id = working(&rig);
    let other = rig.start(&rig.project(false), false).id;
    let disk = rig.refuse(&format!("INSERT ON items WHEN NEW.thread = '{id}'"));
    let plan = json!({"event": "plan", "entries": [{"content": "One", "status": "pending"}]});
    rig.emit(&id, plan.clone());
    until("the refusal", || {
        let error = rig.session.store().thread(&id)?.error.clone();
        error.filter(|e| e.contains("the disk is full"))
    });
    let mut told = rig.hub.listen();
    rig.emit(
        &other,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    rig.emit(&other, plan);
    rig.emit(
        &other,
        json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
    );
    until("the end", || {
        (rig.detail(&other).thread.status == Status::Idle).then_some(())
    });
    drop(rig.hub.world());
    while let Ok((_, event)) = told.try_recv() {
        if let Event::Thread { thread } = event {
            assert!(thread.id == id || thread.error.is_none(), "{thread:?}");
        }
    }
    allow(&disk);
}

#[test]
fn a_message_the_agent_took_stays_sent_although_the_disk_refused_to_note_it() {
    let rig = rig();
    let id = idle(&rig);
    let waiting = vec![serde_json::from_value(json!({"text": "And the hall", "files": []})).unwrap()];
    rig.hub.edit(&id, |r| r.held = waiting).unwrap();
    let disk = rig.refuse("INSERT ON threads WHEN NEW.json LIKE '%\"handed\":true%'");
    rig.call(ThreadCall::Resume { thread: id.clone() });
    until("the prompt", || (sent(&rig, "And the hall") == 1).then_some(()));
    unsaved(&rig, &id);
    allow(&disk);
    rig.finish(&id, "And the hall", "Done");
    let detail = rig.detail(&id);
    assert_eq!((detail.queued.len(), times(&texts(&detail), "And the hall")), (0, 1));
    rig.hub.send_left();
    assert_eq!(sent(&rig, "And the hall"), 1);
}
