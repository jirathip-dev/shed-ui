use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Status, ThreadCall};

use crate::answers::Answer::{Done, Refused};
use crate::answers::{error, given, goes_after};
use crate::control::done;
use crate::late::is;
use crate::outside::{call, enter};
use crate::over::{queued, tell};
use crate::own::Agent;
use crate::queue::{send, working};
use crate::rig::{Rig, kept, plain, rig, serve, until};
use crate::stops::asks;

fn says(agent: &Agent, id: &str, text: &str) -> String {
    let (fine, said) = agent.call("thread_send", &json!({"thread": id, "text": text}));
    assert!(fine, "{said}");
    said
}

fn next(rig: &Rig, id: &str, text: &str) -> String {
    until(text, || (given(rig, text) == 1).then_some(()));
    rig.told(id).pop().unwrap()
}

fn ends(rig: &Rig, id: &str) {
    rig.emit(id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
}

#[test]
fn what_agents_sent_during_a_turn_arrives_together_with_its_senders() {
    let rig = rig();
    let id = working(&rig);
    let others = [done(&rig), done(&rig)];
    let [one, two] = others.each_ref().map(|other| Agent::of(&rig, other));
    assert_eq!(
        says(&one, &id, "Build it"),
        "Sent. It waits there until that agent can read it"
    );
    says(&two, &id, "The key is blue");
    let said = says(&one, &id, "Rather wait");
    assert_eq!(said, "Sent. 2 messages of yours wait there now");
    ends(&rig, &id);
    let told = next(&rig, &id, "Build it");
    let places = ["Build it", "The key is blue", "Rather wait"].map(|text| told.find(text));
    assert!(places.iter().all(Option::is_some) && places.is_sorted(), "{told}");
    let named = others
        .each_ref()
        .map(|other| told.matches(&format!("(thread {other})")).count());
    assert_eq!(named, [2, 1], "{told}");
    assert_eq!(queued(&rig, &id), [""; 0]);
    rig.turn(&id, &told, "Fine");
    is(&rig, &id, Status::Idle);
    assert_eq!((given(&rig, "Build it"), given(&rig, "Rather wait")), (1, 1));
    assert_eq!(says(&one, &id, "Alone"), "Sent");
    assert_eq!(plain(&next(&rig, &id, "Alone")), "Alone");
}

#[test]
fn a_single_message_names_its_sender_and_one_that_the_person_hurries_changes_no_order() {
    let rig = rig();
    let id = working(&rig);
    let other = done(&rig);
    let agent = Agent::of(&rig, &other);
    says(&agent, &id, "Build it");
    ends(&rig, &id);
    let told = plain(&next(&rig, &id, "Build it"));
    let named = told.contains(&format!("(thread {other})"));
    assert!(named && !told.contains("the oldest first"), "{told}");
    rig.emit(&id, json!({"event": "turn", "prompt": told, "agent": []}));
    is(&rig, &id, Status::Working);
    says(&agent, &id, "Older");
    says(&agent, &id, "Newer");
    let key = Some(rig.hub.world().live(&id).unwrap().record.held[1].key);
    let (thread, index) = (id.clone(), 1);
    rig.call(ThreadCall::Hurry { thread, index, key });
    ends(&rig, &id);
    let told = next(&rig, &id, "Newer");
    assert!(
        told.contains("Older") && told.find("Older") < told.find("Newer"),
        "{told}"
    );
}

#[test]
fn messages_that_went_together_and_were_refused_wait_as_one_also_after_a_restart() {
    let rig = rig();
    let id = working(&rig);
    let [one, two] = [done(&rig), done(&rig)].map(|other| Agent::of(&rig, &other));
    says(&one, &id, "One");
    says(&two, &id, "Two");
    rig.shed.fail(Method::Send, error(Refused));
    ends(&rig, &id);
    is(&rig, &id, Status::Failed);
    rig.shed.answer(Method::Send, json!({}));
    says(&two, &id, "Three");
    says(&one, &id, "Four");
    let holds = |waits: &[String]| {
        let later = ["Three".to_owned(), "Four".to_owned()];
        assert_eq!((waits.len(), &waits[1..]), (3, &later[..]));
        assert!(waits[0].contains("One") && waits[0].contains("Two"), "{waits:?}");
    };
    holds(&queued(&rig, &id));
    let (again, ..) = serve(&rig.shed, &kept(&rig));
    again.send_left();
    holds(&again.world().live(&id).unwrap().record.queued());
    assert_eq!((given(&rig, "Three"), given(&rig, "Four")), (0, 0));
}

#[test]
fn what_a_person_or_an_app_sent_goes_alone() {
    let rig = rig();
    let id = working(&rig);
    let agent = Agent::of(&rig, &done(&rig));
    let token = enter(&rig, "full");
    says(&agent, &id, "One");
    send(&rig, &id, "From the person", false);
    call(
        &rig,
        &token,
        "thread_send",
        &json!({"thread": id, "text": "From the app"}),
    )
    .unwrap();
    says(&agent, &id, "Two");
    assert_eq!(queued(&rig, &id).len(), 4);
    ends(&rig, &id);
    let told = next(&rig, &id, "Two");
    assert!(told.contains("One") && !told.contains("From the"), "{told}");
    assert_eq!(queued(&rig, &id), ["From the person", "From the app"]);
    rig.turn(&id, &told, "Fine");
    goes_after(&rig, &id, "From the person");
    goes_after(&rig, &id, "From the app");
    is(&rig, &id, Status::Idle);
}

#[test]
fn nothing_goes_together_that_a_stop_holds() {
    let rig = rig();
    let id = working(&rig);
    let [one, two] = [done(&rig), done(&rig)].map(|other| Agent::of(&rig, &other));
    says(&one, &id, "One");
    says(&two, &id, "Two");
    asks(&rig, &id, false, Done, || {});
    tell(
        &rig,
        &id,
        json!({"event": "reply", "text": "", "stop_reason": "cancelled"}),
    );
    is(&rig, &id, Status::Idle);
    rig.hub.send_left();
    assert_eq!(queued(&rig, &id), ["One", "Two"]);
    assert_eq!((given(&rig, "One"), given(&rig, "Two")), (0, 0));
    rig.call(ThreadCall::Resume { thread: id.clone() });
    goes_after(&rig, &id, "One");
    goes_after(&rig, &id, "Two");
}
