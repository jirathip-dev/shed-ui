use std::sync::Arc;

use crate::control::control;
use crate::late::{handed, steers};
use crate::queue::{has_no_agent, send, working};
use crate::rig::{Rig, allow, kept, plain, rig, serve, texts, until};
use crate::turns::{idle, sent};
use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Body, Event, Reply, ShelfCall, Status, ThreadCall};

fn rename(rig: &Rig, id: &str) {
    rig.call(ThreadCall::Rename {
        thread: id.into(),
        title: "New name".into(),
    });
}

pub fn status(rig: &Rig, id: &str) -> Status {
    rig.hub.world().thread(id).unwrap().status
}

fn unsaved(rig: &Rig, id: &str) {
    until("a refused write", || {
        rig.hub.world().live(id).unwrap().dirty.then_some(())
    });
}

fn into_turn(id: &str) -> ThreadCall {
    ThreadCall::Send {
        thread: id.to_owned(),
        text: "Use the new form".into(),
        files: Vec::new(),
        now: true,
    }
}

pub fn times(all: &[String], text: &str) -> usize {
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
    rig.hub.bury(&id, old).unwrap();
    assert_eq!(status(&rig, &id), Status::Working);
    let now = turn();
    rig.hub.bury(&id, now).unwrap();
    assert!(!status(&rig, &id).busy());
    rig.emit(&id, json!({"event": "text", "text": "All done"}));
    until("the answer it gave after all", || {
        texts(&rig.detail(&id)).contains(&"All done".into()).then_some(())
    });
}

fn arrives_after_all(unsure: bool) {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    until("the receipt", || {
        let out = rig.hub.world().live(&id).unwrap().record.out.clone();
        out.filter(|o| o.handed).map(drop)
    });
    rig.hub
        .edit(&id, |r| {
            r.out.iter_mut().for_each(|o| (o.handed, o.unsure) = (false, unsure));
        })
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
    let status = hub.world().thread(&id).unwrap().status;
    assert_eq!((status, rig.prompts().len()), (Status::Idle, 1));
}

#[test]
fn a_message_that_arrived_without_a_receipt_does_not_go_out_again() {
    arrives_after_all(false);
    arrives_after_all(true);
}

#[test]
fn a_message_that_was_taken_back_and_arrived_after_all_shows_its_own_words_and_files() {
    let rig = rig();
    let id = control(&rig);
    rig.shed.hold(Method::Send, None);
    let file = rig.hub.keep_upload("notes.txt", b"x").unwrap();
    rig.shed.answer(Method::Upload, json!({"handle": "h", "size": 1}));
    rig.hub.send(&id, "How is it", vec![file.clone()]).unwrap();
    let last = || rig.told(&id).pop().map(|p| plain(&p));
    let whole = until("the message", || last().filter(|p| p.contains("How is it")));
    assert!(whole.contains("You are the control thread"), "{whole}");
    let (hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    rig.shed.release(Method::Send, None);
    let thread = id.clone();
    let back = ThreadCall::Unqueue {
        thread,
        index: 0,
        key: None,
    };
    session.call(back).unwrap();
    rig.turn(&id, &whole, "Fine");
    let detail = || hub.world().detail(&id).unwrap();
    until("the answer", || texts(&detail()).contains(&"Fine".into()).then_some(()));
    let items = detail().items;
    let said = items.iter().filter_map(|i| match &i.body {
        Body::User { text, files } if text.contains("How is it") => Some((text.as_str(), files.clone())),
        _ => None,
    });
    assert_eq!(said.collect::<Vec<_>>(), [("How is it", vec![file])]);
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
            key: None,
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
fn a_helper_whose_turn_ends_with_a_refused_message_leaves_the_latest_order_of_repositories() {
    let rig = rig();
    let id = working(&rig);
    let above = rig.start(&rig.hub.snapshot().projects[0], false).id;
    handed(&rig, &above, "Fix the login page");
    rig.finish(&above, "Fix the login page", "Done");
    rig.hub.edit(&id, |r| r.thread.parent = Some(above.clone())).unwrap();
    for name in ["web", "docs", "web"] {
        let dir = rig.dir.path().join(name);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let path = dir.join("a.txt");
        rig.emit(
            &id,
            json!({"event": "tool_call", "id": name, "title": "Edit", "kind": "edit", "status": "completed",
                "locations": [path], "raw_input": {"file_path": path, "old_string": "1", "new_string": "2"}}),
        );
    }
    let shown = || -> Vec<String> {
        let world = rig.hub.world();
        world
            .thread(&above)
            .unwrap()
            .repos
            .iter()
            .map(|w| w.name.clone())
            .collect()
    };
    until("both", || (shown() == ["docs", "web"]).then_some(()));
    steers(&rig, &id);
    rig.shed.hold(Method::Send, None);
    std::thread::scope(|scope| {
        let sent = scope.spawn(|| rig.hub.call(into_turn(&id), "local"));
        until("the handover", || {
            rig.hub.world().live(&id).unwrap().record.joining.first().map(drop)
        });
        rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
        until("the end", || rig.hub.world().live(&id).unwrap().record.end.map(drop));
        rig.shed
            .fail(Method::Send, RpcError::new(ErrorCode::SpawnFailed, "the agent is gone"));
        rig.shed.release(Method::Send, None);
        assert!(sent.join().unwrap().is_err());
    });
    assert_eq!(status(&rig, &id), Status::Idle);
    assert_eq!(shown(), ["web", "docs"]);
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
    until("its prompt", || {
        let out = rig.hub.world().live(&other).unwrap().record.out.clone();
        out.filter(|o| o.handed).map(drop)
    });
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

fn unreadable(rig: &Rig, id: &str) -> rusqlite::Connection {
    let disk = rusqlite::Connection::open(rig.dir.path().join("data/shed-ui.sqlite")).unwrap();
    let mut world = rig.hub.world();
    world.catch_up().unwrap();
    disk.execute_batch("ALTER TABLE items RENAME TO away").unwrap();
    world.live(id).unwrap().fold = None;
    drop(world);
    disk
}

fn readable(disk: &rusqlite::Connection) {
    disk.execute_batch("ALTER TABLE away RENAME TO items").unwrap();
}

#[test]
fn what_an_agent_did_while_the_timeline_could_not_be_read_is_there_once_after_all() {
    let rig = rig();
    let id = idle(&rig);
    let had = texts(&rig.detail(&id));
    let before = rig.hub.world().seq;
    let disk = unreadable(&rig, &id);
    rig.emit(&id, json!({"event": "turn", "prompt": "Look again", "agent": []}));
    until("the event", || {
        let world = rig.hub.world();
        (world.shed.is_none() || world.seq > before).then_some(())
    });
    readable(&disk);
    rig.emit(&id, json!({"event": "text", "text": "All is well"}));
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    let whole = [&had[..], &["Look again".into(), "All is well".into()]].concat();
    let shown = |session: &shed_ui_client::Session| {
        session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
        texts(&session.store().details[&id])
    };
    until("the end", || {
        (shown(&rig.session).last() == whole.last() && status(&rig, &id) == Status::Idle).then_some(())
    });
    assert_eq!(shown(&rig.session), whole);
    let (_hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    assert_eq!(shown(&session), whole);
}

#[test]
fn a_turn_whose_agent_is_gone_ends_later_when_the_timeline_cannot_be_read_now() {
    let rig = rig();
    let id = working(&rig);
    let turn = rig.hub.world().live(&id).unwrap().turn;
    let disk = unreadable(&rig, &id);
    assert!(rig.hub.bury(&id, turn).is_err());
    assert_eq!(status(&rig, &id), Status::Working);
    readable(&disk);
    rig.hub.bury(&id, turn).unwrap();
    assert!(!status(&rig, &id).busy());
}

#[test]
fn a_stop_that_finds_no_agent_keeps_the_queue_although_the_timeline_cannot_be_read_now() {
    let rig = rig();
    let id = working(&rig);
    let turn = rig.hub.world().live(&id).unwrap().turn;
    send(&rig, &id, "second", false);
    has_no_agent(&rig);
    let disk = unreadable(&rig, &id);
    assert!(rig.hub.stop(&id).is_err());
    assert_eq!(status(&rig, &id), Status::Working);
    readable(&disk);
    rig.hub.bury(&id, turn).unwrap();
    until("the end", || (!status(&rig, &id).busy()).then_some(()));
    rig.hub.send_left();
    assert!(!rig.hub.send_due(&id).unwrap());
    let queued = rig.hub.world().live(&id).unwrap().record.queued();
    assert_eq!((queued, sent(&rig, "second")), (vec!["second".into()], 0));
}

#[test]
fn a_message_that_is_refused_as_the_timeline_cannot_be_read_now_is_not_kept_as_well() {
    let rig = rig();
    let id = working(&rig);
    let turn = rig.hub.world().live(&id).unwrap().turn;
    rig.shed
        .fail(Method::Get, RpcError::new(ErrorCode::NoSuchTerminal, "gone"));
    let disk = unreadable(&rig, &id);
    let message = ThreadCall::Send {
        thread: id.clone(),
        text: "second".into(),
        files: Vec::new(),
        now: true,
    };
    assert!(rig.session.call(message).is_err());
    assert_eq!(status(&rig, &id), Status::Working);
    readable(&disk);
    rig.hub.bury(&id, turn).unwrap();
    until("the end", || (!status(&rig, &id).busy()).then_some(()));
    let queued = rig.hub.world().live(&id).unwrap().record.queued();
    assert_eq!((queued.len(), sent(&rig, "second")), (0, 0));
}

#[test]
fn a_half_answer_is_not_doubled_when_another_thread_ends_the_connection() {
    let rig = rig();
    let id = working(&rig);
    let other = rig.start(&rig.project(false), false).id;
    rig.finish(&other, "Fix the login page", "Done");
    let disk = unreadable(&rig, &other);
    rig.emit(&other, json!({"event": "turn", "prompt": "Look again", "agent": []}));
    until("the lost connection", || rig.hub.world().shed.is_none().then_some(()));
    readable(&disk);
    until("the connection", || rig.hub.world().shed.is_some().then_some(()));
    rig.emit(&id, json!({"event": "text", "text": " again"}));
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    until("the end", || (status(&rig, &id) == Status::Idle).then_some(()));
    let whole = ["Fix the login page", "Looking again"];
    rig.call(ThreadCall::Open { thread: id.clone() });
    assert_eq!(texts(&rig.detail(&id)), whole);
    rig.call(ThreadCall::Open { thread: other.clone() });
    assert_eq!(times(&texts(&rig.detail(&other)), "Look again"), 1);
    let (_hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    assert_eq!(texts(&session.store().details[&id]), whole);
}

#[test]
fn an_entry_that_makes_no_sense_costs_only_itself() {
    for odd in ["'{}'", "CAST(x'7bff7d' AS TEXT)", "7"] {
        let rig = rig();
        let id = idle(&rig);
        let disk = rusqlite::Connection::open(rig.dir.path().join("data/shed-ui.sqlite")).unwrap();
        let mut world = rig.hub.world();
        world.catch_up().unwrap();
        let odd = format!("UPDATE items SET json = {odd} WHERE thread = ?1 AND json LIKE '%Done%'");
        assert_eq!(disk.execute(&odd, [&id]).unwrap(), 1);
        world.live(&id).unwrap().fold = None;
        drop(world);
        rig.turn(&id, "Look again", "All is well");
        until("the end", || {
            texts(&rig.detail(&id)).contains(&"All is well".into()).then_some(())
        });
        until("the rest", || (status(&rig, &id) == Status::Idle).then_some(()));
        let whole = [
            "Fix the login page",
            "One entry could not be read",
            "Look again",
            "All is well",
        ];
        rig.call(ThreadCall::Open { thread: id.clone() });
        assert_eq!(texts(&rig.detail(&id)), whole, "{odd}");
        let (_hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
        session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
        assert_eq!(texts(&session.store().details[&id]), whole, "{odd}");
        let query = "Fix the login".into();
        let Reply::Hits { hits } = rig.call(ShelfCall::Seek { query }) else {
            panic!()
        };
        assert_eq!(hits.len(), 1);
        let stray = json!({"id": 900, "at": 1, "type": "user", "text": "Nowhere"}).to_string();
        for (at, more) in [("odd", 0), ("901", 1)] {
            disk.execute("INSERT INTO items VALUES (?1, ?2, ?3)", [&id, at, &stray])
                .unwrap();
            rig.hub.world().live(&id).unwrap().fold = None;
            rig.call(ThreadCall::Open { thread: id.clone() });
            let shown = [&whole[..], &["One entry could not be read"; 1][..more]].concat();
            assert_eq!(texts(&rig.detail(&id)), shown, "{odd}");
            let query = "Nowhere".into();
            let Reply::Hits { hits } = rig.call(ShelfCall::Seek { query }) else {
                panic!()
            };
            assert!(hits.is_empty(), "{at}");
        }
        let query = "Look again".into();
        let Reply::Hits { hits } = rig.call(ShelfCall::Seek { query }) else {
            panic!()
        };
        assert_eq!(hits.len(), 1);
    }
}
