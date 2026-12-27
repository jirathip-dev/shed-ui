use serde_json::json;
use shed_client::proto::{Method, Provider};
use shed_ui_core::{LimitCall, Status, Thread, ThreadCall};
use shed_ui_service::now;

use crate::rig::{Rig, rig, texts, until};

const GO_ON: &str = "Continue where you left off.";

pub fn knows(rig: &Rig, limited_until: Option<u64>) {
    let provider = Provider {
        agent: "claude".into(),
        ..Provider::default()
    };
    rig.shed.answer(
        Method::Agents,
        json!([{"id": "claude-acp", "name": "Claude", "source": "built-in", "provider": provider, "installed": null}]),
    );
    let mut account = json!({"provider": "claude", "name": "default"});
    account["limited_until"] = json!(limited_until);
    rig.shed.answer(Method::AccountLs, json!([account]));
}

fn thread(rig: &Rig, id: &str) -> Thread {
    rig.session.store().thread(id).unwrap().clone()
}

fn stopped(rig: &Rig, id: &str, prompt: &str, resets: bool) {
    rig.emit(id, json!({"event": "turn", "prompt": prompt, "agent": []}));
    rig.emit(
        id,
        json!({"event": "reply", "text": "You hit your limit", "stop_reason": "rate_limited"}),
    );
    until("the limit", || {
        let limit = thread(rig, id).limit?;
        (limit.resets.is_some() == resets).then_some(())
    });
}

fn started(rig: &Rig) -> String {
    let id = rig.start(&rig.project(false), false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    id
}

#[test]
fn a_thread_waits_for_its_limit_and_then_goes_on() {
    let rig = rig();
    let reset = now() + 600;
    knows(&rig, Some(reset));
    let id = started(&rig);
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    rig.call(ThreadCall::Send {
        thread: id.clone(),
        text: "And the logout page".into(),
        files: Vec::new(),
        now: false,
    });
    rig.emit(
        &id,
        json!({"event": "reply", "text": "No", "stop_reason": "rate_limited"}),
    );
    until("the reset", || {
        (thread(&rig, &id).limit?.resets == Some(reset)).then_some(())
    });
    assert_eq!(rig.detail(&id).queued, ["And the logout page"]);
    rig.hub.mind_limits(reset + 1);
    assert_eq!(rig.prompts().len(), 1);
    let resume = true;
    rig.call(LimitCall::AtReset {
        thread: id.clone(),
        resume,
    });
    rig.hub.mind_limits(reset - 1);
    assert_eq!(thread(&rig, &id).limit.unwrap().resume, Some(reset));
    rig.hub.mind_limits(reset);
    until("going on", || (rig.prompts().len() == 2).then_some(()));
    assert!(thread(&rig, &id).limit.is_none());
    assert_eq!(texts(&rig.detail(&id)).last().unwrap(), GO_ON);
    rig.emit(&id, json!({"event": "turn", "prompt": GO_ON, "agent": []}));
    rig.emit(
        &id,
        json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
    );
    until("what waited", || (rig.prompts().len() == 3).then_some(()));
}

#[test]
fn an_attempt_the_agent_refuses_is_made_again_until_it_is_cancelled() {
    let rig = rig();
    let reset = now() + 5;
    knows(&rig, Some(reset));
    rig.act(
        "threads.rules",
        &[
            ("settle_days", "0"),
            ("archive_days", "0"),
            ("clean_days", "0"),
            ("resume", "true"),
            ("snooze", "true"),
        ],
    )
    .unwrap();
    let id = started(&rig);
    stopped(&rig, &id, "Fix the login page", true);
    assert_eq!(thread(&rig, &id).snoozed, Some(reset));
    knows(&rig, None);
    rig.hub.mind_limits(reset);
    until("going on", || (rig.prompts().len() == 2).then_some(()));
    assert_eq!(thread(&rig, &id).snoozed, None);
    stopped(&rig, &id, GO_ON, false);
    let next = until("the next attempt", || thread(&rig, &id).limit?.resume);
    assert!((now() + 60..=now() + 120).contains(&next));
    let resume = false;
    rig.call(LimitCall::AtReset {
        thread: id.clone(),
        resume,
    });
    rig.hub.mind_limits(next);
    assert_eq!(thread(&rig, &id).status, Status::Idle);
    assert_eq!(rig.prompts().len(), 2);
}
