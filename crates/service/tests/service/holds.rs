use std::sync::Arc;

use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::{LimitCall, Status, ThreadCall};
use shed_ui_service::{Hub, now};

use crate::answers::Answer::{self, Done, Gone, Nothing, Refused};
use crate::answers::{at_once, ends, error, given, goes_after, joins};
use crate::late::{is, steer_id, steers};
use crate::over::{B, GO_ON, queued, tell};
use crate::queue::{send, working};
use crate::rig::{Rig, kept, rig, serve, until};
use crate::schedules::joining;
use crate::stops::asks;
use crate::turns::idle;

const C: &str = "later";
const D: &str = "Look for news";

fn comes_by_itself(rig: &Rig, id: &str, times: usize) {
    rig.hub.send_itself(id, D).unwrap();
    until("what came by itself", || (given(rig, D) == times).then_some(()));
    rig.turn(id, D, "Done");
    is(rig, id, Status::Idle);
    rig.hub.send_left();
    assert_eq!((given(rig, C), queued(rig, id)), (0, vec![C.into()]));
    assert!(!rig.hub.working(id).unwrap());
}

#[test]
fn a_thread_with_nothing_but_held_messages_does_not_count_as_working() {
    let rig = rig();
    let id = idle(&rig);
    asks(&rig, &id, false, Refused, || {
        rig.hub.send_itself(&id, D).unwrap();
        assert!(rig.hub.working(&id).unwrap());
        rig.hub.edit(&id, |r| r.held[0].rests = true).unwrap();
        assert!(!rig.hub.working(&id).unwrap());
    });
    rig.hub.send_left();
    assert_eq!((given(&rig, D), queued(&rig, &id)), (0, vec![D.into()]));
}

fn as_an_older_service_left_it(rig: &Rig, id: &str, change: impl FnOnce(&mut Value)) -> Arc<Hub> {
    let data = kept(rig);
    let disk = rusqlite::Connection::open(data.join("shed-ui.sqlite")).unwrap();
    let read = |r: &rusqlite::Row<'_>| r.get::<_, String>(0);
    let json = disk.query_row("SELECT json FROM threads WHERE id = ?1", [id], read);
    let mut record: Value = serde_json::from_str(&json.unwrap()).unwrap();
    for held in record["held"].as_array_mut().unwrap() {
        let held = held.as_object_mut().unwrap();
        held.retain(|key, _| ["text", "files"].contains(&key.as_str()));
    }
    change(&mut record);
    let args = [&record.to_string(), id];
    disk.execute("UPDATE threads SET json = ?1 WHERE id = ?2", args)
        .unwrap();
    serve(&rig.shed, &data).0
}

#[test]
fn a_queue_that_an_older_service_left_after_a_stop_waits_for_the_person() {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, C, false);
    asks(&rig, &id, false, Done, || {});
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    let hub = as_an_older_service_left_it(&rig, &id, |record| {
        assert_eq!(record["due"], false);
        record["parked"] = false.into();
        record["halted"] = false.into();
    });
    hub.send_itself(&id, D).unwrap();
    until("the news", || (given(&rig, D) == 1).then_some(()));
    rig.turn(&id, D, "Done");
    let status = || hub.world().thread(&id).unwrap().status;
    until("the end", || (status() == Status::Idle).then_some(()));
    hub.send_left();
    assert_eq!((status(), given(&rig, C)), (Status::Idle, 0));
}

#[test]
fn a_time_that_the_person_chose_in_an_older_service_still_counts() {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, C, false);
    let limit = json!({"event": "reply", "text": "No", "stop_reason": "rate_limited"});
    tell(&rig, &id, limit);
    let at = now();
    let hub = as_an_older_service_left_it(&rig, &id, |record| {
        record["parked"] = true.into();
        record["thread"]["limit"] = json!({"since": at, "resets": at, "resume": at});
    });
    hub.mind_limits(at + 5);
    until("going on", || (given(&rig, GO_ON) == 1).then_some(()));
}

#[test]
fn of_two_prompts_with_the_same_words_the_chosen_one_goes_and_the_other_stays() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, B, true);
    let steer = steer_id(&rig, B);
    let failed = json!({"event": "steer", "prompt": B, "id": steer, "outcome": "failed"});
    tell(&rig, &id, failed);
    send(&rig, &id, B, false);
    let held = || rig.hub.world().live(&id).unwrap().record.held.clone();
    let both = held();
    assert_eq!([both[0].by_hand, both[1].by_hand], [true, false]);
    rig.shed.handle(Method::Send, |_, p| {
        if p["steer"] == json!(true) {
            return Err(error(Gone));
        }
        Ok(json!({}))
    });
    let (thread, index) = (id.clone(), 1);
    rig.call(ThreadCall::Hurry {
        thread,
        index,
        key: None,
    });
    assert_eq!(held(), both[..1]);
    goes_after(&rig, &id, B);
    is(&rig, &id, Status::Idle);
    rig.hub.send_left();
    assert_eq!((given(&rig, B), held()), (1, both[..1].to_vec()));
}

#[test]
fn a_message_that_came_back_is_not_sent_by_whoever_asked_before_it_went() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, B, false);
    let held = || rig.hub.world().live(&id).unwrap().record.held.clone();
    let asked_by_another_app = held().remove(0);
    let (thread, index) = (id.clone(), 0);
    rig.call(ThreadCall::Hurry {
        thread,
        index,
        key: None,
    });
    assert_eq!(held(), []);
    rig.shed.with(|w| w.exit(&format!("ui-{id}"), 0)).unwrap();
    until("the message", || (held().len() == 1).then_some(()));
    assert!(held()[0].by_hand);
    let sent = given(&rig, B);
    assert!(rig.hub.send_waiting(&id, Some(&asked_by_another_app)).is_err());
    assert_eq!((given(&rig, B), held().len()), (sent, 1));
    let (thread, index) = (id.clone(), 0);
    rig.call(ThreadCall::Hurry {
        thread,
        index,
        key: None,
    });
    assert_eq!(held(), []);
}

fn stays_stopped((answer, resumes): (Answer, bool)) {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, C, false);
    asks(&rig, &id, false, answer, || {});
    if answer != Gone {
        ends(&rig, &id);
    }
    is(&rig, &id, Status::Idle);
    comes_by_itself(&rig, &id, 1);
    comes_by_itself(&rig, &id, 2);
    let (again, ..) = serve(&rig.shed, &kept(&rig));
    assert_eq!(again.world().live(&id).unwrap().record.first_free(), None);
    assert!(rig.hub.world().live(&id).unwrap().record.parked);
    if resumes {
        rig.call(ThreadCall::Resume { thread: id.clone() });
    } else {
        send(&rig, &id, B, false);
        goes_after(&rig, &id, B);
    }
    goes_after(&rig, &id, C);
    is(&rig, &id, Status::Idle);
    assert_eq!(queued(&rig, &id), [""; 0]);
}

#[test]
fn a_queue_that_the_person_stopped_waits_for_the_person_whatever_starts_by_itself() {
    let all = [Done, Gone, Nothing].map(|answer| [(answer, false), (answer, true)]);
    at_once(&all.concat(), stays_stopped);
}

#[test]
fn a_prompt_that_shed_did_not_take_waits_for_the_person_whatever_starts_by_itself() {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, C, false);
    rig.shed.fail(Method::Send, error(Refused));
    ends(&rig, &id);
    is(&rig, &id, Status::Failed);
    let before = given(&rig, C);
    rig.shed.answer(Method::Send, json!({}));
    rig.hub.send_itself(&id, D).unwrap();
    goes_after(&rig, &id, D);
    is(&rig, &id, Status::Idle);
    rig.hub.send_left();
    assert_eq!((given(&rig, C), queued(&rig, &id)), (before, vec![C.into()]));
}

#[test]
fn what_comes_by_itself_after_a_stop_goes_on_past_what_was_stopped() {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, C, false);
    asks(&rig, &id, false, Done, || {});
    rig.hub.send_itself(&id, D).unwrap();
    assert_eq!(queued(&rig, &id), [C, D]);
    ends(&rig, &id);
    goes_after(&rig, &id, D);
    is(&rig, &id, Status::Idle);
    assert_eq!((given(&rig, C), queued(&rig, &id)), (0, vec![C.into()]));
}

#[test]
fn a_task_that_joins_asks_nobody_while_a_stop_is_asked_even_when_the_agent_is_gone() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    let task = joining(&rig, &id);
    assert!(!asks(&rig, &id, false, Nothing, || {}));
    rig.shed.fail(Method::Get, error(Gone));
    let looks = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
    let before = looks();
    rig.act("schedule.run", &[("id", &task)]).unwrap();
    assert_eq!((looks(), queued(&rig, &id)), (before, vec![D.into()]));
    let status = || rig.hub.world().thread(&id).unwrap().status;
    assert_eq!((status(), given(&rig, D)), (Status::Working, 0));
    rig.hub.stop(&id).unwrap();
    is(&rig, &id, Status::Idle);
    rig.hub.send_left();
    assert_eq!((given(&rig, D), queued(&rig, &id)), (0, vec![D.into()]));
}

#[test]
fn a_stopped_thread_goes_on_at_the_reset_when_the_person_asks_for_it() {
    let rig = rig();
    let id = working(&rig);
    send(&rig, &id, C, false);
    let limit = json!({"event": "reply", "text": "No", "stop_reason": "rate_limited"});
    tell(&rig, &id, limit);
    let at = now();
    rig.hub
        .edit(&id, |r| r.thread.limit.iter_mut().for_each(|l| l.resets = Some(at)))
        .unwrap();
    asks(&rig, &id, false, Done, || {});
    let look = || {
        for later in [1, 5, 9] {
            rig.hub.mind_limits(at + later);
        }
    };
    look();
    assert_eq!(given(&rig, GO_ON), 0);
    let ask = |resume| {
        let thread = id.clone();
        rig.call(LimitCall::AtReset { thread, resume })
    };
    ask(false);
    look();
    assert_eq!(given(&rig, GO_ON), 0);
    ask(true);
    look();
    goes_after(&rig, &id, GO_ON);
    goes_after(&rig, &id, C);
    is(&rig, &id, Status::Idle);
}

#[test]
fn a_message_sent_while_a_stop_is_awaited_that_is_then_refused_joins_as_usual() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    send(&rig, &id, B, false);
    send(&rig, &id, C, false);
    let looks = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
    std::thread::scope(|scope| {
        let mut saying = None;
        asks(&rig, &id, false, Refused, || {
            let before = looks();
            rig.shed.hold(Method::Get, None);
            let (thread, index) = (id.clone(), 0);
            let hurry = ThreadCall::Hurry {
                thread,
                index,
                key: None,
            };
            saying = Some(scope.spawn(|| rig.hub.call(hurry, "local")));
            until("the look", || (looks() > before).then_some(()));
        });
        rig.shed.release(Method::Get, None);
        saying.unwrap().join().unwrap().unwrap();
    });
    assert_eq!(rig.hub.world().live(&id).unwrap().record.joining.len(), 1);
    ends(&rig, &id);
    joins(&rig, &id);
    goes_after(&rig, &id, C);
    is(&rig, &id, Status::Idle);
}
