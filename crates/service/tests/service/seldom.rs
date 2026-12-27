use std::sync::Arc;

use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Event, Limit, LimitCall, Status, ThreadCall};
use shed_ui_service::now;

use crate::flows::{body, listen, start, write};
use crate::late::{end, fate, is, kills, late_message, steer_id, steers};
use crate::limits::knows;
use crate::over::{B, GO_ON, NEARLY, begins, exits, open, passes, passes_after, queued, stands, steps, tell};
use crate::queue::{cancelled, send, working};
use crate::rig::{Rig, kept, rig, serve, until};
use crate::turns::{idle, sent};

fn alone(rig: &Rig) -> (String, String) {
    let id = working(rig);
    steers(rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(rig, &id, B, true);
    let steer = steer_id(rig, B);
    (id, steer)
}

fn refused() -> RpcError {
    RpcError::new(ErrorCode::SpawnFailed, "the agent is gone")
}

#[test]
fn a_message_with_the_words_of_a_step_does_not_hold_up_the_workflow() {
    let rig = rig();
    let (run, id) = steps(&rig);
    end(&rig, &id);
    until("the second step", || {
        rig.hub.step_runs();
        (sent(&rig, "second") == 1).then_some(())
    });
    begins(&rig, &id, "second");
    send(&rig, &id, "second", true);
    let steer = until("the message", || {
        (sent(&rig, "second") == 2).then(|| steer_id(&rig, "second"))
    });
    tell(
        &rig,
        &id,
        json!({"event": "steer", "prompt": "second", "id": steer, "outcome": "failed", "reason": "no"}),
    );
    assert_eq!(queued(&rig, &id), ["second"]);
    end(&rig, &id);
    until("the end", || (stands(&rig, &run) == "Done").then_some(()));
}

fn step_behind(rig: &Rig) -> (String, String) {
    let (run, id) = steps(rig);
    send(rig, &id, "From the person", false);
    end(rig, &id);
    until("the message", || (sent(rig, "From the person") == 1).then_some(()));
    begins(rig, &id, "From the person");
    until("the step", || {
        rig.hub.step_runs();
        (queued(rig, &id) == ["second"]).then_some(())
    });
    (run, id)
}

#[test]
fn a_written_step_that_shed_refused_waits_and_does_not_fail_its_workflow() {
    let rig = rig();
    let (run, id) = step_behind(&rig);
    let running = stands(&rig, &run);
    rig.shed.handle(Method::Send, |_, _| Err(refused()));
    end(&rig, &id);
    is(&rig, &id, Status::Failed);
    assert_eq!(
        (queued(&rig, &id), stands(&rig, &run)),
        (vec!["second".into()], running)
    );
    rig.shed.handle(Method::Send, |_, _| Ok(json!({})));
    rig.call(ThreadCall::Resume { thread: id.clone() });
    until("the second try", || (sent(&rig, "second") == 2).then_some(()));
    rig.turn(&id, "second", "Done");
    until("the end", || (stands(&rig, &run) == "Done").then_some(()));
}

#[test]
fn a_written_step_that_is_hurried_never_joins_the_turn_of_another_message() {
    let rig = rig();
    let (_run, id) = step_behind(&rig);
    rig.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 0,
    });
    assert_eq!((queued(&rig, &id), sent(&rig, "second")), (vec!["second".into()], 0));
    assert!(!cancelled(&rig));
    end(&rig, &id);
    until("the step", || (sent(&rig, "second") == 1).then_some(()));
}

#[test]
fn a_turn_with_a_message_in_it_ends_once_after_a_restart() {
    let rig = rig();
    let (id, steer) = open(&rig);
    fate(&rig, &id, &steer, "joined");
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    rig.hub.edit(&id, |r| r.held.clear()).unwrap();
    end(&rig, &id);
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
    assert_eq!(hub.world().live(&id).unwrap().record.queued(), ["third"]);
}

#[test]
fn two_late_turns_both_end_before_the_next_one_after_a_restart() {
    let rig = rig();
    let (id, first) = open(&rig);
    send(&rig, &id, "And the hall", true);
    let hall = steer_id(&rig, "And the hall");
    end(&rig, &id);
    for (text, steer) in [(B, &first), ("And the hall", &hall)] {
        tell(
            &rig,
            &id,
            json!({"event": "steer", "prompt": text, "id": steer, "outcome": "new_turn"}),
        );
        begins(&rig, &id, text);
    }
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    rig.hub.edit(&id, |r| r.held.clear()).unwrap();
    let heard = || hub.world().live(&id).unwrap().heard;
    let before = heard();
    end(&rig, &id);
    until("the first end", || (heard() > before).then_some(()));
    assert_eq!(hub.world().thread(&id).unwrap().status, Status::Working);
    assert_eq!(hub.world().live(&id).unwrap().record.queued(), ["second", "third"]);
    end(&rig, &id);
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
}

#[test]
fn a_message_that_is_still_on_its_way_cannot_reach_the_agent_that_comes_next() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, "second", false);
    let old = format!("ui-{id}");
    rig.shed.hold(Method::Send, None);
    std::thread::scope(|scope| {
        scope.spawn(|| send(&rig, &id, B, true));
        until("the message", || (sent(&rig, B) == 1).then_some(()));
        exits(&rig, &id, 1);
        let new = until("the next agent", || {
            let all = rig.shed.seen().into_iter();
            let mut runs = all.filter(|(m, _)| *m == Method::Run).skip(1);
            runs.next().map(|(_, p)| p["name"].clone())
        });
        assert_ne!(new, json!(old));
        rig.shed.release(Method::Send, None);
    });
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
    let names = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Send);
    let to: Vec<bool> = names.map(|(_, p)| p["name"] == json!(old)).collect();
    assert_eq!(to, [true, true, false]);
}

#[test]
fn an_agent_that_gives_a_sign_while_it_is_to_be_stopped_is_not_stopped() {
    let rig = rig();
    let (id, steer) = late_message(&rig);
    let at = passes(&rig.hub, now(), NEARLY);
    let gets = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
    let before = gets();
    rig.shed.hold(Method::Get, None);
    assert_eq!(rig.hub.mind_open(at + 5, at + 5), 1);
    until("the look", || (gets() > before).then_some(()));
    tell(&rig, &id, json!({"event": "phase", "phase": "spawned", "at_ms": 1}));
    rig.shed.release(Method::Get, None);
    let stopping = Arc::clone(&rig.hub.world().live(&id).unwrap().stopping);
    drop(stopping.lock().unwrap());
    assert_eq!(kills(&rig), 0);
    assert_eq!(rig.hub.world().live(&id).unwrap().record.farewell, None);
    fate(&rig, &id, &steer, "joined");
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
}

#[test]
fn the_two_minutes_start_again_after_sleep_and_after_a_lost_connection() {
    let rig = rig();
    let (id, _) = late_message(&rig);
    let at = passes(&rig.hub, now(), NEARLY);
    let at = passes_after(&rig.hub, 30, at + 5, NEARLY);
    let at = passes_after(&rig.hub, 3_630, at + 5, NEARLY);
    let signs = || rig.hub.world().live(&id).unwrap().signs;
    let before = signs();
    rig.shed.with(shed_client::fake::World::close_streams);
    until("the connection", || (signs() > before).then_some(()));
    let at = passes_after(&rig.hub, 3_630, at + 5, NEARLY);
    rig.hub.world().hears = false;
    let at = passes_after(&rig.hub, 3_630, at + 5, 600);
    rig.hub.world().hears = true;
    passes_after(&rig.hub, 3_630, at + 5, NEARLY);
    assert_eq!(kills(&rig), 0);
}

#[test]
fn a_refused_message_after_the_turn_ends_it_for_everyone_who_listens() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    rig.shed.hold(Method::Send, None);
    let mut news = std::thread::scope(|scope| {
        let handing = scope.spawn(|| {
            let call = ThreadCall::Send {
                thread: id.clone(),
                text: B.into(),
                files: Vec::new(),
                now: true,
            };
            rig.hub.call(call, "local")
        });
        until("the message", || (sent(&rig, B) == 1).then_some(()));
        end(&rig, &id);
        until("the end", || rig.hub.world().live(&id).unwrap().record.end.map(drop));
        let news = rig.hub.listen();
        rig.shed.fail(Method::Send, refused());
        rig.shed.release(Method::Send, None);
        assert!(handing.join().unwrap().is_err());
        news
    });
    let mut ends = 0;
    while let Ok((_, event)) = news.try_recv() {
        ends +=
            usize::from(matches!(event, Event::Thread { thread } if thread.id == id && thread.status == Status::Idle));
    }
    assert_eq!(ends, 1);
    let record = rig.hub.world().live(&id).unwrap().record.clone();
    assert_eq!((record.end, record.joining.len()), (None, 0));
}

fn limited(rig: &Rig, reset: u64) -> (String, String) {
    let rules = [
        ("settle_days", "0"),
        ("archive_days", "0"),
        ("clean_days", "0"),
        ("resume", "true"),
    ];
    rig.act("threads.rules", &rules).unwrap();
    knows(rig, Some(reset));
    let (id, steer) = alone(rig);
    send(rig, &id, "second", false);
    let ends = json!({"event": "reply", "text": "You hit your limit", "stop_reason": "rate_limited"});
    tell(rig, &id, ends);
    until("the reset", || rig.hub.world().live(&id).unwrap().record.resets);
    (id, steer)
}

#[test]
fn a_limit_that_resets_while_a_message_is_open_still_lets_the_thread_go_on() {
    let rig = rig();
    let reset = now() + 600;
    let (id, steer) = limited(&rig, reset);
    knows(&rig, None);
    rig.hub.mind_limits(reset);
    assert_eq!(sent(&rig, GO_ON), 0);
    fate(&rig, &id, &steer, "joined");
    until("the plan", || {
        rig.hub.world().thread(&id).unwrap().limit.as_ref()?.resume
    });
    rig.hub.mind_limits(reset);
    rig.hub.mind_limits(reset + 5);
    until("going on", || (sent(&rig, GO_ON) == 1).then_some(()));
    rig.turn(&id, GO_ON, "Going on");
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
    assert_eq!(sent(&rig, GO_ON), 1);
}

#[test]
fn nothing_goes_on_by_itself_after_a_stop_although_the_limit_resets() {
    let rig = rig();
    let reset = now() + 600;
    let (id, _) = limited(&rig, reset);
    rig.call(ThreadCall::Stop { thread: id.clone() });
    is(&rig, &id, Status::Idle);
    let (again, ..) = serve(&rig.shed, &kept(&rig));
    for hub in [&rig.hub, &again] {
        hub.learn_limit(&id);
        let limit = hub.world().thread(&id).unwrap().limit.clone().unwrap();
        assert_eq!((limit.resets, limit.resume), (Some(reset), None));
        hub.mind_limits(reset + 5);
        hub.mind_limits(reset + 10);
        hub.send_left();
        assert_eq!(hub.world().thread(&id).unwrap().status, Status::Idle);
        assert_eq!(hub.world().live(&id).unwrap().record.queued(), [B, "second"]);
    }
    assert_eq!(sent(&rig, GO_ON), 0);
    again.edit(&id, |r| r.held.clear()).unwrap();
    rig.call(LimitCall::Resume { thread: id.clone() });
    until("going on", || (sent(&rig, GO_ON) == 1).then_some(()));
    rig.turn(&id, GO_ON, "Going on");
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
    assert_eq!(queued(&rig, &id), [B]);
}

fn refused_stop(rig: &Rig, id: &str, meanwhile: impl FnOnce()) {
    rig.shed.hold(Method::Kill, None);
    std::thread::scope(|scope| {
        let stopping = scope.spawn(|| rig.hub.stop(id));
        until("the stop", || (kills(rig) == 1).then_some(()));
        meanwhile();
        rig.shed.fail(Method::Kill, refused());
        rig.shed.release(Method::Kill, None);
        assert!(stopping.join().unwrap().is_err());
    });
}

#[test]
fn a_turn_that_ends_while_its_stop_is_refused_is_over_as_usual() {
    let rig = rig();
    let (id, steer) = alone(&rig);
    refused_stop(&rig, &id, || {
        end(&rig, &id);
        until("the end", || rig.hub.world().live(&id).unwrap().record.end.map(drop));
    });
    assert!(rig.hub.world().live(&id).unwrap().record.end.is_some());
    is(&rig, &id, Status::Working);
    fate(&rig, &id, &steer, "joined");
    is(&rig, &id, Status::Idle);
}

#[test]
fn a_limit_is_kept_and_acted_on_when_its_stop_is_refused() {
    let rig = rig();
    let reset = now() + 600;
    let (id, steer) = limited(&rig, reset);
    refused_stop(&rig, &id, || {
        fate(&rig, &id, &steer, "joined");
        is(&rig, &id, Status::Idle);
        rig.hub.learn_limit(&id);
    });
    let limit = || rig.hub.world().thread(&id).unwrap().limit.clone().unwrap();
    rig.hub.mind_limits(now());
    until("the plan", || (limit().resume == Some(reset)).then_some(()));
}

#[test]
fn a_workflow_does_not_go_on_when_a_step_that_met_the_limit_is_stopped() {
    let rig = rig();
    listen(&rig, &rig.hub);
    rig.project(false);
    let code = body(
        "const a = await w.agent('first', { project: 'repo', brief: 'Look at it' });
         const b = await w.agent('next', { thread: a.thread, brief: 'Mend it' });
         return b.text;",
    );
    write(&rig, "mend", &code);
    let run = start(&rig, "mend");
    let id = until("the thread", || {
        rig.session.store().snapshot.threads.first().map(|t| t.id.clone())
    });
    until("the brief", || (sent(&rig, "Look at it") == 1).then_some(()));
    let brief = rig.prompts().pop().unwrap();
    rig.call(ThreadCall::Open { thread: id.clone() });
    begins(&rig, &id, &brief);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, B, true);
    steer_id(&rig, B);
    let ends = json!({"event": "reply", "text": "You hit your limit", "stop_reason": "rate_limited"});
    tell(&rig, &id, ends);
    rig.call(ThreadCall::Stop { thread: id.clone() });
    is(&rig, &id, Status::Idle);
    let record = rig.hub.world().live(&id).unwrap().record.clone();
    assert_eq!((record.spans.len(), record.thread.limit.is_some()), (0, true));
    rig.hub.move_flows();
    assert!(rig.hub.flow(&run).unwrap().state.live());
    assert_eq!((sent(&rig, "Mend it"), queued(&rig, &id)), (0, vec![B.into()]));
}

#[test]
fn a_reset_that_was_saved_but_not_planned_is_planned_after_a_restart() {
    let rig = rig();
    let reset = now() + 600;
    let (id, _) = limited(&rig, reset);
    rig.hub
        .edit(&id, |r| {
            r.joining.clear();
            (r.end, r.thread.status) = (None, Status::Idle);
            r.thread.limit = Some(Limit {
                since: 1,
                resets: r.resets,
                ..Limit::default()
            });
        })
        .unwrap();
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    knows(&rig, None);
    hub.mind_limits(now());
    let limit = hub.world().thread(&id).unwrap().limit.clone().unwrap();
    assert_eq!(limit.resume, Some(reset));
    assert_eq!(hub.world().live(&id).unwrap().record.resets, None);
}

#[test]
fn a_later_lookup_that_finds_nothing_does_not_forget_the_reset() {
    let rig = rig();
    let (id, _) = alone(&rig);
    let reset = now() + 600;
    knows(&rig, None);
    let ends = json!({"event": "reply", "text": "You hit your limit", "stop_reason": "rate_limited"});
    tell(&rig, &id, ends);
    let looks = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::AccountLs).count();
    let before = looks();
    rig.shed.hold(Method::AccountLs, None);
    std::thread::scope(|scope| {
        let look = scope.spawn(|| rig.hub.learn_limit(&id));
        until("the look", || (looks() > before).then_some(()));
        rig.hub.world().keep(&id, |r| r.resets = Some(reset)).unwrap();
        rig.shed.release(Method::AccountLs, None);
        look.join().unwrap();
    });
    assert_eq!(rig.hub.world().live(&id).unwrap().record.resets, Some(reset));
}

#[test]
fn a_waiting_message_goes_out_after_a_restart_although_the_last_turn_failed() {
    let rig = rig();
    let id = idle(&rig);
    let held = vec![serde_json::from_value(json!({"text": "second", "files": []})).unwrap()];
    rig.hub
        .edit(&id, |r| (r.thread.status, r.due, r.held) = (Status::Failed, true, held))
        .unwrap();
    let (_hub, _url, _session, _runtime) = serve(&rig.shed, &kept(&rig));
    until("the second", || (sent(&rig, "second") == 1).then_some(()));
}

#[test]
fn an_agent_that_is_gone_before_the_receipt_does_not_leave_its_thread_starting() {
    let rig = rig();
    let id = idle(&rig);
    rig.shed.hold(Method::Send, None);
    send(&rig, &id, "second", false);
    until("the prompt", || (sent(&rig, "second") == 1).then_some(()));
    exits(&rig, &id, 0);
    until("the exit", || rig.hub.world().live(&id).unwrap().missed.clone());
    is(&rig, &id, Status::Starting);
    rig.shed.release(Method::Send, None);
    is(&rig, &id, Status::Idle);
    assert_eq!((sent(&rig, "second"), queued(&rig, &id).len()), (1, 0));
}

#[test]
fn a_step_whose_agent_failed_before_the_receipt_fails_its_workflow() {
    for looks_again in [false, true] {
        let rig = rig();
        let (run, id) = steps(&rig);
        rig.shed.hold(Method::Send, None);
        end(&rig, &id);
        until("the second step", || {
            rig.hub.step_runs();
            (sent(&rig, "second") == 1).then_some(())
        });
        exits(&rig, &id, 1);
        until("the exit", || rig.hub.world().live(&id).unwrap().missed.clone());
        if looks_again {
            rig.shed.fail(Method::Get, refused());
        }
        rig.shed.release(Method::Send, None);
        if looks_again {
            until("the receipt", || {
                rig.hub.world().live(&id).unwrap().lost_early().then_some(())
            });
            rig.hub.mind_open(now(), 0);
            is(&rig, &id, Status::Starting);
            rig.shed.handle(Method::Get, |w, p| {
                w.terminal(p["name"].as_str().unwrap()).map(|t| json!(t))
            });
            rig.hub.mind_open(now(), 0);
        }
        is(&rig, &id, Status::Failed);
        until("the run", || (stands(&rig, &run) == "Failed").then_some(()));
        assert_eq!(sent(&rig, "second"), 1);
    }
}

#[test]
fn each_agent_after_a_stray_message_has_a_name_that_was_never_used() {
    let rig = rig();
    let id = idle(&rig);
    let mut names = vec![rig.hub.terminal(&id).unwrap()];
    for _ in 0..2 {
        let mut world = rig.hub.world();
        world.fold(&id).unwrap();
        let live = world.live(&id).unwrap();
        live.record.joining = vec![serde_json::from_value(json!({"item": 7})).unwrap()];
        live.lose(&id, &mut Vec::new(), &mut |_| {});
        names.push(live.record.terminal.clone());
    }
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 3);
}
