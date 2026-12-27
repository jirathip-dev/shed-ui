use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::{LimitCall, Status, ThreadCall};
use shed_ui_service::{Hub, now};

use crate::late::{deaf, end, fate, heard, holds, is, kills, late_message, once_each, steer_id, steers};
use crate::queue::{cancelled, send, working};
use crate::rig::{Rig, kept, rig, rows, serve, texts, until};
use crate::turns::sent;

pub const B: &str = "Use the new form";
pub const GO_ON: &str = "Continue where you left off.";
const LOOK: usize = 5;
pub const NEARLY: u64 = 115;

pub fn passes(hub: &Arc<Hub>, from: u64, secs: u64) -> u64 {
    passes_after(hub, 0, from, secs)
}

pub fn passes_after(hub: &Arc<Hub>, slept: u64, from: u64, secs: u64) -> u64 {
    for at in (from..=from + secs).step_by(LOOK) {
        assert_eq!(hub.mind_open(at + slept, at), 0, "stopped after {} s", at - from);
    }
    from + secs
}

pub fn tell(rig: &Rig, id: &str, news: Value) {
    let before = heard(rig, id);
    rig.emit(id, news);
    until("the news", || (heard(rig, id) > before).then_some(()));
}

pub fn begins(rig: &Rig, id: &str, prompt: &str) {
    tell(rig, id, json!({"event": "turn", "prompt": prompt, "agent": []}));
}

pub fn exits(rig: &Rig, id: &str, code: i32) {
    rig.shed.with(|w| w.exit(&format!("ui-{id}"), code)).unwrap();
}

pub fn queued(rig: &Rig, id: &str) -> Vec<String> {
    rig.hub.world().live(id).unwrap().record.queued()
}

pub fn says(rig: &Rig, id: &str, what: &str) -> usize {
    let mut world = rig.hub.world();
    let items = world.fold(id).unwrap().items.clone();
    let notes = items
        .iter()
        .filter(|i| matches!(&i.body, shed_ui_core::Body::Note { text } if text.contains(what)));
    notes.count()
}

pub fn open(rig: &Rig) -> (String, String) {
    let id = working(rig);
    steers(rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(rig, &id, B, true);
    send(rig, &id, "second", false);
    send(rig, &id, "third", false);
    let steer = steer_id(rig, B);
    (id, steer)
}

fn waits_for_the_person(rig: &Rig, id: &str) {
    until("the message", || (queued(rig, id).first()? == B).then_some(()));
    assert_eq!(
        says(rig, id, "The agent may not have got \u{201c}Use the new form\u{201d}"),
        1
    );
    assert_eq!(sent(rig, B), 1);
}

#[test]
fn a_message_that_joined_leaves_the_turn_as_it_was() {
    let rig = rig();
    let (id, steer) = open(&rig);
    fate(&rig, &id, &steer, "joined");
    is(&rig, &id, Status::Working);
    holds(&rig, &id);
    end(&rig, &id);
    once_each(&rig, &id);
}

#[test]
fn a_message_that_failed_waits_for_the_person_and_the_next_one_goes() {
    for after in [false, true] {
        let rig = rig();
        let (id, steer) = open(&rig);
        if after {
            tell(
                &rig,
                &id,
                json!({"event": "reply", "text": "", "stop_reason": "end_turn"}),
            );
        }
        fate(&rig, &id, &steer, "failed");
        if !after {
            is(&rig, &id, Status::Working);
            assert_eq!(sent(&rig, "second"), 0);
            end(&rig, &id);
        }
        until("the second", || (sent(&rig, "second") == 1).then_some(()));
        assert_eq!(queued(&rig, &id), [B, "third"]);
        rig.turn(&id, "second", "Done");
        until("the third", || (sent(&rig, "third") == 1).then_some(()));
        rig.finish(&id, "third", "Done too");
        assert_eq!((queued(&rig, &id), sent(&rig, B)), (vec![B.to_owned()], 1));
        rig.call(ThreadCall::Resume { thread: id.clone() });
        until("the message", || (sent(&rig, B) == 2).then_some(()));
    }
}

#[test]
fn an_agent_that_is_gone_leaves_its_message_to_the_person_and_the_next_one_goes() {
    for (after, code) in [(false, 0), (false, 1), (true, 0), (true, 1)] {
        let rig = rig();
        let (id, _) = open(&rig);
        if after {
            tell(
                &rig,
                &id,
                json!({"event": "reply", "text": "", "stop_reason": "end_turn"}),
            );
        }
        exits(&rig, &id, code);
        until("the second", || (sent(&rig, "second") == 1).then_some(()));
        waits_for_the_person(&rig, &id);
        assert_eq!(queued(&rig, &id), [B, "third"]);
    }
}

#[test]
fn a_stop_while_a_message_is_open_stops_the_agent_and_everything_waits_for_the_person() {
    for after in [false, true] {
        let rig = rig();
        let (id, _) = open(&rig);
        if after {
            tell(
                &rig,
                &id,
                json!({"event": "reply", "text": "", "stop_reason": "end_turn"}),
            );
        }
        rig.call(ThreadCall::Stop { thread: id.clone() });
        is(&rig, &id, Status::Idle);
        waits_for_the_person(&rig, &id);
        assert_eq!((kills(&rig), cancelled(&rig)), (1, false));
        assert_eq!(says(&rig, &id, "in the background ended with it"), 1);
        rig.hub.send_left();
        assert!(!rig.hub.send_due(&id).unwrap());
        assert_eq!(queued(&rig, &id), [B, "second", "third"]);
        assert_eq!(sent(&rig, "second"), 0);
        rig.call(ThreadCall::Resume { thread: id.clone() });
        until("the message", || (sent(&rig, B) == 2).then_some(()));
    }
}

#[test]
fn a_stop_that_shed_refuses_changes_nothing() {
    let rig = rig();
    let (id, steer) = open(&rig);
    let deaf = deaf(&rig);
    assert!(rig.hub.stop(&id).is_err());
    is(&rig, &id, Status::Working);
    fate(&rig, &id, &steer, "joined");
    deaf.store(false, Ordering::SeqCst);
    exits(&rig, &id, 0);
    is(&rig, &id, Status::Idle);
    assert_eq!(says(&rig, &id, "in the background"), 0);
}

#[test]
fn after_two_minutes_of_silence_the_agent_is_stopped_and_the_next_one_goes() {
    let rig = rig();
    let (id, _) = late_message(&rig);
    let start = now();
    let at = passes(&rig.hub, start, NEARLY);
    holds(&rig, &id);
    assert_eq!(kills(&rig), 0);
    assert_eq!(rig.hub.mind_open(at + 5, at + 5), 1);
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
    waits_for_the_person(&rig, &id);
    assert_eq!((queued(&rig, &id), kills(&rig)), (vec![B.into(), "third".into()], 1));
    assert_eq!(says(&rig, &id, "in the background ended with it"), 1);
}

#[test]
fn a_silent_agent_that_shed_could_not_stop_is_stopped_two_minutes_later() {
    let rig = rig();
    let (id, _) = late_message(&rig);
    let deaf = deaf(&rig);
    let at = passes(&rig.hub, now(), NEARLY) + 5;
    assert_eq!(rig.hub.mind_open(at, at), 1);
    until("the first try", || (kills(&rig) == 1).then_some(()));
    until("the refusal", || {
        let said = rig.hub.world().live(&id).unwrap().record.farewell.clone();
        said.is_none().then_some(())
    });
    deaf.store(false, Ordering::SeqCst);
    let at = passes(&rig.hub, at + 5, NEARLY);
    holds(&rig, &id);
    assert_eq!(rig.hub.mind_open(at + 5, at + 5), 1);
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
    assert_eq!(kills(&rig), 2);
}

#[test]
fn every_sign_of_shed_starts_the_two_minutes_again() {
    let signs = [
        json!({"event": "phase", "phase": "spawned", "at_ms": 1}),
        json!({"event": "phase", "phase": "ready", "at_ms": 2}),
        json!({"event": "account", "account": "spare", "was": "default", "why": "owner"}),
        json!({"event": "session", "id": "s1", "models": [], "modes": [], "commands": []}),
    ];
    let rig = rig();
    let (id, steer) = late_message(&rig);
    let mut at = now();
    for sign in signs {
        at = passes(&rig.hub, at, NEARLY);
        tell(&rig, &id, sign);
    }
    passes(&rig.hub, at, NEARLY);
    assert_eq!(kills(&rig), 0);
    fate(&rig, &id, &steer, "new_turn");
    passes(&rig.hub, at, NEARLY);
    begins(&rig, &id, B);
    passes(&rig.hub, at, 600);
    assert_eq!(kills(&rig), 0);
    end(&rig, &id);
    once_each(&rig, &id);
}

#[test]
fn news_that_says_nothing_about_the_agent_does_not_start_the_two_minutes_again() {
    let rig = rig();
    let (id, _) = late_message(&rig);
    let at = passes(&rig.hub, now(), NEARLY);
    tell(
        &rig,
        &id,
        json!({"event": "state", "state": "running", "note": "running: sleep 600 (2m)"}),
    );
    assert_eq!(rig.hub.mind_open(at + 5, at + 5), 1);
    until("the stop", || (kills(&rig) == 1).then_some(()));
}

#[test]
fn an_agent_that_is_still_loading_is_never_stopped_but_the_thread_says_so_once() {
    let rig = rig();
    let (id, steer) = late_message(&rig);
    tell(&rig, &id, json!({"event": "phase", "phase": "spawned", "at_ms": 1}));
    let at = passes(&rig.hub, now(), NEARLY);
    assert_eq!(says(&rig, &id, "still loading"), 0);
    let at = passes(&rig.hub, at + 5, 3_600);
    assert_eq!((says(&rig, &id, "still loading"), kills(&rig)), (1, 0));
    holds(&rig, &id);
    is(&rig, &id, Status::Working);
    tell(&rig, &id, json!({"event": "phase", "phase": "ready", "at_ms": 2}));
    passes(&rig.hub, at, NEARLY);
    assert_eq!(kills(&rig), 0);
    fate(&rig, &id, &steer, "joined");
    once_each(&rig, &id);
}

#[test]
fn an_agent_that_began_a_turn_is_no_longer_loading() {
    let rig = rig();
    let (id, _) = late_message(&rig);
    tell(&rig, &id, json!({"event": "phase", "phase": "spawned", "at_ms": 1}));
    begins(&rig, &id, "Go on with your work");
    end(&rig, &id);
    until("the end", || rig.hub.world().live(&id).unwrap().record.end.map(drop));
    let at = passes(&rig.hub, now(), NEARLY);
    assert_eq!(says(&rig, &id, "still loading"), 0);
    assert_eq!(rig.hub.mind_open(at + 5, at + 5), 1);
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
}

#[test]
fn time_that_the_computer_slept_does_not_count() {
    let rig = rig();
    let (id, _) = late_message(&rig);
    let start = now();
    passes(&rig.hub, start, 0);
    passes_after(&rig.hub, 9_000, start, 0);
    passes_after(&rig.hub, 9_000, start + 5, 100);
    holds(&rig, &id);
    assert_eq!(kills(&rig), 0);
}

#[test]
fn a_second_message_gets_two_minutes_of_its_own() {
    let rig = rig();
    let (id, steer) = late_message(&rig);
    let at = passes(&rig.hub, now(), NEARLY);
    fate(&rig, &id, &steer, "joined");
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
    begins(&rig, &id, "second");
    send(&rig, &id, "And the hall", true);
    until("the message", || (sent(&rig, "And the hall") == 1).then_some(()));
    tell(
        &rig,
        &id,
        json!({"event": "reply", "text": "", "stop_reason": "end_turn"}),
    );
    let at = passes(&rig.hub, at + 5, NEARLY);
    assert_eq!((queued(&rig, &id), kills(&rig)), (vec!["third".into()], 0));
    assert_eq!(rig.hub.mind_open(at + 5, at + 5), 1);
    until("the third", || (sent(&rig, "third") == 1).then_some(()));
}

#[test]
fn a_message_that_shed_never_confirmed_counts_as_open_and_is_not_sent_again() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, "second", false);
    rig.shed.hold(Method::Send, None);
    std::thread::scope(|scope| {
        let handing = scope.spawn(|| rig.hub.call(now_send(&id), "local"));
        until("the message", || (sent(&rig, B) == 1).then_some(()));
        tell(
            &rig,
            &id,
            json!({"event": "reply", "text": "", "stop_reason": "end_turn"}),
        );
        let at = passes(&rig.hub, now(), NEARLY);
        assert_eq!(rig.hub.mind_open(at + 5, at + 5), 1);
        until("the stop", || (kills(&rig) == 1).then_some(()));
        waits_for_the_person(&rig, &id);
        rig.shed.release(Method::Send, None);
        assert!(handing.join().unwrap().is_ok());
    });
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
    assert_eq!((queued(&rig, &id), sent(&rig, B)), (vec![B.to_owned()], 1));
}

fn now_send(id: &str) -> ThreadCall {
    ThreadCall::Send {
        thread: id.into(),
        text: B.into(),
        files: Vec::new(),
        now: true,
    }
}

#[test]
fn a_late_answer_after_a_long_wait_takes_nothing_from_the_next_one() {
    for told_first in [false, true] {
        let rig = rig();
        let (id, steer) = late_message(&rig);
        let start = now();
        if told_first {
            fate(&rig, &id, &steer, "new_turn");
        }
        passes(&rig.hub, start, 30);
        holds(&rig, &id);
        if !told_first {
            fate(&rig, &id, &steer, "new_turn");
        }
        begins(&rig, &id, B);
        is(&rig, &id, Status::Working);
        holds(&rig, &id);
        exits(&rig, &id, 0);
        once_each(&rig, &id);
    }
}

#[test]
fn two_messages_that_came_too_late_both_have_their_turn_before_the_next_one() {
    let rig = rig();
    let (id, first) = open(&rig);
    send(&rig, &id, "And the hall", true);
    until("the message", || (sent(&rig, "And the hall") == 1).then_some(()));
    let hall = steer_id(&rig, "And the hall");
    tell(
        &rig,
        &id,
        json!({"event": "reply", "text": "", "stop_reason": "end_turn"}),
    );
    for (text, steer) in [(B, &first), ("And the hall", &hall)] {
        tell(
            &rig,
            &id,
            json!({"event": "steer", "prompt": text, "id": steer, "outcome": "new_turn"}),
        );
        begins(&rig, &id, text);
    }
    tell(
        &rig,
        &id,
        json!({"event": "reply", "text": "One", "stop_reason": "end_turn"}),
    );
    is(&rig, &id, Status::Working);
    holds(&rig, &id);
    end(&rig, &id);
    once_each(&rig, &id);
    let said = texts(&rig.detail(&id));
    assert_eq!(said.iter().filter(|t| *t == "And the hall").count(), 1, "{said:?}");
}

#[test]
fn a_turn_that_shed_starts_itself_keeps_the_message_open() {
    let rig = rig();
    let (id, steer) = late_message(&rig);
    begins(&rig, &id, "Go on with your work");
    passes(&rig.hub, now(), 600);
    assert_eq!(kills(&rig), 0);
    fate(&rig, &id, &steer, "new_turn");
    begins(&rig, &id, B);
    end(&rig, &id);
    end(&rig, &id);
    once_each(&rig, &id);
}

#[test]
fn an_open_message_is_still_open_after_a_restart_of_the_service() {
    for told_first in [false, true] {
        let rig = rig();
        let (id, steer) = late_message(&rig);
        if told_first {
            fate(&rig, &id, &steer, "new_turn");
        }
        let (hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
        assert_eq!(hub.world().thread(&id).unwrap().status, Status::Working);
        assert!(!hub.send_due(&id).unwrap());
        rig.hub.edit(&id, |r| r.held.clear()).unwrap();
        passes(&hub, now(), NEARLY);
        assert_eq!(kills(&rig), 0);
        if !told_first {
            rig.emit(
                &id,
                json!({"event": "steer", "prompt": B, "id": steer, "outcome": "new_turn"}),
            );
        }
        rig.turn(&id, B, "It is new");
        until("the second", || (sent(&rig, "second") == 1).then_some(()));
        session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
        let said = texts(&session.store().details[&id]);
        assert_eq!(said.iter().filter(|t| *t == B).count(), 1, "{said:?}");
    }
}

#[test]
fn a_waiting_message_that_is_hurried_while_one_is_open_goes_first_and_stops_nothing() {
    let rig = rig();
    let (id, steer) = late_message(&rig);
    rig.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 1,
    });
    assert_eq!(
        (queued(&rig, &id), cancelled(&rig)),
        (vec!["third".into(), "second".into()], false)
    );
    assert_eq!(kills(&rig), 0);
    fate(&rig, &id, &steer, "joined");
    until("the third", || (sent(&rig, "third") == 1).then_some(()));
    assert_eq!(sent(&rig, "second"), 0);
}

#[test]
fn a_limit_shows_when_the_turn_is_over_and_the_agent_is_told_once_to_go_on() {
    let rig = rig();
    let (id, steer) = open(&rig);
    let ends = json!({"event": "reply", "text": "You hit your limit", "stop_reason": "rate_limited"});
    tell(&rig, &id, ends);
    assert_eq!(rig.hub.world().thread(&id).unwrap().limit, None);
    let resumes = |at| {
        let thread = id.clone();
        rig.hub
            .edit(&thread, |r| r.thread.limit.iter_mut().for_each(|l| l.resume = Some(at)))
            .unwrap();
    };
    let at = now();
    for look in [at, at + 5] {
        resumes(at);
        rig.hub.mind_limits(look);
    }
    holds(&rig, &id);
    fate(&rig, &id, &steer, "joined");
    until("the limit", || rig.hub.world().thread(&id).unwrap().limit.clone());
    resumes(at);
    for look in [at + 10, at + 15] {
        rig.hub.mind_limits(look);
    }
    until("going on", || (sent(&rig, GO_ON) == 1).then_some(()));
    assert_eq!(
        (queued(&rig, &id), sent(&rig, "second")),
        (vec!["second".into(), "third".into()], 0)
    );
    rig.turn(&id, GO_ON, "Going on");
    once_each(&rig, &id);
    assert_eq!(sent(&rig, GO_ON), 1);
    assert!(rig.session.call(LimitCall::Resume { thread: id }).is_err());
}

pub fn steps(rig: &Rig) -> (String, String) {
    let project = rig.project(false);
    let form = [
        ("name", "Ship"),
        ("project", project.id.as_str()),
        ("steps", "Plan it\n---\nsecond"),
    ];
    let made = rig.act("workflow.save", &form).unwrap();
    let flow = made.place.unwrap().replace("workflow/", "");
    let run = rig.act("workflow.run", &[("id", &flow)]).unwrap().place.unwrap();
    until("the first prompt", || (rig.prompts().len() == 1).then_some(()));
    let id = until("the thread", || {
        rig.session.store().snapshot.threads.first().map(|t| t.id.clone())
    });
    rig.call(ThreadCall::Open { thread: id.clone() });
    begins(rig, &id, "Plan it");
    steers(rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    (run, id)
}

pub fn stands(rig: &Rig, run: &str) -> String {
    rig.hub.step_runs();
    rows(&rig.page(run))[0].tags[0].text.clone()
}

#[test]
fn a_written_step_goes_out_when_the_turn_before_it_is_over_and_counts_when_it_ran() {
    let rig = rig();
    let (run, id) = steps(&rig);
    send(&rig, &id, B, true);
    let steer = steer_id(&rig, B);
    let running = stands(&rig, &run);
    tell(
        &rig,
        &id,
        json!({"event": "reply", "text": "The plan", "stop_reason": "end_turn"}),
    );
    assert_eq!(
        (stands(&rig, &run), stands(&rig, &run)),
        (running.clone(), running.clone())
    );
    assert_eq!(sent(&rig, "second"), 0);
    fate(&rig, &id, &steer, "joined");
    until("the second step", || (sent(&rig, "second") == 1).then_some(()));
    assert_eq!(stands(&rig, &run), running);
    rig.finish(&id, "second", "Done");
    until("the end", || (stands(&rig, &run) == "Done").then_some(()));
    assert_eq!(sent(&rig, "second"), 1);
}

#[test]
fn a_written_step_that_still_waits_in_the_queue_does_not_count() {
    let rig = rig();
    let (run, id) = steps(&rig);
    let name = rig.hub.world().live(&id).unwrap().record.on.clone();
    assert!(name.is_some());
    let waiting = json!([{"text": "Plan it", "files": [], "by_hand": true, "once": name}]);
    let waiting = serde_json::from_value(waiting).unwrap();
    rig.hub.edit(&id, |r| r.held = waiting).unwrap();
    let running = stands(&rig, &run);
    end(&rig, &id);
    is(&rig, &id, Status::Idle);
    assert_eq!((stands(&rig, &run), sent(&rig, "second")), (running, 0));
    rig.call(ThreadCall::Resume { thread: id.clone() });
    until("the step", || (sent(&rig, "Plan it") == 2).then_some(()));
    rig.turn(&id, "Plan it", "The plan");
    until("the second step", || (sent(&rig, "second") == 1).then_some(()));
}
