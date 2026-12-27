use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::flows::{body, listen, stands, start, take_along, works, write};
use crate::late::{deaf, heard, kills, steer_id, steers};
use crate::queue::{cancelled, send, working};
use crate::rig::{Rig, kept, plain, rig, serve, until};
use crate::turns::{idle, sent};
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Status, ThreadCall};

fn is(rig: &Rig, id: &str, status: Status) {
    until("the state of the thread", || {
        (rig.detail(id).thread.status == status).then_some(())
    });
}

fn begin(rig: &Rig, id: &str, prompt: &str) {
    rig.emit(id, json!({"event": "turn", "prompt": prompt, "agent": []}));
}

fn say(rig: &Rig, id: &str, text: &str) {
    rig.emit(id, json!({"event": "text", "text": text}));
    rig.emit(id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
}

fn step(rig: &Rig, thread: &str, brief: &str) -> String {
    let code = format!("return (await w.agent('look', {{ thread: '{thread}', brief: '{brief}' }})).text;");
    write(rig, "look", &body(&code));
    let run = start(rig, "look");
    until("the prompt", || (sent(rig, brief) == 1).then_some(()));
    run
}

fn listing(rig: &Rig, more: &str) -> (String, String) {
    rig.project(false);
    let code = format!(
        "await w.agent('list', {{ project: 'repo', brief: 'List them', returns: {{ type: 'object' }}{more} }});"
    );
    write(rig, "list", &body(&code));
    let id = start(rig, "list");
    let thread = until("the agent", || works(&rig.hub, &id, "list"));
    until("the prompt", || (sent(rig, "List them") == 1).then_some(()));
    let open = thread.clone();
    rig.call(ThreadCall::Open { thread: open });
    (id, thread)
}

#[test]
fn a_step_keeps_its_answer_when_a_message_for_its_turn_became_the_next_turn() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let id = idle(&rig);
    let run = step(&rig, &id, "Look there");
    begin(&rig, &id, "Look there");
    is(&rig, &id, Status::Working);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, "And the hall", true);
    let steer = steer_id(&rig, "And the hall");
    say(&rig, &id, "Seen");
    rig.emit(
        &id,
        json!({"event": "steer", "prompt": "And the hall", "id": steer, "outcome": "new_turn"}),
    );
    begin(&rig, &id, "And the hall");
    say(&rig, &id, "Clean");
    is(&rig, &id, Status::Idle);
    assert_eq!(stands(&rig, &run, "done")["result"], "Seen");
}

#[test]
fn a_step_takes_no_result_of_another_turn_while_it_waits() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let (_run, thread) = listing(&rig, ", quiet: '1 hour'");
    rig.finish(&thread, "List them", "I asked for help");
    asked_beside(&rig, &thread);
}

#[test]
fn a_step_from_before_an_update_takes_no_result_of_another_turn() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let (_run, thread) = listing(&rig, ", quiet: '1 hour'");
    rig.finish(&thread, &plain(&rig.prompts()[0]), "I asked for help");
    rig.hub
        .edit(&thread, |r| {
            r.took.clear();
            (r.on, r.from) = (None, 0);
        })
        .unwrap();
    asked_beside(&rig, &thread);
}

fn asked_beside(rig: &Rig, thread: &str) {
    let give = |value| rig.hub.take_result(thread, &value).unwrap_err().0;
    assert!(give(json!(5)).contains("does not fit"));
    send(rig, thread, "What is this?", false);
    until("the question", || (sent(rig, "What is this?") == 1).then_some(()));
    begin(rig, thread, "What is this?");
    is(rig, thread, Status::Working);
    assert!(give(json!({"all": []})).contains("No workflow waits"));
}

#[test]
fn a_step_from_before_an_update_gets_no_older_answer() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let id = idle(&rig);
    let run = step(&rig, &id, "Look there");
    begin(&rig, &id, "Look there");
    is(&rig, &id, Status::Working);
    rig.hub.edit(&id, |r| (r.on, r.from) = (None, 0)).unwrap();
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    assert_eq!(stands(&rig, &run, "done")["result"], "");
}

#[test]
fn a_step_from_before_an_update_gets_what_was_said_after_a_message_that_joined() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let id = idle(&rig);
    let run = step(&rig, &id, "Look there");
    begin(&rig, &id, "Look there");
    is(&rig, &id, Status::Working);
    rig.hub.edit(&id, |r| (r.on, r.from) = (None, 0)).unwrap();
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, "And the hall", true);
    outcome(&rig, &id, "And the hall", "joined");
    say(&rig, &id, "Both seen");
    assert_eq!(stands(&rig, &run, "done")["result"], "Both seen");
}

fn outcome(rig: &Rig, id: &str, prompt: &str, outcome: &str) {
    let (steer, before) = (steer_id(rig, prompt), heard(rig, id));
    rig.emit(
        id,
        json!({"event": "steer", "prompt": prompt, "id": steer, "outcome": outcome}),
    );
    until("the outcome", || (heard(rig, id) > before).then_some(()));
}

fn hurried(rig: &Rig) -> (String, String) {
    let id = working(rig);
    let code = format!("return (await w.agent('look', {{ thread: '{id}', brief: 'Look there' }})).text;");
    write(rig, "look", &body(&code));
    send(rig, &id, "And the hall", false);
    let run = start(rig, "look");
    until("the queue", || (rig.detail(&id).queued.len() == 2).then_some(()));
    steers(rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    rig.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 1,
    });
    assert_eq!(
        rig.hub.world().live(&id).unwrap().record.queued(),
        ["Look there", "And the hall"]
    );
    assert_eq!((sent(rig, "Look there"), cancelled(rig)), (0, false));
    is(rig, &id, Status::Working);
    (run, id)
}

fn answers(rig: &Rig, run: &str, id: &str) {
    until("the step", || (sent(rig, "Look there") == 1).then_some(()));
    begin(rig, id, "Look there");
    say(rig, id, "All mine");
    assert_eq!(stands(rig, run, "done")["result"], "All mine");
    until("the next message", || (sent(rig, "And the hall") == 1).then_some(()));
    assert_eq!(sent(rig, "Look there"), 1);
}

#[test]
fn a_hurried_step_goes_first_and_takes_a_turn_of_its_own() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let (run, id) = hurried(&rig);
    say(&rig, &id, "Seen before");
    answers(&rig, &run, &id);
}

#[test]
fn a_message_of_the_person_joins_the_running_turn_while_a_hurried_step_waits() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let (run, id) = hurried(&rig);
    rig.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 1,
    });
    until("the message", || (sent(&rig, "And the hall") == 1).then_some(()));
    outcome(&rig, &id, "And the hall", "joined");
    assert_eq!(rig.hub.world().live(&id).unwrap().record.queued(), ["Look there"]);
    say(&rig, &id, "Both seen");
    answers(&rig, &run, &id);
}

#[test]
fn a_hurried_step_runs_once_when_the_turn_before_it_failed() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let (run, id) = hurried(&rig);
    rig.emit(&id, json!({"event": "state", "state": "error", "note": "Overloaded"}));
    answers(&rig, &run, &id);
}

#[test]
fn a_hurried_step_is_not_lost_when_the_agent_dies_before_its_turn() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let (run, id) = hurried(&rig);
    rig.shed.with(|w| w.exit(&format!("ui-{id}"), 1)).unwrap();
    answers(&rig, &run, &id);
}

#[test]
fn a_hurried_step_goes_out_once_after_a_restart_of_the_service() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let (run, id) = hurried(&rig);
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    listen(&rig, &hub);
    take_along(&rig, &hub, &run);
    rig.hub.edit(&id, |r| r.held.clear()).unwrap();
    say(&rig, &id, "Seen before");
    until("the step", || (sent(&rig, "Look there") == 1).then_some(()));
    begin(&rig, &id, "Look there");
    say(&rig, &id, "All mine");
    let done = until("the end", || {
        hub.move_flows();
        Some(hub.flow(&run).unwrap()).filter(|f| !f.state.live())
    });
    assert_eq!((done.result, sent(&rig, "Look there")), (json!("All mine"), 1));
}

#[test]
fn a_hurried_step_goes_out_although_the_person_just_stopped_the_turn() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let id = working(&rig);
    let code = format!("return (await w.agent('look', {{ thread: '{id}', brief: 'Look there' }})).text;");
    write(&rig, "look", &body(&code));
    let run = start(&rig, "look");
    until("the queue", || (rig.detail(&id).queued.len() == 1).then_some(()));
    rig.call(ThreadCall::Stop { thread: id.clone() });
    rig.call(ThreadCall::Hurry {
        thread: id.clone(),
        index: 0,
    });
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "cancelled"}));
    until("the step", || (sent(&rig, "Look there") == 1).then_some(()));
    begin(&rig, &id, "Look there");
    say(&rig, &id, "All mine");
    assert_eq!(stands(&rig, &run, "done")["result"], "All mine");
}

#[test]
fn a_run_waits_for_its_last_reminder_while_a_late_message_is_answered() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let (run, id) = listing(&rig, "");
    rig.turn(&id, "List them", "I forgot the tool");
    until("the first reminder", || (rig.prompts().len() == 2).then_some(()));
    rig.turn(&id, &plain(&rig.prompts()[1]), "Which tool?");
    until("the second reminder", || (rig.prompts().len() == 3).then_some(()));
    begin(&rig, &id, &plain(&rig.prompts()[2]));
    is(&rig, &id, Status::Working);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, "And the hall", true);
    say(&rig, &id, "Still not");
    outcome(&rig, &id, "And the hall", "new_turn");
    rig.hub.move_flows();
    assert_eq!(rig.detail(&id).queued, [""; 0]);
    begin(&rig, &id, "And the hall");
    until("the last reminder", || {
        rig.hub.move_flows();
        (rig.detail(&id).queued.len() == 1).then_some(())
    });
    assert!(!rig.hub.send_due(&id).unwrap());
    rig.hub.move_flows();
    assert_eq!((rig.prompts().len(), rig.detail(&id).queued.len()), (4, 1));
    say(&rig, &id, "Clean");
    until("the reminder", || (rig.prompts().len() == 5).then_some(()));
    begin(&rig, &id, &plain(&rig.prompts()[4]));
    is(&rig, &id, Status::Working);
    rig.hub.take_result(&id, &json!({"all": []})).unwrap();
    say(&rig, &id, "Here");
    stands(&rig, &run, "done");
    assert_eq!(rig.prompts().len(), 5);
}

#[test]
fn a_recovered_first_brief_takes_a_turn_of_its_own_when_it_is_hurried() {
    let rig = rig();
    listen(&rig, &rig.hub);
    rig.project(false);
    let code = "return (await w.agent('look', { project: 'repo', brief: 'Look there' })).text;";
    write(&rig, "look", &body(code));
    rig.shed.hold(Method::Run, None);
    let run = start(&rig, "look");
    let id = until("the agent", || works(&rig.hub, &run, "look"));
    let starts = |(m, _): &(Method, serde_json::Value)| *m == Method::Run;
    until("the start", || rig.shed.seen().iter().any(starts).then_some(()));
    let data = kept(&rig);
    let launching = Arc::clone(&rig.hub.world().live(&id).unwrap().launching);
    rig.hub.stop(&id).unwrap();
    rig.shed.release(Method::Run, None);
    drop(launching.lock().unwrap());
    let (hub, _url, session, _runtime) = serve(&rig.shed, &data);
    listen(&rig, &hub);
    take_along(&rig, &hub, &run);
    let queued = || hub.world().live(&id).unwrap().record.queued();
    let working = || (hub.world().thread(&id).unwrap().status == Status::Working).then_some(());
    assert_eq!((queued(), sent(&rig, "Look there")), (vec!["Look there".into()], 0));
    let hello = ThreadCall::Send {
        thread: id.clone(),
        text: "Hello".into(),
        files: Vec::new(),
        now: false,
    };
    session.call(hello).unwrap();
    until("the message", || (sent(&rig, "Hello") == 1).then_some(()));
    begin(&rig, &id, "Hello");
    until("the turn", working);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    let hurry = ThreadCall::Hurry {
        thread: id.clone(),
        index: 0,
    };
    session.call(hurry).unwrap();
    assert_eq!((queued(), sent(&rig, "Look there")), (vec!["Look there".into()], 0));
    assert!(!cancelled(&rig));
    say(&rig, &id, "Hello to you");
    until("the step", || (sent(&rig, "Look there") == 1).then_some(()));
    begin(&rig, &id, &plain(rig.prompts().last().unwrap()));
    say(&rig, &id, "All mine");
    let done = until("the end", || {
        hub.move_flows();
        Some(hub.flow(&run).unwrap()).filter(|f| !f.state.live())
    });
    assert_eq!((done.result, sent(&rig, "Look there")), (json!("All mine"), 1));
}

#[test]
fn a_cancelled_run_stops_an_agent_that_began_while_shed_was_asked() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let (run, thread) = listing(&rig, "");
    rig.turn(&thread, "List them", "I forgot the tool");
    until("the reminder", || (rig.prompts().len() == 2).then_some(()));
    let deaf = deaf(&rig);
    rig.shed.hold(Method::Kill, None);
    std::thread::scope(|scope| {
        let cancel = scope.spawn(|| rig.hub.cancel_flow(&run, "Enough"));
        is(&rig, &thread, Status::Failed);
        begin(&rig, &thread, &plain(&rig.prompts()[1]));
        is(&rig, &thread, Status::Working);
        rig.shed.release(Method::Kill, None);
        cancel.join().unwrap().unwrap();
    });
    deaf.store(false, Ordering::SeqCst);
    until("the end", || {
        rig.hub.move_flows();
        (!rig.detail(&thread).thread.status.busy()).then_some(())
    });
}

#[test]
fn a_cancelled_run_stops_an_agent_that_shed_could_not_stop_at_first() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let (run, thread) = listing(&rig, "");
    rig.turn(&thread, "List them", "I forgot the tool");
    until("the reminder", || (rig.prompts().len() == 2).then_some(()));
    let deaf = deaf(&rig);
    rig.act("flow.cancel", &[("id", &run)]).unwrap();
    until("the first try", || (kills(&rig) > 0).then_some(()));
    begin(&rig, &thread, &plain(&rig.prompts()[1]));
    is(&rig, &thread, Status::Working);
    deaf.store(false, Ordering::SeqCst);
    let before = kills(&rig);
    until("the stop", || {
        rig.hub.move_flows();
        (kills(&rig) > before).then_some(())
    });
    until("the end", || (!rig.detail(&thread).thread.status.busy()).then_some(()));
}

#[test]
fn an_agent_that_took_too_long_while_the_service_was_away_is_stopped_and_not_asked_again() {
    let rig = rig();
    listen(&rig, &rig.hub);
    rig.project(false);
    let code = "return (await w.agent('look', { project: 'repo', brief: 'Look around', timeout: '1 hour' })).text;";
    write(&rig, "look", &body(code));
    let id = start(&rig, "look");
    let thread = until("the agent", || works(&rig.hub, &id, "look"));
    until("the prompt", || (sent(&rig, "Look around") == 1).then_some(()));
    begin(&rig, &thread, "Look around");
    until("the turn", || {
        let world = rig.hub.world();
        (world.thread(&thread).unwrap().status == Status::Working).then_some(())
    });
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    let late = hub.with_flow(&id, |f| {
        let mark = f.mark("look").unwrap();
        (mark.works, mark.due) = (None, Some(1));
        Ok(())
    });
    late.unwrap();
    listen(&rig, &hub);
    take_along(&rig, &hub, &id);
    hub.move_flows();
    until("the stop", || cancelled(&rig).then_some(()));
    let why = until("the pause", || {
        Some(hub.flow(&id).unwrap().why).filter(|why| !why.is_empty())
    });
    assert!(why.contains("took longer than it may"), "{why}");
    assert_eq!((sent(&rig, "Look around"), hub.snapshot().threads.len()), (1, 1));
}
