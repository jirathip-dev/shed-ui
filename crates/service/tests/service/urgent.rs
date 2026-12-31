use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Status, ThreadCall};

use crate::answers::Answer::Done;
use crate::answers::{at_once, given, goes_after};
use crate::control::{control, done};
use crate::late::{end, fate, handed, is, steer_id, steers};
use crate::over::{begins, exits, queued, tell};
use crate::own::Agent;
use crate::queue::{send, working};
use crate::rig::{Rig, kept, rig, serve, until};
use crate::stops::asks;

const JOINED: &str = "Sent. It went into the running turn";
const WAITS: &str = "Sent. It waits there until that agent can read it";

fn presses(agent: &Agent, id: &str, text: &str) -> String {
    let (fine, said) = agent.call("thread_send", &json!({"thread": id, "text": text, "urgent": true}));
    assert!(fine, "{said}");
    said
}

fn steered(rig: &Rig, text: &str) -> Vec<String> {
    let seen = rig.shed.seen().into_iter();
    let sent = seen.filter(|(m, p)| *m == Method::Send && p["steer"] == json!(true));
    let texts = sent.map(|(_, p)| p["text"].as_str().unwrap().to_owned());
    texts.filter(|t| t.contains(text)).collect()
}

fn ends(rig: &Rig, id: &str, why: &str) {
    tell(rig, id, json!({"event": "reply", "text": "", "stop_reason": why}));
}

fn led(rig: &Rig, takes: bool) -> (String, String, Agent) {
    let id = working(rig);
    if takes {
        steers(rig, &id);
    }
    let lead = control(rig);
    rig.shed.answer(Method::Send, json!({}));
    let agent = Agent::of(rig, &lead);
    (id, lead, agent)
}

#[test]
fn an_urgent_message_of_the_control_thread_goes_into_the_running_turn_three_times() {
    let rig = rig();
    let (id, lead, agent) = led(&rig, true);
    assert_eq!(presses(&agent, &id, "Hold on"), JOINED);
    let told = steered(&rig, "Hold on");
    assert!(
        told.len() == 1 && told[0].contains(&format!("(thread {lead})")),
        "{told:?}"
    );
    assert_eq!(["Two", "Three"].map(|text| presses(&agent, &id, text)), [JOINED; 2]);
    assert_eq!(presses(&agent, &id, "Four"), WAITS);
    assert_eq!(
        (steered(&rig, "Four").len(), queued(&rig, &id)),
        (0, vec!["Four".into()])
    );
    let saved = serde_json::to_value(&rig.hub.world().live(&id).unwrap().record).unwrap();
    assert_eq!(saved["urged"]["by"].as_array().map(Vec::len), Some(3));
}

#[test]
fn an_urgent_message_starts_and_joins_nothing_after_a_stop() {
    let rig = rig();
    let (id, _, agent) = led(&rig, true);
    asks(&rig, &id, false, Done, || {
        assert_eq!(presses(&agent, &id, "Hold on"), WAITS);
    });
    ends(&rig, &id, "cancelled");
    is(&rig, &id, Status::Idle);
    rig.hub.send_left();
    assert_eq!(queued(&rig, &id), ["Hold on"]);
    assert_eq!((given(&rig, "Hold on"), steered(&rig, "Hold on").len()), (0, 0));
}

#[test]
fn an_urgent_message_does_not_pass_an_older_one_of_its_sender() {
    let rig = rig();
    let (id, _, agent) = led(&rig, true);
    let first = agent.call("thread_send", &json!({"thread": id, "text": "First"}));
    assert_eq!(first, (true, WAITS.into()));
    let said = presses(&agent, &id, "Second");
    assert!(said.starts_with("Sent. 2 messages of yours wait there"), "{said}");
    assert_eq!((queued(&rig, &id).len(), steered(&rig, "Second").len()), (2, 0));
}

#[test]
fn an_agent_that_takes_nothing_into_its_turn_gets_it_afterwards() {
    let rig = rig();
    let (id, _, agent) = led(&rig, false);
    assert_eq!(presses(&agent, &id, "Hold on"), WAITS);
    ends(&rig, &id, "end_turn");
    goes_after(&rig, &id, "Hold on");
    is(&rig, &id, Status::Idle);
    assert_eq!((steered(&rig, "Hold on").len(), queued(&rig, &id)), (0, vec![]));
}

#[test]
fn a_strange_thread_sends_an_ordinary_message_and_is_told_so() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    let strange = done(&rig);
    send(&rig, &strange, "Look around", false);
    until("the turn", || (given(&rig, "Look around") == 1).then_some(()));
    begins(&rig, &strange, "Look around");
    let stranger = Agent::of(&rig, &strange);
    let said = presses(&stranger, &id, "Look here");
    assert!(
        said.starts_with(WAITS) && said.contains("It is not urgent there"),
        "{said}"
    );
    assert_eq!((steered(&rig, "Look here").len(), queued(&rig, &id).len()), (0, 1));
    let asks = json!({"thread": id, "text": "And here", "urgent": true, "wait": true});
    let waits = |said: (bool, String)| said.0 && said.1.contains("It is not urgent there");
    let heard = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| stranger.call("thread_send", &asks));
        until("the message", || (queued(&rig, &id).len() == 2).then_some(()));
        rig.hub.edit(&id, |r| r.held.clear()).unwrap();
        end(&rig, &id);
        waiting.join().unwrap()
    });
    assert!(waits(heard.clone()), "{heard:?}");
}

fn press_each_other(tool: &str) {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    let above = Agent::of(&rig, &id);
    let (fine, said) = above.call(tool, &json!({"prompt": "Look", "project": "repo", "wait": false}));
    assert!(fine, "{said}");
    let mut threads = rig.hub.snapshot().threads.into_iter();
    let helper = threads.find(|t| said.contains(&t.id)).unwrap().id;
    rig.call(ThreadCall::Open { thread: helper.clone() });
    handed(&rig, &helper, "Look");
    rig.emit(&helper, json!({"event": "turn", "prompt": "Look", "agent": []}));
    is(&rig, &helper, Status::Working);
    steers(&rig, &helper);
    rig.shed.answer(Method::Send, json!({}));
    assert_eq!(presses(&above, &helper, "Other folder"), JOINED, "{tool}");
    let back = presses(&Agent::of(&rig, &helper), &id, "The disk is full");
    assert_eq!(back, JOINED, "{tool}");
}

#[test]
fn an_agent_and_the_threads_it_started_may_press_each_other() {
    at_once(&["delegate", "thread_start"], press_each_other);
}

#[test]
fn the_next_turn_takes_urgent_messages_again() {
    let rig = rig();
    let (id, _, agent) = led(&rig, true);
    for text in ["One", "Two", "Three"] {
        assert_eq!(presses(&agent, &id, text), JOINED);
        fate(&rig, &id, &steer_id(&rig, text), "joined");
    }
    ends(&rig, &id, "end_turn");
    is(&rig, &id, Status::Idle);
    send(&rig, &id, "And now the hall", false);
    until("the next turn", || (given(&rig, "And now the hall") == 1).then_some(()));
    begins(&rig, &id, "And now the hall");
    assert_eq!(presses(&agent, &id, "Four"), JOINED);
}

#[test]
fn a_restart_neither_loses_an_urgent_message_nor_sends_it_twice() {
    for joined in [true, false] {
        let rig = rig();
        let (id, _, agent) = led(&rig, true);
        assert_eq!(presses(&agent, &id, "Hold on"), JOINED);
        let steer = steer_id(&rig, "Hold on");
        let (hub, ..) = serve(&rig.shed, &kept(&rig));
        rig.hub.edit(&id, |r| r.joining.clear()).unwrap();
        let outcome = if joined { "joined" } else { "failed" };
        rig.emit(
            &id,
            json!({"event": "steer", "prompt": "Hold on", "id": steer, "outcome": outcome}),
        );
        let record = || hub.world().live(&id).unwrap().record.clone();
        until("the outcome", || record().joining.is_empty().then_some(()));
        end(&rig, &id);
        until("the end", || (!record().thread.status.busy()).then_some(()));
        hub.send_left();
        assert_eq!((steered(&rig, "Hold on").len(), given(&rig, "Hold on")), (1, 0));
        let waits: Vec<bool> = record().held.iter().map(|h| h.by_hand).collect();
        assert_eq!(waits, if joined { vec![] } else { vec![true] });
    }
}

#[test]
fn who_is_no_control_thread_any_more_sends_an_ordinary_message() {
    let rig = rig();
    let (id, _, agent) = led(&rig, true);
    let other = done(&rig);
    let gets = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
    let before = gets();
    rig.shed.hold(Method::Get, None);
    let said = std::thread::scope(|scope| {
        let pressing = scope.spawn(|| presses(&agent, &id, "Hold on"));
        until("the look", || (gets() > before).then_some(()));
        rig.hub.edit(&other, |r| r.thread.control = true).unwrap();
        for thread in rig.hub.snapshot().threads.iter().filter(|t| t.id != other) {
            rig.hub.edit(&thread.id, |r| r.thread.control = false).unwrap();
        }
        rig.shed.release(Method::Get, None);
        pressing.join().unwrap()
    });
    assert!(
        said.starts_with(WAITS) && said.contains("It is not urgent there"),
        "{said}"
    );
    assert_eq!(
        (steered(&rig, "Hold on").len(), queued(&rig, &id)),
        (0, vec!["Hold on".into()])
    );
}

#[test]
fn a_sender_hears_when_the_agent_went_away_with_its_message() {
    let rig = rig();
    let (id, _, agent) = led(&rig, true);
    rig.shed.hold(Method::Send, None);
    let said = std::thread::scope(|scope| {
        let pressing = scope.spawn(|| presses(&agent, &id, "Hold on"));
        until("the message", || (steered(&rig, "Hold on").len() == 1).then_some(()));
        exits(&rig, &id, 1);
        until("the end", || {
            let record = rig.hub.world().live(&id).unwrap().record.clone();
            (record.joining.is_empty() && record.held.len() == 1).then_some(())
        });
        rig.shed.release(Method::Send, None);
        pressing.join().unwrap()
    });
    assert!(said.contains("may not have got it"), "{said}");
}

#[test]
fn a_sender_that_waits_hears_what_became_known_of_its_message_meanwhile() {
    let rig = rig();
    let (id, lead, agent) = led(&rig, true);
    send(&rig, &lead, "Look around", false);
    handed(&rig, &lead, "Look around");
    begins(&rig, &lead, "Look around");
    is(&rig, &lead, Status::Working);
    rig.shed.hang_up(Method::Send);
    let said = std::thread::scope(|scope| {
        let ask = json!({"thread": id, "text": "Hold on", "urgent": true, "wait": true});
        let agent = &agent;
        let pressing = scope.spawn(move || agent.call("thread_send", &ask));
        until("the message", || (steered(&rig, "Hold on").len() == 1).then_some(()));
        let steer = steer_id(&rig, "Hold on");
        fate(&rig, &id, &steer, "joined");
        end(&rig, &id);
        pressing.join().unwrap()
    });
    assert!(said.0 && !said.1.contains("not known"), "{}", said.1);
    is(&rig, &id, Status::Idle);
    begins(&rig, &id, "And the footer?");
    let said = presses(&agent, &id, "Hold on again");
    assert!(said.contains("not known"), "{said}");
}

#[test]
fn a_message_that_shed_refuses_is_not_counted() {
    let rig = rig();
    let (id, _, agent) = led(&rig, true);
    let refused = RpcError::new(ErrorCode::SpawnFailed, "the agent is gone");
    rig.shed.fail(Method::Send, refused);
    let ask = json!({"thread": id, "text": "Hold on", "urgent": true});
    for _ in 0..3 {
        assert!(!agent.call("thread_send", &ask).0);
    }
    rig.shed.answer(Method::Send, json!({}));
    assert_eq!(presses(&agent, &id, "Hold on now"), JOINED);
}

#[test]
fn a_helper_of_an_older_service_may_still_be_pressed() {
    let rig = rig();
    let (id, _, _) = led(&rig, true);
    let above = done(&rig);
    let agent = Agent::of(&rig, &above);
    let handed = |task: bool| {
        let parent = Some(above.clone());
        rig.hub
            .edit(&id, |r| {
                (r.thread.task, r.thread.parent, r.starter) = (task, parent, None);
            })
            .unwrap();
    };
    handed(false);
    assert!(presses(&agent, &id, "One").contains("It is not urgent there"));
    rig.hub.edit(&id, |r| r.held.clear()).unwrap();
    handed(true);
    assert_eq!(presses(&agent, &id, "Two"), JOINED);
}
