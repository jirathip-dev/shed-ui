use std::sync::Arc;

use crate::control::{LATE, control, done, fails, forgets};
use crate::doubt::{status, times};
use crate::heard;
use crate::queue::send;
use crate::rig::{Rig, kept, opened, plain, rig, texts, until};
use crate::turns::{idle, sent};
use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Status, ThreadCall};
use shed_ui_service::now;

fn other_agent(rig: &Rig, id: &str) {
    rig.call(ThreadCall::SetAgent {
        thread: id.into(),
        agent: "codex-acp".into(),
        model: None,
    });
}

pub fn unanswered(rig: &Rig, id: &str, text: &str) -> String {
    rig.shed.hang_up(Method::Send);
    send(rig, id, text, false);
    let whole = until("the doubt", || {
        let record = rig.hub.world().live(id).unwrap().record.clone();
        let doubt = record.doubt.filter(|_| !record.thread.status.busy());
        doubt.and_then(|o| o.text)
    });
    rig.shed.answer(Method::Send, json!({}));
    whole
}

pub fn turns_up(rig: &Rig, id: &str, whole: &str) {
    rig.emit(id, json!({"event": "turn", "prompt": whole, "agent": []}));
    until("the older one", || {
        rig.hub.world().live(id).unwrap().record.joining.first().map(drop)
    });
}

fn queued(rig: &Rig, id: &str) -> Vec<String> {
    rig.hub.world().live(id).unwrap().record.queued()
}

fn shows(rig: &Rig, id: &str, text: &str, often: usize) {
    until("the timeline of the app", || {
        (times(&texts(&rig.detail(id)), text) == often).then_some(())
    });
}

fn ends_before_it_goes(rig: &Rig, id: &str, older: &str, next: impl FnOnce()) {
    let launching = Arc::clone(&rig.hub.world().live(id).unwrap().launching);
    let launch = launching.lock().unwrap();
    let idle = Arc::strong_count(&launching);
    next();
    until("its launch", || (Arc::strong_count(&launching) > idle).then_some(()));
    turns_up(rig, id, older);
    rig.shed.with(|w| w.exit(&format!("ui-{id}"), 1)).unwrap();
    until("the end", || {
        let record = rig.hub.world().live(id).unwrap().record.clone();
        (record.joining.is_empty() && !record.thread.status.busy()).then_some(())
    });
    drop(launch);
    until("the end of its launch", || {
        (Arc::strong_count(&launching) == idle).then_some(())
    });
}

#[test]
fn a_message_on_its_way_waits_for_the_older_one_that_turns_up_before_it() {
    for ending in ["it goes", "it is refused", "the service stops"] {
        let rig = rig();
        let id = rig.start(&rig.project(false), false).id;
        let record = |hub: &shed_ui_service::Hub| hub.world().live(&id).unwrap().record.clone();
        until("the receipt", || record(&rig.hub).out.filter(|o| o.handed).map(drop));
        rig.hub
            .edit(&id, |r| {
                let mut old = r.out.take().unwrap();
                old.handed = false;
                r.held.push(old.prompt.clone());
                (r.doubt, r.thread.status) = (Some(old), Status::Idle);
            })
            .unwrap();
        other_agent(&rig, &id);
        rig.shed.hold(Method::Send, None);
        send(&rig, &id, "And the roof", false);
        let whole = until("the handover", || record(&rig.hub).out.and_then(|o| o.text));
        rig.emit(
            &id,
            json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
        );
        until("the older one", || record(&rig.hub).joining.first().map(drop));
        let now = record(&rig.hub);
        assert_eq!((now.thread.status, now.carry.is_some()), (Status::Working, true));
        let data = kept(&rig);
        if ending == "it is refused" {
            rig.shed
                .fail(Method::Send, RpcError::new(ErrorCode::SpawnFailed, "the agent is gone"));
        }
        rig.shed.release(Method::Send, None);
        let done = json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"});
        if ending == "it goes" {
            until("the receipt", || record(&rig.hub).joining[0].handed.then_some(()));
            assert_eq!(record(&rig.hub).carry, None);
            rig.emit(&id, done.clone());
            until("the end of the older one", || record(&rig.hub).end.map(drop));
            rig.emit(&id, json!({"event": "turn", "prompt": whole, "agent": []}));
            rig.emit(&id, done);
            until("the end", || (status(&rig, &id) == Status::Idle).then_some(()));
            shows(&rig, &id, "And the roof", 1);
            assert_eq!(record(&rig.hub).queued(), [""; 0]);
            continue;
        }
        let stopped = (ending == "the service stops").then(|| opened(&rig.shed, &data, 1).unwrap());
        let hub = stopped.as_ref().unwrap_or(&rig.hub);
        until("the queue", || (record(hub).queued() == ["And the roof"]).then_some(()));
        assert!(
            record(hub).carry.is_some() && record(hub).joining.is_empty(),
            "{ending}"
        );
        shows(&rig, &id, "Fix the login page", 2);
        if stopped.is_none() {
            rig.emit(&id, done);
            until("the end", || (status(&rig, &id) == Status::Idle).then_some(()));
            shows(&rig, &id, "And the roof", 0);
        }
    }
}

#[test]
fn a_message_that_was_sent_without_an_answer_and_comes_late_takes_nothing_of_the_next_one() {
    for lost in [false, true] {
        let rig = rig();
        let id = idle(&rig);
        let record = |hub: &shed_ui_service::Hub| hub.world().live(&id).unwrap().record.clone();
        unanswered(&rig, &id, "And the hall");
        shows(&rig, &id, "And the hall", 1);
        rig.shed.hold(Method::Send, None);
        send(&rig, &id, "And the roof", false);
        until("the handover", || record(&rig.hub).out.and_then(|o| o.text));
        rig.emit(&id, json!({"event": "turn", "prompt": "And the hall", "agent": []}));
        until("the older one", || record(&rig.hub).joining.first().map(drop));
        assert_eq!(status(&rig, &id), Status::Working);
        let done = json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"});
        if lost {
            rig.shed.hang_up(Method::Send);
        }
        rig.shed.release(Method::Send, None);
        if lost {
            until("the queue", || {
                (record(&rig.hub).queued() == ["And the roof"]).then_some(())
            });
        } else {
            until("the receipt", || record(&rig.hub).joining[0].handed.then_some(()));
        }
        rig.emit(&id, done.clone());
        rig.emit(&id, json!({"event": "turn", "prompt": "And the roof", "agent": []}));
        rig.emit(&id, done);
        until("the end", || {
            let record = record(&rig.hub);
            let none = record.held.is_empty() && record.joining.is_empty() && record.doubt.is_none();
            (none && record.thread.status == Status::Idle).then_some(())
        });
        shows(&rig, &id, "And the hall", 1);
        shows(&rig, &id, "And the roof", 1);
        assert_eq!(sent(&rig, "And the roof"), 1, "{lost}");
    }
}

#[test]
fn a_message_that_waits_again_as_the_agent_ends_does_not_go_by_itself_too() {
    let rig = rig();
    let id = idle(&rig);
    let older = unanswered(&rig, &id, "And the hall");
    ends_before_it_goes(&rig, &id, &older, || send(&rig, &id, "And the roof", false));
    let waits = queued(&rig, &id);
    assert_eq!(
        (sent(&rig, "And the roof"), waits.join(", ").as_str()),
        (0, "And the roof")
    );
    rig.call(ThreadCall::Resume { thread: id.clone() });
    until("the prompt", || (sent(&rig, "And the roof") == 1).then_some(()));
    assert_eq!(queued(&rig, &id), [""; 0]);
}

#[test]
fn news_that_did_not_go_before_the_agent_ended_goes_once_later() {
    let rig = rig();
    let id = control(&rig);
    let other = done(&rig);
    forgets(&rig);
    let older = unanswered(&rig, &id, "And the hall");
    fails(&rig, &other);
    ends_before_it_goes(&rig, &id, &older, || rig.hub.mind_control(now() + LATE));
    assert_eq!(heard::sent(&rig).len(), 0);
    rig.hub.mind_control(now() + 3 * LATE);
    until("the news", || (heard::sent(&rig).len() == 1).then_some(()));
}

#[test]
fn a_conversation_is_not_told_again_when_the_older_message_with_it_turns_up_meanwhile() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    rig.finish(&id, "Fix the login page", "It needs a label");
    other_agent(&rig, &id);
    let older = unanswered(&rig, &id, "And the hall");
    assert!(older.contains("It needs a label"));
    let looks = |holds: bool| {
        rig.shed.handle(Method::Get, move |w, p| {
            if holds {
                w.hold(Method::Get, None);
            }
            w.terminal(p["name"].as_str().unwrap()).map(|t| json!(t))
        });
    };
    let gets = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
    let before = gets();
    looks(true);
    send(&rig, &id, "And the roof", false);
    until("the second look at the agent", || (gets() > before + 1).then_some(()));
    turns_up(&rig, &id, &older);
    looks(false);
    rig.shed.release(Method::Get, None);
    let next = until("the prompt", || {
        let all = rig.prompts();
        all.iter().map(|p| plain(p)).find(|p| p.contains("And the roof"))
    });
    assert!(!next.contains("It needs a label"), "{next}");
}
