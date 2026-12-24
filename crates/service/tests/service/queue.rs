use crate::rig::{Rig, rig, texts, until};
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Reply, Status, ThreadCall};

fn send(rig: &Rig, id: &str, text: &str, now: bool) {
    rig.call(ThreadCall::Send {
        thread: id.into(),
        text: text.into(),
        files: Vec::new(),
        now,
    });
}

fn working(rig: &Rig) -> String {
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

fn cancelled(rig: &Rig) -> bool {
    let seen = rig.shed.seen();
    seen.iter()
        .any(|(m, p)| *m == Method::Send && p["text"].as_str().is_some_and(|t| t.contains("cancel")))
}

#[test]
fn a_prompt_joins_the_turn_of_an_agent_that_takes_it() {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, "Use the new form", true);
    until("both", || (rig.prompts().len() == 2).then_some(()));
    rig.emit(&id, json!({"event": "turn", "prompt": "Use the new form", "agent": []}));
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    rig.emit(&id, json!({"event": "text", "text": "Right"}));
    until("the order", || {
        (texts(&rig.detail(&id)) == ["Fix the login page", "Looking", "Use the new form", "Right"]).then_some(())
    });
    assert_eq!(rig.detail(&id).thread.status, Status::Working);
    assert_eq!(rig.detail(&id).queued, [""; 0]);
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
fn after_a_stop_the_queue_waits_until_the_user_goes_on() {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, "second", false);
    send(&rig, &id, "third", false);
    rig.call(ThreadCall::Stop { thread: id.clone() });
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "cancelled"}));
    until("idle", || (rig.detail(&id).thread.status == Status::Idle).then_some(()));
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
