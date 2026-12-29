use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::late::{is, kills, steer_id, steers};
use crate::over::{B, exits, queued, says, tell, waits_for_the_person};
use crate::rig::{Rig, kept, rig, serve, texts, until};
use crate::turns::{idle, sent};
use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Event, Reply, Status, ThreadCall};
use shed_ui_service::now;

pub fn send(rig: &Rig, id: &str, text: &str, now: bool) {
    rig.call(ThreadCall::Send {
        thread: id.into(),
        text: text.into(),
        files: Vec::new(),
        now,
    });
}

pub fn working(rig: &Rig) -> String {
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    rig.emit(&id, json!({"event": "text", "text": "Looking"}));
    until("the start of a reply", || {
        texts(&rig.detail(&id)).contains(&"Looking".into()).then_some(())
    });
    id
}

pub fn cancelled(rig: &Rig) -> bool {
    let seen = rig.shed.seen();
    seen.iter()
        .any(|(m, p)| *m == Method::Send && p["text"].as_str().is_some_and(|t| t.contains("cancel")))
}

#[test]
fn a_prompt_joins_the_turn_of_an_agent_that_takes_it() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, "Use the new form", true);
    let steer = steer_id(&rig, "Use the new form");
    rig.emit(
        &id,
        json!({"event": "steer", "prompt": "Use the new form", "id": steer, "outcome": "joined"}),
    );
    rig.emit(&id, json!({"event": "text", "text": "Right"}));
    until("the order", || {
        (texts(&rig.detail(&id)) == ["Fix the login page", "Looking", "Use the new form", "Right"]).then_some(())
    });
    assert_eq!(rig.detail(&id).thread.status, Status::Working);
    assert_eq!(rig.detail(&id).queued, [""; 0]);
}

#[test]
fn a_message_for_the_running_turn_is_shown_once_whatever_becomes_of_it() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    let told = |prompt: &str, outcome: &str, mark: &str| {
        let event =
            json!({"event": "steer", "prompt": prompt, "id": mark, "outcome": outcome, "reason": "it went away"});
        rig.emit(&id, event);
    };
    send(&rig, &id, "Use the new form", true);
    let first = steer_id(&rig, "Use the new form");
    told("Use the new form", "joined", &first);
    rig.emit(&id, json!({"event": "text", "text": "Right"}));
    told("From a shell", "joined", "cli-1");
    until("the shell", || {
        texts(&rig.detail(&id)).contains(&"From a shell".into()).then_some(())
    });
    send(&rig, &id, "Lost", true);
    let lost = steer_id(&rig, "Lost");
    assert!(lost != first && lost.starts_with("shed-ui-"), "{lost}");
    told("Lost", "failed", &lost);
    send(&rig, &id, "One more", true);
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    told("One more", "new_turn", &steer_id(&rig, "One more"));
    rig.emit(&id, json!({"event": "turn", "prompt": "One more", "agent": []}));
    rig.emit(&id, json!({"event": "text", "text": "Sure"}));
    let all = until("the last answer", || {
        let all = texts(&rig.detail(&id));
        all.contains(&"Sure".into()).then_some(all)
    });
    assert_eq!(
        all,
        [
            "Fix the login page",
            "Looking",
            "Use the new form",
            "Right",
            "From a shell",
            "Lost",
            "The agent did not get your message \u{201c}Lost\u{201d}: it went away. It waits here until you send it again",
            "One more",
            "Sure"
        ]
    );
    assert_eq!(rig.detail(&id).thread.status, Status::Working);
    assert_eq!(rig.detail(&id).queued, ["Lost"]);
}

#[test]
fn another_agent_keeps_working_until_the_prompt_is_hurried() {
    let rig = rig();
    let id = working(&rig);
    let name = format!("ui-{id}");
    rig.shed.with(|w| {
        let session = w.terminal(&name).unwrap().session.as_mut().unwrap();
        session.capabilities.steer = Some(false);
    });
    send(&rig, &id, "later", false);
    send(&rig, &id, "first", true);
    assert!(!cancelled(&rig));
    assert_eq!(rig.hub.world().live(&id).unwrap().record.queued(), ["later", "first"]);
    until("the app", || {
        (rig.detail(&id).queued == ["later", "first"]).then_some(())
    });
    rig.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 1,
        key: None,
    });
    until("the stop", || cancelled(&rig).then_some(()));
    until("the order", || {
        (rig.detail(&id).queued == ["first", "later"]).then_some(())
    });
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "cancelled"}));
    until("the hurried prompt", || {
        rig.prompts().iter().any(|p| p.contains("first")).then_some(())
    });
    until("the queue", || (rig.detail(&id).queued == ["later"]).then_some(()));
}

pub fn has_no_agent(rig: &Rig) {
    rig.shed.handle(Method::Send, |_, p| {
        if p["text"].as_str().is_some_and(|t| t.contains("cancel")) {
            return Err(RpcError::new(ErrorCode::NoSuchTerminal, "gone"));
        }
        Ok(json!({}))
    });
}

#[test]
fn a_message_that_joins_while_a_stop_finds_no_agent_waits_for_the_person() {
    for behind in [false, true] {
        let rig = rig();
        let id = working(&rig);
        steers(&rig, &id);
        rig.shed.hold(Method::Send, None);
        std::thread::scope(|scope| {
            let stopping = scope.spawn(|| rig.hub.stop(&id));
            until("the stop", || cancelled(&rig).then_some(()));
            let joining = scope.spawn(|| send(&rig, &id, B, true));
            until("the message", || (sent(&rig, B) == 1).then_some(()));
            if behind {
                send(&rig, &id, "second", false);
            }
            has_no_agent(&rig);
            rig.shed.release(Method::Send, None);
            assert!(stopping.join().unwrap().is_ok() && joining.join().is_ok());
        });
        waits_for_the_person(&rig, &id);
        is(&rig, &id, Status::Idle);
        let record = rig.hub.world().live(&id).unwrap().record.clone();
        assert!(record.joining.is_empty() && record.parked);
        assert_eq!(says(&rig, &id, "in the background ended with it"), 1);
        rig.hub.send_left();
        assert!(!rig.hub.send_due(&id).unwrap());
        let all: &[&str] = if behind { &[B, "second"] } else { &[B] };
        assert_eq!(
            (queued(&rig, &id), sent(&rig, "second")),
            (all.iter().map(|t| (*t).to_owned()).collect(), 0)
        );
        rig.call(ThreadCall::Resume { thread: id.clone() });
        until("the message again", || (sent(&rig, B) == 2).then_some(()));
    }
}

#[test]
fn what_is_queued_while_a_stop_finds_no_agent_waits_for_the_person() {
    let rig = rig();
    let id = working(&rig);
    rig.shed.hold(Method::Send, None);
    std::thread::scope(|scope| {
        let stopping = scope.spawn(|| rig.hub.stop(&id));
        until("the stop", || cancelled(&rig).then_some(()));
        send(&rig, &id, "second", false);
        has_no_agent(&rig);
        rig.shed.release(Method::Send, None);
        stopping.join().unwrap().unwrap();
    });
    is(&rig, &id, Status::Idle);
    rig.hub.send_left();
    assert!(!rig.hub.send_due(&id).unwrap());
    assert_eq!((queued(&rig, &id), sent(&rig, "second")), (vec!["second".into()], 0));
}

#[test]
fn a_hurried_prompt_goes_out_although_the_agent_is_gone_and_nobody_says_so() {
    let rig = rig();
    let id = working(&rig);
    rig.shed.with(|w| {
        let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
        session.capabilities.steer = Some(false);
    });
    send(&rig, &id, "later", false);
    send(&rig, &id, "first", false);
    has_no_agent(&rig);
    rig.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 1,
        key: None,
    });
    until("the hurried prompt", || (sent(&rig, "first") == 1).then_some(()));
    assert_eq!(rig.hub.world().live(&id).unwrap().record.queued(), ["later"]);
    rig.turn(&id, "first", "Done");
    until("the last one", || (sent(&rig, "later") == 1).then_some(()));
}

#[test]
fn a_hurried_prompt_goes_out_when_the_agent_is_gone_between_two_looks_at_it() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    send(&rig, &id, "first", false);
    let looks = AtomicUsize::new(0);
    rig.shed.handle(Method::Get, move |w, p| {
        if looks.fetch_add(1, Ordering::SeqCst) == 1 {
            return Err(RpcError::new(ErrorCode::NoSuchTerminal, "gone"));
        }
        w.terminal(p["name"].as_str().unwrap()).map(|t| json!(t))
    });
    rig.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 0,
        key: None,
    });
    until("the hurried prompt", || (sent(&rig, "first") == 1).then_some(()));
    assert_eq!(queued(&rig, &id), [""; 0]);
    rig.finish(&id, "first", "Done");
}

#[test]
fn a_hurried_prompt_goes_out_when_the_agent_is_gone_as_it_is_handed_over() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    send(&rig, &id, "first", false);
    rig.shed.handle(Method::Send, |_, p| {
        if p["steer"] == json!(true) || p["text"].as_str().is_some_and(|t| t.contains("cancel")) {
            return Err(RpcError::new(ErrorCode::NoSuchTerminal, "gone"));
        }
        Ok(json!({}))
    });
    rig.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 0,
        key: None,
    });
    until("both tries", || (sent(&rig, "first") == 2).then_some(()));
    assert_eq!(queued(&rig, &id), [""; 0]);
    rig.finish(&id, "first", "Done");
    let said = texts(&rig.detail(&id));
    assert_eq!(said.iter().filter(|t| *t == "first").count(), 1, "{said:?}");
}

#[test]
fn an_agent_that_failed_before_the_receipt_reads_as_failed_although_the_next_prompt_is_hurried() {
    let rig = rig();
    let id = idle(&rig);
    rig.shed.hold(Method::Send, None);
    send(&rig, &id, "second", false);
    until("the prompt", || (sent(&rig, "second") == 1).then_some(()));
    send(&rig, &id, "third", false);
    exits(&rig, &id, 1);
    until("the exit", || rig.hub.world().live(&id).unwrap().missed.clone());
    rig.shed
        .fail(Method::Get, RpcError::new(ErrorCode::SpawnFailed, "shed is busy"));
    rig.shed.release(Method::Send, None);
    until("the receipt", || {
        rig.hub.world().live(&id).unwrap().lost_early().then_some(())
    });
    let launching = Arc::clone(&rig.hub.world().live(&id).unwrap().launching);
    drop(launching.lock().unwrap());
    rig.hub.mind_open(now(), 0);
    is(&rig, &id, Status::Starting);
    rig.shed.handle(Method::Get, |w, p| {
        w.terminal(p["name"].as_str().unwrap()).map(|t| json!(t))
    });
    let mut news = rig.hub.listen();
    rig.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 0,
        key: None,
    });
    until("the third", || (sent(&rig, "third") == 1).then_some(()));
    let stood = std::iter::from_fn(|| news.try_recv().ok());
    let failed = |e: &Event| matches!(e, Event::Thread { thread } if thread.status == Status::Failed);
    assert_eq!(stood.filter(|(_, e)| failed(e)).count(), 1);
    assert_eq!(says(&rig, &id, "exited with status 1"), 1);
    assert_eq!(sent(&rig, "second"), 1);
}

#[test]
fn what_is_queued_while_a_stop_with_an_open_message_is_on_its_way_waits_too() {
    for (over, gone) in [(false, true), (false, false), (true, true), (true, false)] {
        let rig = rig();
        let id = working(&rig);
        steers(&rig, &id);
        rig.shed.answer(Method::Send, json!({}));
        send(&rig, &id, B, true);
        if over {
            tell(
                &rig,
                &id,
                json!({"event": "reply", "text": "", "stop_reason": "end_turn"}),
            );
        }
        rig.shed.hold(Method::Kill, None);
        std::thread::scope(|scope| {
            let stopping = scope.spawn(|| rig.hub.stop(&id));
            until("the stop", || (kills(&rig) == 1).then_some(()));
            send(&rig, &id, "second", false);
            if gone {
                rig.shed
                    .fail(Method::Kill, RpcError::new(ErrorCode::NoSuchTerminal, "gone"));
            }
            rig.shed.release(Method::Kill, None);
            stopping.join().unwrap().unwrap();
        });
        waits_for_the_person(&rig, &id);
        is(&rig, &id, Status::Idle);
        rig.hub.send_left();
        assert!(!rig.hub.send_due(&id).unwrap());
        assert_eq!(
            (queued(&rig, &id), sent(&rig, "second")),
            (vec![B.into(), "second".into()], 0)
        );
    }
}

#[test]
fn a_message_that_waits_for_the_person_goes_out_when_it_is_hurried() {
    let rig = rig();
    let id = working(&rig);
    rig.shed.with(|w| {
        let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
        session.capabilities.steer = Some(false);
    });
    let waiting = vec![serde_json::from_value(json!({"text": "first", "files": [], "by_hand": true})).unwrap()];
    rig.hub.edit(&id, |r| r.held = waiting).unwrap();
    rig.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 0,
        key: None,
    });
    until("the stop", || cancelled(&rig).then_some(()));
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "cancelled"}));
    until("the prompt", || (sent(&rig, "first") == 1).then_some(()));
}

#[test]
fn after_a_stop_the_queue_waits_until_the_user_goes_on() {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, "second", false);
    send(&rig, &id, "third", false);
    rig.call(ThreadCall::Stop { thread: id.clone() });
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "cancelled"}));
    until("idle", || (rig.detail(&id).thread.status == Status::Idle).then_some(()));
    let count = rig.prompts().len();
    rig.hub.send_left();
    assert_eq!(rig.hub.world().thread(&id).unwrap().status, Status::Idle);
    assert_eq!(rig.prompts().len(), count);
    assert_eq!(rig.detail(&id).queued, ["second", "third"]);
    rig.call(ThreadCall::Resume { thread: id.clone() });
    until("the next prompt", || {
        rig.prompts().iter().any(|p| p.contains("second")).then_some(())
    });
    rig.turn(&id, "second", "Done");
    until("the last prompt", || {
        rig.prompts().iter().any(|p| p.contains("third")).then_some(())
    });
}

#[test]
fn a_waiting_message_that_the_agent_did_not_get_waits_again() {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, "second", false);
    let refused = || RpcError::new(ErrorCode::SpawnFailed, "the agent is gone");
    rig.shed.handle(Method::Send, move |_, _| Err(refused()));
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    until("the failure", || {
        (rig.detail(&id).thread.status == Status::Failed).then_some(())
    });
    let said = || texts(&rig.detail(&id)).iter().filter(|t| *t == "second").count();
    until("the queue", || {
        (rig.detail(&id).queued == ["second"] && said() == 0).then_some(())
    });
    rig.shed.handle(Method::Send, |_, _| Ok(json!({})));
    rig.call(ThreadCall::Resume { thread: id.clone() });
    until("the entry", || {
        (rig.detail(&id).queued.is_empty() && said() == 1).then_some(())
    });
    let sent = || rig.prompts().iter().filter(|p| p.contains("second")).count();
    until("the prompt", || (sent() == 2).then_some(()));
    rig.finish(&id, "second", "Done");
}

#[test]
fn a_direct_message_that_the_agent_did_not_get_waits_first_with_its_files() {
    let rig = rig();
    let id = idle(&rig);
    let file = rig.hub.keep_upload("notes.txt", b"x").unwrap();
    rig.shed.answer(Method::Upload, json!({"handle": "h", "size": 1}));
    rig.shed
        .fail(Method::Send, RpcError::new(ErrorCode::SpawnFailed, "the agent is gone"));
    let direct = ThreadCall::Send {
        thread: id.clone(),
        text: "Paint it".into(),
        files: vec![file.clone()],
        now: false,
    };
    rig.call(direct);
    until("the failure", || {
        (rig.detail(&id).thread.status == Status::Failed).then_some(())
    });
    let said = || texts(&rig.detail(&id)).iter().filter(|t| *t == "Paint it").count();
    until("the queue", || {
        (rig.detail(&id).queued == ["Paint it"] && said() == 0).then_some(())
    });
    assert!(rig.detail(&id).thread.error.is_some());
    rig.hub.send_left();
    assert_eq!(rig.detail(&id).queued, ["Paint it"]);
    let files = rig.hub.world().live(&id).unwrap().record.held[0].files.clone();
    assert_eq!(files, [file]);
    rig.shed.answer(Method::Send, json!({}));
    let times = || rig.prompts().iter().filter(|p| p.contains("Paint it")).count();
    let before = times();
    let key = rig.detail(&id).keys[0];
    rig.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 0,
        key: Some(key),
    });
    until("the prompt", || (times() == before + 1).then_some(()));
    assert_eq!((rig.detail(&id).queued.len(), said()), (0, 1));
}

#[test]
fn a_direct_message_that_the_agent_may_have_got_stays_in_the_timeline() {
    let rig = rig();
    let id = idle(&rig);
    rig.shed.hang_up(Method::Send);
    send(&rig, &id, "Paint it", false);
    until("the failure", || {
        (rig.detail(&id).thread.status == Status::Failed).then_some(())
    });
    let said = || texts(&rig.detail(&id)).iter().filter(|t| *t == "Paint it").count();
    assert_eq!((rig.detail(&id).queued.len(), said()), (0, 1));
    rig.shed.answer(Method::Send, json!({}));
    rig.turn(&id, "Paint it", "Painted");
    until("the answer", || {
        texts(&rig.detail(&id)).contains(&"Painted".to_owned()).then_some(())
    });
    assert_eq!((rig.detail(&id).queued.len(), said()), (0, 1));
}

#[test]
fn a_message_in_doubt_shows_once_also_when_its_turn_begins_after_a_restart() {
    let rig = rig();
    let id = idle(&rig);
    rig.shed.hang_up(Method::Send);
    send(&rig, &id, "Paint it", false);
    until("the failure", || {
        (rig.detail(&id).thread.status == Status::Failed).then_some(())
    });
    rig.shed.answer(Method::Send, json!({}));
    let (hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    let detail = || session.store().details[&id].clone();
    rig.turn(&id, "Paint it", "Painted");
    until("the answer", || (detail().thread.status == Status::Idle).then_some(()));
    let said = texts(&detail()).iter().filter(|t| *t == "Paint it").count();
    assert_eq!((said, detail().queued.len()), (1, 0));
    assert!(hub.world().live(&id).unwrap().record.doubt.is_none());
}

#[test]
fn a_waiting_message_that_the_agent_got_after_all_leaves_the_queue() {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, "second", false);
    rig.shed.hang_up(Method::Send);
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    until("the queue", || {
        let now = rig.detail(&id);
        (now.thread.status == Status::Failed && now.queued == ["second"]).then_some(())
    });
    rig.shed.answer(Method::Send, json!({}));
    rig.turn(&id, "second", "Done");
    until("the entry", || rig.detail(&id).queued.is_empty().then_some(()));
    let said = texts(&rig.detail(&id)).iter().filter(|t| *t == "second").count();
    assert_eq!(said, 1);
}

#[test]
fn a_held_prompt_comes_back_with_its_files() {
    let rig = rig();
    let id = working(&rig);
    rig.call(ThreadCall::Send {
        thread: id.clone(),
        text: "see this".into(),
        files: vec!["0123abcd/a.txt".into()],
        now: false,
    });
    let back = rig.call(ThreadCall::Unqueue {
        thread: id,
        index: 0,
        key: None,
    });
    let (text, files) = ("see this".into(), vec!["0123abcd/a.txt".into()]);
    assert_eq!(back, Reply::Prompt { text, files });
}

#[test]
fn an_open_thread_learns_what_its_agent_offers() {
    let rig = rig();
    let id = working(&rig);
    rig.emit(
        &id,
        json!({"event": "session", "id": "s1", "models": [], "mode": "plan", "modes": [["plan", "Plan", ""]],
            "commands": [["compact", "Shorten the conversation", ""]]}),
    );
    until("the commands", || {
        let detail = rig.detail(&id);
        (detail.commands.iter().any(|c| c.id == "compact") && detail.mode.as_deref() == Some("plan")).then_some(())
    });
}
