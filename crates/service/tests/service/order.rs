use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Status, ThreadCall};

use crate::answers::Answer::{Done, Refused};
use crate::answers::{at_once, ends, error, given, goes_after};
use crate::control::done;
use crate::late::{is, steers};
use crate::outside::{call, enter};
use crate::over::{queued, tell};
use crate::own::Agent;
use crate::queue::{send, working};
use crate::rig::{Rig, allow, rig, until};
use crate::schedules::{joining, save};
use crate::stops::asks;

const FIRST: &str = "The hall is done";
const OTHER: &str = "From somebody else";
const SECOND: &str = "Now the roof";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hold {
    Refusal,
    Stop,
    Limit,
}

fn holds(rig: &Rig, id: &str, hold: Hold) {
    match hold {
        Hold::Refusal => {
            rig.shed.fail(Method::Send, error(Refused));
            ends(rig, id);
            is(rig, id, Status::Failed);
            rig.shed.answer(Method::Send, json!({}));
        }
        Hold::Stop => {
            asks(rig, id, false, Done, || {});
            tell(
                rig,
                id,
                json!({"event": "reply", "text": "", "stop_reason": "cancelled"}),
            );
            is(rig, id, Status::Idle);
        }
        Hold::Limit => {
            tell(
                rig,
                id,
                json!({"event": "reply", "text": "", "stop_reason": "rate_limited"}),
            );
            is(rig, id, Status::Idle);
        }
    }
}

fn thread(rig: &Rig) -> (String, Agent) {
    let id = working(rig);
    let other = done(rig);
    let agent = Agent::of(rig, &other);
    (id, agent)
}

fn says(agent: &Agent, id: &str, text: &str) {
    let (fine, said) = agent.call("thread_send", &json!({"thread": id, "text": text}));
    assert!(fine, "{said}");
}

fn both_go(rig: &Rig, id: &str, before: usize) {
    until("both", || (given(rig, SECOND) == 1).then_some(()));
    let last = rig.told(id).pop().unwrap();
    let places = (last.find(FIRST), last.find(SECOND));
    assert!(places.0.is_some() && places.0 < places.1, "{last}");
    assert_eq!((given(rig, FIRST), queued(rig, id)), (before + 1, vec![]));
    rig.turn(id, &last, "Done");
    is(rig, id, Status::Idle);
}

fn send_from_another(rig: &Rig, id: &str) {
    says(&Agent::of(rig, &done(rig)), id, OTHER);
    until("the other one", || (given(rig, OTHER) == 1).then_some(()));
}

fn stays_in_order((hold, by_an_app): (Hold, bool)) {
    let rig = rig();
    let (id, agent) = thread(&rig);
    let token = by_an_app.then(|| enter(&rig, "full"));
    let sends = |text: &str| match &token {
        Some(token) => drop(call(&rig, token, "thread_send", &json!({"thread": id, "text": text})).unwrap()),
        None => says(&agent, &id, text),
    };
    sends(FIRST);
    assert_eq!(queued(&rig, &id), [FIRST]);
    holds(&rig, &id, hold);
    let before = given(&rig, FIRST);
    sends(SECOND);
    if hold != Hold::Limit {
        let waits = queued(&rig, &id);
        assert!(
            waits[0].ends_with(FIRST) && waits[1..] == [SECOND],
            "{hold:?} {waits:?}"
        );
        assert_eq!((given(&rig, FIRST), given(&rig, SECOND)), (before, 0), "{hold:?}");
        let shown = rig.hub.world().thread(&id).unwrap().clone();
        assert!(shown.error.is_some() || shown.unsent.is_some(), "{hold:?}");
        rig.call(ThreadCall::Resume { thread: id.clone() });
    }
    if hold == Hold::Limit && !by_an_app {
        return both_go(&rig, &id, before);
    }
    until("the first one", || (given(&rig, FIRST) == before + 1).then_some(()));
    assert_eq!((queued(&rig, &id), given(&rig, SECOND)), (vec![SECOND.into()], 0));
    rig.turn(&id, FIRST, "Fine");
    goes_after(&rig, &id, SECOND);
    is(&rig, &id, Status::Idle);
    assert_eq!(queued(&rig, &id), [""; 0]);
}

#[test]
fn a_later_message_of_an_agent_or_an_app_goes_after_the_one_that_waits() {
    let all = [Hold::Refusal, Hold::Stop, Hold::Limit].map(|hold| [(hold, false), (hold, true)]);
    at_once(&all.concat(), stays_in_order);
}

#[test]
fn what_comes_during_a_turn_does_not_pass_what_its_sender_said_before() {
    let rig = rig();
    let (id, agent) = thread(&rig);
    let other = Agent::of(&rig, &done(&rig));
    says(&agent, &id, FIRST);
    holds(&rig, &id, Hold::Stop);
    says(&other, &id, "From somebody else");
    until("the other one", || {
        (given(&rig, "From somebody else") == 1).then_some(())
    });
    says(&agent, &id, SECOND);
    rig.turn(&id, OTHER, "Fine");
    is(&rig, &id, Status::Idle);
    until("the reason", || rig.hub.world().thread(&id).unwrap().unsent);
    assert_eq!(queued(&rig, &id), [FIRST, SECOND]);
    assert_eq!((given(&rig, FIRST), given(&rig, SECOND)), (0, 0));
    send(&rig, &id, "Go on, all of you", false);
    goes_after(&rig, &id, "Go on, all of you");
    both_go(&rig, &id, 0);
}

#[test]
fn the_later_message_goes_by_itself_once_the_person_removes_the_one_before_it() {
    for during in [false, true] {
        let rig = rig();
        let (id, agent) = thread(&rig);
        says(&agent, &id, FIRST);
        holds(&rig, &id, Hold::Stop);
        if during {
            send_from_another(&rig, &id);
        }
        says(&agent, &id, SECOND);
        if during {
            rig.turn(&id, OTHER, "Fine");
            is(&rig, &id, Status::Idle);
        }
        let (thread, index) = (id.clone(), 0);
        rig.call(ThreadCall::Unqueue {
            thread,
            index,
            key: None,
        });
        goes_after(&rig, &id, SECOND);
        is(&rig, &id, Status::Idle);
        assert_eq!((queued(&rig, &id), given(&rig, FIRST)), (vec![], 0), "{during}");
    }
}

#[test]
fn a_task_does_not_pass_its_own_prompt_that_waits() {
    for joins in [false, true] {
        let rig = rig();
        let id = working(&rig);
        steers(&rig, &id);
        let one = [("to", "one"), ("thread", id.as_str())];
        let task = if joins { joining(&rig, &id) } else { save(&rig, &one) };
        rig.hub
            .edit(&id, |r| {
                r.held.resize_with(1, Default::default);
                (r.held[0].text, r.held[0].by) = (FIRST.into(), Some(format!("task {task}")));
            })
            .unwrap();
        rig.act("schedule.run", &[("id", &task)]).unwrap();
        assert_eq!(queued(&rig, &id), [FIRST, "Look for news"], "{joins}");
        assert!(rig.hub.world().live(&id).unwrap().record.joining.is_empty(), "{joins}");
        assert!(rig.prompts().iter().all(|p| !p.contains("Look for news")), "{joins}");
    }
}

#[test]
fn the_first_message_of_a_thread_has_its_sender_too() {
    for by_an_app in [true, false] {
        let rig = rig();
        let agent = Agent::of(&rig, &done(&rig));
        let token = enter(&rig, "full");
        let call = |tool: &str, given: serde_json::Value| {
            if by_an_app {
                return call(&rig, &token, tool, &given).unwrap()["thread"].to_string();
            }
            let (fine, said) = agent.call(tool, &given);
            assert!(fine, "{said}");
            said
        };
        rig.shed.fail(Method::Send, error(Refused));
        let said = call("thread_start", json!({"prompt": FIRST, "project": "repo"}));
        let threads = rig.hub.snapshot().threads;
        let id = threads.into_iter().find(|t| said.contains(&t.id)).unwrap().id;
        rig.call(ThreadCall::Open { thread: id.clone() });
        is(&rig, &id, Status::Failed);
        rig.shed.answer(Method::Send, json!({}));
        call("thread_send", json!({"thread": id, "text": SECOND}));
        assert_eq!(
            (queued(&rig, &id), given(&rig, SECOND)),
            (vec![FIRST.into(), SECOND.into()], 0)
        );
        rig.call(ThreadCall::Resume { thread: id.clone() });
        until("the first one", || (given(&rig, FIRST) == 2).then_some(()));
        rig.turn(&id, FIRST, "Fine");
        goes_after(&rig, &id, SECOND);
    }
}

fn cannot_start(by_a_task: bool) {
    let rig = rig();
    let (id, agent) = thread(&rig);
    steers(&rig, &id);
    let task = joining(&rig, &id);
    if by_a_task {
        rig.hub
            .edit(&id, |r| {
                r.held.resize_with(1, Default::default);
                (r.held[0].text, r.held[0].by) = (FIRST.into(), Some(format!("task {task}")));
            })
            .unwrap();
    } else {
        says(&agent, &id, FIRST);
    }
    let second = if by_a_task { "Look for news" } else { SECOND };
    let disk = if by_a_task {
        rig.shed.hold(Method::Get, None);
        std::thread::scope(|scope| {
            let run = scope.spawn(|| rig.act("schedule.run", &[("id", &task)]));
            until("its look for a place", || {
                (rig.hub.world().live(&id).unwrap().entering == 1).then_some(())
            });
            holds(&rig, &id, Hold::Limit);
            let disk = rig.refuse("INSERT ON items");
            rig.shed.release(Method::Get, None);
            run.join().unwrap().unwrap();
            disk
        })
    } else {
        holds(&rig, &id, Hold::Limit);
        let disk = rig.refuse("INSERT ON items");
        says(&agent, &id, second);
        disk
    };
    until("the failure", || {
        let log = format!("{:?}", rig.page("log").blocks);
        log.contains("A message did not go and waits again").then_some(())
    });
    let waits = queued(&rig, &id);
    assert_eq!(waits.len(), if by_a_task { 2 } else { 1 }, "{waits:?}");
    assert!([FIRST, second].iter().all(|text| waits.concat().contains(text)));
    until("the reason", || {
        let shown = rig.session.store().thread(&id).unwrap().held_up();
        shown.filter(|(why, _)| *why == "A message waits for you")
    });
    assert_eq!(rig.detail(&id).queued, waits);
    allow(&disk);
    rig.hub.send_left();
    assert_eq!((given(&rig, FIRST), given(&rig, second)), (0, 0));
    rig.call(ThreadCall::Resume { thread: id.clone() });
    if !by_a_task {
        return both_go(&rig, &id, 0);
    }
    goes_after(&rig, &id, FIRST);
    goes_after(&rig, &id, second);
    is(&rig, &id, Status::Idle);
    assert_eq!(queued(&rig, &id), [""; 0]);
}

#[test]
fn a_message_that_is_saved_counts_as_taken_and_shows_that_the_one_before_it_cannot_start() {
    at_once(&[false, true], cannot_start);
}
