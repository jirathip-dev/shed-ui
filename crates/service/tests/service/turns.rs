use std::path::{Path, PathBuf};
use std::sync::Barrier;

use crate::repos::repo;
use crate::rig::{Rig, allow, kept, plain, ready, rig, serve, texts, until};
use serde_json::{Value, json};
use shed_client::fake::World;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::call::StartThread;
use shed_ui_core::{Arg, Body, Command, FilesCall, PageCall, Project, Reply, Status, Thread, ThreadCall};

fn send(id: &str, text: &str) -> Command {
    ThreadCall::Send {
        thread: id.into(),
        text: text.into(),
        files: Vec::new(),
        now: false,
    }
    .into()
}

pub fn sent(rig: &Rig, text: &str) -> usize {
    rig.prompts().iter().filter(|p| p.contains(text)).count()
}

pub fn idle(rig: &Rig) -> String {
    let id = rig.start(&rig.project(false), false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.finish(&id, "Fix the login page", "Done");
    id
}

pub struct Gate(pub PathBuf);

impl Gate {
    pub fn open(&self) {
        std::fs::write(&self.0, "").ok();
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.open();
    }
}

fn begun(rig: &Rig) -> (Thread, Gate) {
    let project = rig.project(true);
    let (gate, entered) = (rig.dir.path().join("gate"), rig.dir.path().join("entered"));
    let setup = format!(
        "touch '{}'; until [ -e '{}' ]; do sleep 0.02; done",
        entered.display(),
        gate.display()
    );
    rig.act("project.setup", &[("id", &project.id), ("setup", &setup)])
        .unwrap();
    let thread = rig.start(&project, true);
    let gate = Gate(gate);
    until("the preparation", || entered.exists().then_some(()));
    (thread, gate)
}

#[test]
fn of_messages_sent_at_once_one_starts_the_turn_and_the_others_wait() {
    let rig = rig();
    let id = idle(&rig);
    let ready = Barrier::new(6);
    std::thread::scope(|scope| {
        for n in 0..6 {
            let (hub, ready, id) = (&rig.hub, &ready, &id);
            scope.spawn(move || {
                ready.wait();
                hub.call(send(id, &format!("Message {n}")), "local").unwrap();
            });
        }
    });
    until("the first", || (sent(&rig, "Message") == 1).then_some(()));
    for done in 1..6 {
        until("the queue", || (rig.detail(&id).queued.len() == 6 - done).then_some(()));
        let prompt = plain(&rig.prompts().pop().unwrap());
        rig.turn(&id, &prompt, "Done");
        until("the next", || (sent(&rig, "Message") == done + 1).then_some(()));
    }
    until("the last answer", || (rig.detail(&id).queued.is_empty()).then_some(()));
    let said = texts(&rig.detail(&id));
    let asked = |i: &&shed_ui_core::Item| matches!(i.body, Body::User { .. });
    assert_eq!(rig.detail(&id).items.iter().filter(asked).count(), 7, "{said:?}");
    for n in 0..6 {
        let text = format!("Message {n}");
        assert_eq!((sent(&rig, &text), said.iter().filter(|t| **t == text).count()), (1, 1));
    }
}

#[test]
fn a_turn_that_was_stopped_while_its_folder_was_prepared_never_reaches_the_agent() {
    let rig = rig();
    let (thread, gate) = begun(&rig);
    let id = thread.id;
    rig.call(ThreadCall::Stop { thread: id.clone() });
    let stopped = until("the stop", || {
        Some(rig.detail(&id).thread).filter(|t| t.status == Status::Failed)
    });
    assert_eq!(stopped.error.as_deref(), Some("Stopped before the agent started"));
    rig.call(send(&id, "Do this instead"));
    gate.open();
    until("the new prompt", || (sent(&rig, "Do this instead") == 1).then_some(()));
    assert_eq!(rig.prompts().len(), 1);
}

#[test]
fn a_stop_is_no_error_when_the_agent_is_gone_a_moment_before_it() {
    for works in [false, true] {
        let rig = rig();
        let id = rig.start(&rig.project(false), false).id;
        until("the prompt", || (rig.prompts().len() == 1).then_some(()));
        let status = || rig.hub.world().thread(&id).unwrap().status;
        if works {
            rig.emit(
                &id,
                json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
            );
            until("the turn", || (status() == Status::Working).then_some(()));
        }
        for method in [Method::Kill, Method::Send, Method::Input] {
            rig.shed
                .handle(method, |_, _| Err(RpcError::new(ErrorCode::NoSuchTerminal, "gone")));
        }
        rig.call(ThreadCall::Stop { thread: id.clone() });
        assert!(!status().busy());
    }
}

#[test]
fn a_message_on_its_way_when_the_service_stops_waits_for_the_person() {
    let rig = rig();
    let (thread, gate) = begun(&rig);
    let id = thread.id;
    let (hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    let detail = || session.store().details[&id].clone();
    assert_eq!(detail().queued, ["Fix the login page"]);
    assert_eq!(texts(&detail()), [""; 0]);
    assert_eq!(detail().thread.status, Status::Failed);
    assert!(detail().thread.error.unwrap().contains("The message waits"));
    hub.send_left();
    assert_eq!(rig.prompts().len(), 0);
    rig.call(ThreadCall::Stop { thread: id.clone() });
    gate.open();
    session.call(ThreadCall::Resume { thread: id.clone() }).unwrap();
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    until("no queue", || detail().queued.is_empty().then_some(()));
}

#[test]
fn a_waiting_message_goes_out_although_the_service_stopped_as_the_turn_ended() {
    let rig = rig();
    let id = idle(&rig);
    let waiting = || vec![serde_json::from_value(json!({"text": "And the hall", "files": []})).unwrap()];
    rig.hub.edit(&id, |r| (r.held, r.due) = (waiting(), true)).unwrap();
    let _again = serve(&rig.shed, &kept(&rig));
    until("the prompt", || (sent(&rig, "And the hall") == 1).then_some(()));
    let (count, stopped) = (sent(&rig, "And the hall"), (waiting(), false));
    rig.hub.edit(&id, |r| (r.held, r.due) = stopped).unwrap();
    rig.hub.send_left();
    assert_eq!(rig.hub.world().thread(&id).unwrap().status, Status::Idle);
    assert_eq!(sent(&rig, "And the hall"), count);
}

#[test]
fn a_repeated_start_waits_for_the_first_and_makes_no_second_thread() {
    let rig = rig();
    let project = rig.project(false);
    let start = || -> Command {
        let start = StartThread {
            project: Some(project.id.clone()),
            text: "Begin".into(),
            agent: "claude-acp".into(),
            ..StartThread::default()
        };
        ThreadCall::Start(start).into()
    };
    let ready = Barrier::new(4);
    let made = |reply| match reply {
        Reply::Thread { thread } => thread.id,
        other => panic!("{other:?}"),
    };
    let ids: Vec<String> = std::thread::scope(|scope| {
        let one = || {
            ready.wait();
            made(rig.hub.call_once(start(), "phone", "1").unwrap())
        };
        let all: Vec<_> = (0..4).map(|_| scope.spawn(one)).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
    rig.hub.world().db.remove("heard once").unwrap();
    assert_eq!(made(rig.hub.call_once(start(), "phone", "1").unwrap()), ids[0]);
    assert_eq!(rig.hub.snapshot().threads.len(), 1);
}

#[test]
fn what_the_disk_refused_is_saved_with_the_next_event() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    let disk = rig.refuse("INSERT ON items");
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    rig.emit(&id, json!({"event": "text", "text": "Lost?"}));
    rig.emit(
        &id,
        json!({"event": "plan", "entries": [{"content": "One", "status": "pending"}]}),
    );
    until("the refusal", || {
        let error = rig.session.store().thread(&id)?.error.clone();
        error.filter(|e| e.contains("the disk is full"))
    });
    let rename = || ThreadCall::Rename {
        thread: id.clone(),
        title: "New name".into(),
    };
    assert!(rig.session.call(rename()).is_err());
    assert_eq!(rig.hub.world().thread(&id).unwrap().title, "Fix the login page");
    allow(&disk);
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    until("the end", || {
        (rig.detail(&id).thread.status == Status::Idle).then_some(())
    });
    let (_hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    let again = session.store().details[&id].clone();
    assert_eq!(again.items, rig.detail(&id).items);
    assert_eq!(texts(&again), ["Fix the login page", "Lost?"]);
}

#[test]
fn a_message_the_agent_has_is_shown_once_and_answered_after_a_restart() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    until("the prompt", || rig.prompts().pop());
    until("the receipt", || {
        let mut world = rig.hub.world();
        let out = world.live(&id).unwrap().record.out.clone();
        out.filter(|o| o.handed).map(drop)
    });
    let (hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    let detail = || session.store().details[&id].clone();
    assert_eq!(
        (detail().thread.status, detail().queued),
        (Status::Starting, Vec::new())
    );
    rig.turn(&id, "Fix the login page", "All done");
    until("the answer", || (detail().thread.status == Status::Idle).then_some(()));
    assert_eq!(texts(&detail()), ["Fix the login page", "All done"]);
    hub.send_left();
    assert_eq!(rig.prompts().len(), 1);
}

#[test]
fn an_answer_from_while_the_service_was_away_is_not_lost_when_the_agent_is_gone() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    until("the prompt", || rig.prompts().pop());
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    until("the turn", || {
        (rig.detail(&id).thread.status == Status::Working).then_some(())
    });
    let data = kept(&rig);
    rig.emit(&id, json!({"event": "text", "text": "All done"}));
    rig.emit(
        &id,
        json!({"event": "reply", "text": "All done", "stop_reason": "end_turn"}),
    );
    until("the end", || {
        (rig.detail(&id).thread.status == Status::Idle).then_some(())
    });
    rig.shed.with(|w| w.exit(&format!("ui-{id}"), 0)).unwrap();
    let (_hub, _url, session, _runtime) = serve(&rig.shed, &data);
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    let detail = || session.store().details[&id].clone();
    until("the answer", || (detail().thread.status == Status::Idle).then_some(()));
    assert_eq!(texts(&detail()), ["Fix the login page", "All done"]);
}

#[test]
fn a_folder_that_is_still_prepared_takes_no_files_from_an_app() {
    let rig = rig();
    let (thread, gate) = begun(&rig);
    let save = || {
        rig.session.call(FilesCall::Save {
            thread: thread.id.clone(),
            path: "a.txt".into(),
            was: "one\n".into(),
            text: "two\n".into(),
        })
    };
    assert!(save().unwrap_err().to_string().contains("still being prepared"));
    gate.open();
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    save().unwrap();
}

#[test]
fn a_preparation_that_failed_runs_again_before_the_next_message() {
    let rig = rig();
    let project = rig.project(true);
    let gate = rig.dir.path().join("gate");
    let setup = format!(
        "echo x >> tried.txt; [ -e '{}' ] && echo ready > made.txt",
        gate.display()
    );
    rig.act("project.setup", &[("id", &project.id), ("setup", &setup)])
        .unwrap();
    let thread = rig.start(&project, true);
    let failed = |times: usize| {
        until("the failure", || {
            let tried = std::fs::read_to_string(Path::new(&thread.cwd).join("tried.txt")).ok()?;
            let now = rig.hub.world().thread(&thread.id).unwrap().clone();
            let whole = now.status == Status::Failed && now.error?.contains("preparation failed");
            (whole && tried.lines().count() == times).then_some(())
        });
    };
    failed(1);
    rig.call(send(&thread.id, "Go on"));
    failed(2);
    assert_eq!(rig.prompts(), [""; 0]);
    std::fs::write(gate, "").unwrap();
    rig.call(send(&thread.id, "And now"));
    until("the prompt", || (sent(&rig, "And now") == 1).then_some(()));
    assert!(Path::new(&thread.cwd).join("made.txt").exists());
    for (now, next) in [("And now", "Go on"), ("Go on", "Fix the login page")] {
        rig.turn(&thread.id, now, "Done");
        until("the one that waited", || (sent(&rig, next) == 1).then_some(()));
    }
    rig.finish(&thread.id, "Fix the login page", "Done");
}

fn mute(w: &mut World, p: Value) -> Result<Value, RpcError> {
    Ok(json!(w.run(serde_json::from_value(p).unwrap())?))
}

fn stopped_early(rig: &Rig, project: &Project) -> (String, PathBuf, Value) {
    rig.shed.handle(Method::Run, mute);
    let id = rig.start(project, false).id;
    let runs = || rig.shed.seen().into_iter().find(|(m, _)| *m == Method::Run);
    let start = until("the start", runs).1;
    let data = kept(rig);
    rig.shed.with(|w| w.exit(&format!("ui-{id}"), 1)).unwrap();
    until("the old service to give up", || {
        (!rig.hub.world().thread(&id).unwrap().status.busy()).then_some(())
    });
    (id, data, start)
}

#[test]
fn a_message_waits_for_an_agent_that_was_still_starting_when_the_service_stopped() {
    for charged in [false, true] {
        let rig = rig();
        let (id, data, start) = stopped_early(&rig, &rig.project(false));
        let name = format!("ui-{id}");
        rig.shed.with(|w| mute(w, start.clone())).unwrap();
        let (_hub, _url, session, _runtime) = serve(&rig.shed, &data);
        if charged {
            let args = [("thread", id.as_str()), ("from", "")].map(|(key, value)| Arg {
                key: key.into(),
                value: value.into(),
            });
            let act = "control.set".into();
            let command = PageCall::Act { act, args: args.into() };
            session.call(command).unwrap();
            rig.shed.with(|w| mute(w, start)).unwrap();
        }
        let before = rig.shed.seen().len();
        session.call(send(&id, "And the hall")).unwrap();
        until("somebody who waits for the agent", || {
            let asked = rig.shed.seen().split_off(before);
            let sent = asked.iter().any(|(m, _)| *m == Method::Send);
            assert!(!sent, "the agent is not ready");
            asked.iter().any(|(m, _)| *m == Method::Wait).then_some(())
        });
        rig.shed.with(|w| ready(w, &name));
        until("the prompt", || (!rig.prompts().is_empty()).then_some(()));
        let seen = rig.shed.seen().split_off(before);
        let at = |method| seen.iter().position(|(m, _)| *m == method);
        assert!(at(Method::Mode).unwrap() < at(Method::Send).unwrap(), "{charged}");
        assert_eq!(at(Method::Run), None);
        assert_eq!(rig.prompts()[0].contains("You are the control thread"), charged);
    }
}

#[test]
fn an_agent_without_a_message_hears_its_first_one_after_a_restart_once_it_asks_first() {
    let rig = rig();
    let project = rig.project(false);
    let other = rig.dir.path().canonicalize().unwrap().join("other");
    repo(&other);
    let other = other.display().to_string();
    rig.act("project.folder", &[("id", &project.id), ("path", &other)])
        .unwrap();
    let (id, data, start) = stopped_early(&rig, &project);
    let name = format!("ui-{id}");
    let modes = rig.shed.with(|w| {
        mute(w, start).unwrap();
        ready(w, &name);
        let session = w.terminal(&name).unwrap().session.as_mut().unwrap();
        session.capabilities.mode = Some(true);
        std::mem::take(&mut session.modes)
    });
    let (hub, _url, session, _runtime) = serve(&rig.shed, &data);
    until("its session", || hub.world().thread(&id).unwrap().session.clone());
    let before = rig.shed.seen().len();
    session.call(send(&id, "And the hall")).unwrap();
    let asked = || rig.shed.seen().split_off(before);
    until("somebody who looks for the modes", || {
        let looks = asked().iter().filter(|(m, _)| *m == Method::Get).count();
        assert_eq!(rig.prompts(), [""; 0]);
        (looks > 3).then_some(())
    });
    rig.shed.with(|w| {
        w.terminal(&name).unwrap().session.as_mut().unwrap().modes = modes;
    });
    until("the prompt", || (!rig.prompts().is_empty()).then_some(()));
    let seen = asked();
    let at = |method| seen.iter().position(|(m, _)| *m == method);
    assert!(at(Method::Mode).unwrap() < at(Method::Send).unwrap());
    let told = |text: &str| rig.prompts().iter().filter(|p| p.contains(text)).count();
    assert_eq!(told("also has these repositories"), 1);
    rig.turn(&id, &rig.prompts()[0], "Done");
    until("the message that waited", || (rig.prompts().len() == 2).then_some(()));
    assert_eq!(told("also has these repositories"), 1);
}
