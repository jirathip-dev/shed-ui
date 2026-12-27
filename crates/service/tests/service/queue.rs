use crate::late::{steer_id, steers};
use crate::rig::{Rig, rig, texts, until};
use crate::turns::sent;
use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Reply, Status, ThreadCall};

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
    assert_eq!(rig.detail(&id).queued, ["later", "first"]);
    rig.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 1,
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
fn a_held_prompt_comes_back_with_its_files() {
    let rig = rig();
    let id = working(&rig);
    rig.call(ThreadCall::Send {
        thread: id.clone(),
        text: "see this".into(),
        files: vec!["0123abcd/a.txt".into()],
        now: false,
    });
    let back = rig.call(ThreadCall::Unqueue { thread: id, index: 0 });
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
