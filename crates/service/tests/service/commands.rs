use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_client::proto::flow::Life;
use shed_ui_core::{Event, Reply, Stand, Status, Thread, ThreadCall};
use shed_ui_service::now;

use crate::answers::ends;
use crate::late::{fate, is, steer_id, steers};
use crate::over::{begins, exits, tell};
use crate::own::Agent;
use crate::queue::{send, working};
use crate::rig::{Rig, kept, rig, serve, until};
use crate::slow::{goes, gone};

pub const CHECK: i32 = 900_001;
pub const SERVER: i32 = 900_002;
pub const SOON: u64 = 5;
pub const GRACE: u64 = 20;
pub const QUIET: u64 = 65;
const HALF: u64 = 35;
pub const HOURS: u64 = 4 * 60 * 60;

pub fn child(pid: i32, secs: u64, command: &str) -> Value {
    json!({"pid": pid, "ppid": 1, "elapsed_s": secs, "command": command})
}

pub fn check() -> Value {
    child(CHECK, 60, "./check --all")
}

pub fn state(rig: &Rig, id: &str, left: &[Value]) {
    let state = if left.is_empty() { "done" } else { "running" };
    tell(rig, id, json!({"event": "state", "state": state, "children": left}));
}

pub fn at_work() -> (Rig, String) {
    let rig = rig();
    let id = working(&rig);
    tell(&rig, &id, json!({"event": "state", "state": "working"}));
    (rig, id)
}

pub fn leaves(left: &[Value]) -> (Rig, String) {
    let (rig, id) = at_work();
    ends(&rig, &id);
    state(&rig, &id, left);
    (rig, id)
}

pub fn of(rig: &Rig, id: &str) -> Thread {
    rig.hub.world().thread(id).unwrap().clone()
}

pub fn later(rig: &Rig, id: &str, secs: u64) -> Thread {
    rig.hub.mind_left(now() + secs);
    of(rig, id)
}

pub fn waits(thread: &Thread) -> bool {
    let is = thread.stand().0 == Stand::Working && thread.finished.is_none() && !thread.unread;
    assert_eq!(is, thread.awaits().is_some(), "{thread:?}");
    is
}

fn done(thread: &Thread) -> bool {
    thread.stand().0 == Stand::Done && thread.finished.is_some() && thread.unread
}

pub struct Ear(tokio::sync::broadcast::Receiver<(u64, Event)>, Thread);

impl Ear {
    pub fn of(rig: &Rig, id: &str) -> Self {
        Self(rig.hub.listen(), of(rig, id))
    }

    pub fn told(&mut self) -> Vec<String> {
        let mut all = Vec::new();
        while let Ok((_, event)) = self.0.try_recv() {
            if let Event::Thread { thread } = event
                && thread.id == self.1.id
            {
                all.extend(thread.alerts(&self.1).into_iter().map(|(_, text)| text));
                self.1 = *thread;
            }
        }
        all
    }
}

#[test]
fn a_thread_whose_command_still_runs_works_and_is_done_once_after_it() {
    let (rig, id) = at_work();
    let mut ear = Ear::of(&rig, &id);
    ends(&rig, &id);
    assert!(waits(&of(&rig, &id)));
    state(&rig, &id, &[check()]);
    let thread = later(&rig, &id, SOON);
    assert!(waits(&thread));
    let runs = thread.runs.unwrap();
    assert_eq!(
        (runs.what.as_str(), runs.more, runs.awaited),
        ("./check --all", 0, true)
    );
    assert_eq!(ear.told(), [""; 0]);
    state(&rig, &id, &[]);
    assert!(waits(&later(&rig, &id, SOON)));
    let thread = later(&rig, &id, GRACE);
    assert!(done(&thread) && thread.runs.is_none());
    later(&rig, &id, GRACE * 2);
    assert_eq!(ear.told(), ["Finished"]);
}

fn tool(rig: &Rig, id: &str, runs: bool) {
    let (status, state) = if runs {
        ("in_progress", "running")
    } else {
        ("completed", "done")
    };
    let call = json!({"event": "tool_call", "id": "t1", "title": "Read the log", "status": status});
    tell(rig, id, call);
    let note = if runs { "Read the log" } else { "end_turn" };
    tell(rig, id, json!({"event": "state", "state": state, "note": note}));
}

pub fn writes(rig: &Rig, id: &str) {
    tell(rig, id, json!({"event": "text", "text": "It is fine"}));
}

fn passes(rig: &Rig, id: &str, secs: u64) {
    let mut world = rig.hub.world();
    let acts = &mut world.live(id).unwrap().record.left.acts;
    acts.as_mut().unwrap().at -= secs;
}

#[test]
fn an_agent_that_goes_on_by_itself_works_until_it_is_quiet() {
    for settled in [false, true] {
        let (rig, id) = at_work();
        let mut ear = Ear::of(&rig, &id);
        ends(&rig, &id);
        state(&rig, &id, &[check()]);
        rig.call(ThreadCall::Settle {
            thread: id.clone(),
            settled,
        });
        state(&rig, &id, &[]);
        tool(&rig, &id, true);
        assert!(waits(&later(&rig, &id, HOURS / 2)), "a tool can take long");
        assert_eq!(of(&rig, &id).runs.unwrap().line(now()), "Working");
        writes(&rig, &id);
        assert!(waits(&later(&rig, &id, HOURS / 2)), "it writes beside its tool");
        tool(&rig, &id, false);
        assert!(waits(&later(&rig, &id, HALF)));
        writes(&rig, &id);
        assert_eq!(ear.told(), [""; 0]);
        let thread = later(&rig, &id, QUIET);
        assert_eq!((thread.settled, thread.unread, thread.runs), (settled, !settled, None));
        assert!(thread.finished.is_some());
        assert_eq!(ear.told().len(), usize::from(!settled));
    }
}

#[test]
fn a_thread_that_is_done_works_again_when_its_agent_goes_on_by_itself() {
    let (rig, id) = leaves(&[]);
    let mut ear = Ear::of(&rig, &id);
    writes(&rig, &id);
    assert!(done(&of(&rig, &id)), "the last words of the turn came late");
    rig.hub.world().live(&id).unwrap().record.left.since -= SOON;
    writes(&rig, &id);
    assert!(waits(&of(&rig, &id)));
    passes(&rig, &id, SOON);
    let ask = json!({"event": "approval_request", "id": "7", "tool": "ls", "options": []});
    tell(&rig, &id, ask);
    assert_eq!(of(&rig, &id).status, Status::Approval);
    assert!(of(&rig, &id).runs.is_none());
    tell(&rig, &id, json!({"event": "approved", "option": "allow"}));
    assert!(waits(&of(&rig, &id)), "it goes on with what it asked for");
    tool(&rig, &id, true);
    tool(&rig, &id, false);
    assert!(waits(&of(&rig, &id)));
    assert!(done(&later(&rig, &id, QUIET)));
    assert_eq!(ear.told(), ["Needs your answer", "Finished"]);
}

#[test]
fn an_agent_that_asks_while_its_command_runs_is_not_done_with_the_answer() {
    let (rig, id) = leaves(&[check()]);
    let mut ear = Ear::of(&rig, &id);
    let ask = json!({"event": "approval_request", "id": "7", "tool": "ls", "options": []});
    tell(&rig, &id, ask);
    later(&rig, &id, HOURS);
    tell(&rig, &id, json!({"event": "approved", "option": "allow"}));
    assert!(waits(&of(&rig, &id)));
    state(&rig, &id, &[check()]);
    let thread = later(&rig, &id, QUIET);
    assert!(waits(&thread) && thread.runs.unwrap().what == "./check --all");
    state(&rig, &id, &[]);
    assert!(done(&later(&rig, &id, QUIET)));
    assert_eq!(ear.told(), ["Needs your answer", "Finished"]);
}

#[test]
fn an_agent_without_a_turn_that_asks_goes_on_with_the_answer_and_can_be_stopped() {
    let form = json!({"event": "question", "id": "q1", "message": "Which colour?", "fields": [
        {"id": "a", "title": "Colour", "kind": "text"}
    ]});
    for stops in [false, true] {
        let (rig, id) = leaves(&[]);
        rig.hub.world().live(&id).unwrap().record.left.since -= SOON;
        tell(&rig, &id, form.clone());
        assert_eq!(of(&rig, &id).status, Status::Approval);
        if stops {
            rig.call(ThreadCall::Stop { thread: id.clone() });
            until("the end", || (of(&rig, &id).status != Status::Approval).then_some(()));
            let thread = of(&rig, &id);
            assert_eq!((thread.active(), thread.outcome().0), (false, Stand::Stopped));
            continue;
        }
        tell(
            &rig,
            &id,
            json!({"event": "question_closed", "id": "q1", "outcome": "accepted"}),
        );
        assert!(waits(&of(&rig, &id)), "{:?}", of(&rig, &id));
        assert!(done(&later(&rig, &id, QUIET)));
    }
}

#[test]
fn a_message_that_waits_for_an_answer_without_a_turn_goes_after_it() {
    let (rig, id) = leaves(&[]);
    rig.hub.world().live(&id).unwrap().record.left.since -= SOON;
    let ask = json!({"event": "approval_request", "id": "7", "tool": "ls", "options": []});
    tell(&rig, &id, ask);
    assert_eq!(of(&rig, &id).status, Status::Approval);
    rig.hub.send_itself(&id, "And the footer?").unwrap();
    assert_eq!(rig.told(&id).len(), 1);
    tell(&rig, &id, json!({"event": "approved", "option": "allow"}));
    until("the prompt", || (rig.told(&id).len() == 2).then_some(()));
}

#[test]
fn a_command_that_waits_is_not_ended_by_an_archive_or_a_setting() {
    let (rig, id) = leaves(&[check()]);
    rig.shed.answer(Method::Set, json!("restart_needed"));
    let thread = || id.clone();
    let archive = ThreadCall::Archive {
        thread: thread(),
        archived: true,
    };
    let effort = ThreadCall::SetEffort {
        thread: thread(),
        effort: "high".into(),
    };
    for call in [archive, effort] {
        assert!(rig.session.call(call).is_err());
    }
    let sets = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Set);
    assert!(sets.map(|(_, p)| p["confirm"].as_bool().unwrap_or(false)).eq([false]));
    assert!(waits(&of(&rig, &id)));
}

#[test]
fn a_conversation_that_is_made_shorter_wakes_no_thread() {
    let (rig, id) = leaves(&[]);
    rig.hub.world().live(&id).unwrap().record.left.since -= SOON;
    tell(
        &rig,
        &id,
        json!({"event": "state", "state": "running", "note": "Compact conversation"}),
    );
    assert!(done(&of(&rig, &id)));
}

pub struct Real(pub std::process::Child);

impl Real {
    pub fn new() -> Self {
        Self(std::process::Command::new("sleep").arg("600").spawn().unwrap())
    }

    pub fn listed(&self) -> Value {
        child(i32::try_from(self.0.id()).unwrap(), 0, "sleep 600")
    }
}

impl Drop for Real {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

#[test]
fn a_message_during_the_wait_does_not_make_the_thread_forget_the_command() {
    let real = Real::new();
    let (rig, id) = leaves(&[real.listed()]);
    let next = |text: &str| {
        begins(&rig, &id, text);
        ends(&rig, &id);
        state(&rig, &id, &[]);
    };
    next("And the footer?");
    let thread = later(&rig, &id, GRACE);
    assert!(waits(&thread) && thread.runs.unwrap().what == "sleep 600");
    drop(real);
    assert!(waits(&later(&rig, &id, 0)), "its agent may go on now");
    assert!(done(&later(&rig, &id, GRACE)));

    let real = Real::new();
    let (rig, id) = leaves(&[real.listed()]);
    begins(&rig, &id, "And the footer?");
    drop(real);
    ends(&rig, &id);
    state(&rig, &id, &[]);
    assert!(done(&later(&rig, &id, 0)), "it ended during the turn");
}

#[test]
fn a_command_that_shed_told_of_while_a_message_was_on_its_way_is_waited_for() {
    for queued in [false, true] {
        let real = Real::new();
        let (rig, id) = at_work();
        steers(&rig, &id);
        rig.shed.answer(Method::Send, json!({}));
        send(&rig, &id, "Use the new form", true);
        let steer = steer_id(&rig, "Use the new form");
        if queued {
            send(&rig, &id, "And the footer?", false);
        }
        ends(&rig, &id);
        state(&rig, &id, &[real.listed()]);
        is(&rig, &id, Status::Working);
        let left = if queued { Vec::new() } else { vec![real.listed()] };
        let reported = json!({"state": "running", "children": left});
        rig.shed.with(|w| {
            w.terminal(&format!("ui-{id}")).unwrap().reported = Some(serde_json::from_value(reported).unwrap());
        });
        fate(&rig, &id, &steer, "joined");
        if queued {
            gone(&rig, &id, "And the footer?");
            goes(&rig, &id, "And the footer?");
        }
        let thread = later(&rig, &id, GRACE);
        assert!(waits(&thread) && thread.runs.unwrap().what == "sleep 600", "{queued}");
    }
}

#[test]
fn a_command_of_an_agent_that_is_gone_is_not_waited_for() {
    let (rig, id) = leaves(&[check()]);
    rig.shed.with(|w| {
        let name = format!("ui-{id}");
        w.terminal(&name).unwrap().reported =
            serde_json::from_value(json!({"state": "running", "children": [check()]})).unwrap();
        w.terminal(&name).unwrap().flow.state = Life::Gone;
    });
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    hub.mind_left(now());
    assert!(done(hub.world().thread(&id).unwrap()));
    assert!(waits(&later(&rig, &id, 0)));
    let signs = || rig.hub.world().live(&id).unwrap().signs;
    let before = signs();
    rig.shed.with(shed_client::fake::World::close_streams);
    until("the connection", || (signs() > before).then_some(()));
    until("the look", || {
        (later(&rig, &id, 0).stand().0 == Stand::Done).then_some(())
    });
}

#[test]
fn a_thread_that_was_put_away_comes_back_when_its_agent_dies_with_the_command() {
    let (rig, id) = leaves(&[check()]);
    rig.call(ThreadCall::Settle {
        thread: id.clone(),
        settled: true,
    });
    exits(&rig, &id, 143);
    is(&rig, &id, Status::Failed);
    let thread = later(&rig, &id, GRACE);
    assert_eq!((thread.settled, thread.unread, thread.finished), (false, true, None));
}

#[test]
fn stop_reaches_a_helper_that_waits_and_nothing_else_ends_a_command() {
    let (rig, id) = leaves(&[check()]);
    let restarts = rig.session.call(ThreadCall::Restart { thread: id.clone() });
    assert!(restarts.is_err() && waits(&of(&rig, &id)));
    let lead = rig.start(&rig.project(false), false).id;
    let handed = |r: &mut shed_ui_core::Thread| (r.task, r.parent) = (true, Some(lead.clone()));
    rig.hub.edit(&id, |r| handed(&mut r.thread)).unwrap();
    rig.hub.stop(&lead).unwrap();
    let gone = || {
        let name = format!("ui-{id}");
        rig.shed.with(|w| w.terminal(&name).map_or(true, |t| t.pid.is_none()))
    };
    until("the end of the helper", || gone().then_some(()));
}

#[test]
fn without_a_command_a_thread_is_done_at_once_also_when_shed_says_nothing() {
    let (rig, id) = leaves(&[]);
    assert!(done(&of(&rig, &id)));
    let (rig, id) = at_work();
    ends(&rig, &id);
    assert!(waits(&of(&rig, &id)));
    assert!(done(&later(&rig, &id, SOON)));
    let older = self::rig();
    let id = working(&older);
    ends(&older, &id);
    assert!(done(&of(&older, &id)));
}

#[test]
fn a_program_that_listens_on_a_port_for_a_while_keeps_no_thread_at_work() {
    let own = i32::try_from(std::process::id()).unwrap();
    let (rig, id) = leaves(&[child(own, 1, "npm run dev")]);
    assert!(waits(&later(&rig, &id, 0)));
    let thread = later(&rig, &id, HALF);
    assert!(done(&thread));
    assert_eq!(thread.runs.unwrap().line(now()), "Still runs: npm run dev");
    let (rig, id) = leaves(&[child(own, 1, "npm run dev"), check()]);
    later(&rig, &id, 0);
    let thread = later(&rig, &id, HALF);
    assert!(waits(&thread) && thread.runs.unwrap().what == "./check --all");
    state(&rig, &id, &[child(own, 1, "npm run dev")]);
    let thread = later(&rig, &id, HALF + GRACE);
    assert!(done(&thread) && thread.runs.is_some_and(|r| !r.awaited));
}

#[test]
fn nobody_waits_for_a_command_for_ever() {
    let (rig, id) = leaves(&[check()]);
    assert!(waits(&later(&rig, &id, HOURS - 120)));
    assert!(done(&later(&rig, &id, HOURS)));
}

#[test]
fn the_person_need_not_wait_for_a_command_now_and_the_next_time() {
    let (rig, id) = leaves(&[check()]);
    let Reply::Thread { thread } = rig.call(ThreadCall::DontWait { thread: id.clone() }) else {
        panic!()
    };
    assert_eq!((thread.stand().0, thread.unread), (Stand::Done, false));
    begins(&rig, &id, "Again");
    ends(&rig, &id);
    state(&rig, &id, &[child(SERVER, 1, "./check --all")]);
    let thread = of(&rig, &id);
    assert!(done(&thread) && thread.runs.is_some());
    let project = thread.project.unwrap();
    let args = [("id", project.as_str()), ("command", "./check --all")];
    let page = format!("{:?}", rig.page(&format!("project/{project}")));
    assert!(page.contains("./check --all"), "{page}");
    rig.act("project.await", &args).unwrap();
    begins(&rig, &id, "Once more");
    ends(&rig, &id);
    state(&rig, &id, &[check()]);
    assert!(waits(&of(&rig, &id)));
}

#[test]
fn a_message_starts_a_turn_at_once_and_settling_ends_no_command() {
    let (rig, id) = leaves(&[check()]);
    rig.call(ThreadCall::Settle {
        thread: id.clone(),
        settled: true,
    });
    let thread = later(&rig, &id, SOON);
    assert!(thread.settled && thread.runs.is_some());
    rig.call(ThreadCall::Settle {
        thread: id.clone(),
        settled: false,
    });
    send(&rig, &id, "And the footer?", false);
    until("the prompt", || (rig.told(&id).len() == 2).then_some(()));
    let thread = of(&rig, &id);
    assert!(thread.status.busy() && thread.awaits().is_none());
}

#[test]
fn a_thread_that_was_put_away_comes_back_only_when_something_is_wrong() {
    for wrong in [false, true] {
        let (rig, id) = leaves(&[check()]);
        let mut ear = Ear::of(&rig, &id);
        rig.call(ThreadCall::Settle {
            thread: id.clone(),
            settled: true,
        });
        state(&rig, &id, &[]);
        begins(&rig, &id, "The command ended");
        assert!(of(&rig, &id).settled);
        if wrong {
            tell(
                &rig,
                &id,
                json!({"event": "state", "state": "error", "note": "It broke"}),
            );
        } else {
            ends(&rig, &id);
            state(&rig, &id, &[]);
        }
        let thread = later(&rig, &id, GRACE);
        assert_eq!((thread.settled, thread.unread), (!wrong, wrong));
        assert_eq!(ear.told().len(), usize::from(wrong));
    }
}

#[test]
fn a_thread_that_is_stopped_while_it_waits_stands_so_since_the_stop() {
    let (rig, id) = leaves(&[check()]);
    rig.hub.world().live(&id).unwrap().record.thread.stood = Some(1);
    rig.call(ThreadCall::Stop { thread: id.clone() });
    until("the stop", || of(&rig, &id).awaits().is_none().then_some(()));
    assert!(of(&rig, &id).stood > Some(1));
}

#[test]
fn stop_ends_the_command_and_tells_no_more_than_the_stop_of_a_turn() {
    let (turn, own) = at_work();
    let mut usual = Ear::of(&turn, &own);
    turn.call(ThreadCall::Stop { thread: own.clone() });
    tell(
        &turn,
        &own,
        json!({"event": "reply", "text": "", "stop_reason": "cancelled"}),
    );
    is(&turn, &own, Status::Idle);
    let (rig, id) = leaves(&[check()]);
    let mut ear = Ear::of(&rig, &id);
    rig.call(ThreadCall::Stop { thread: id.clone() });
    let gone = || {
        let name = format!("ui-{id}");
        rig.shed
            .with(|w| w.terminal(&name).is_ok_and(|t| t.pid.is_none()) || w.terminal(&name).is_err())
    };
    until("the end of the agent", || gone().then_some(()));
    let thread = later(&rig, &id, GRACE);
    assert_eq!((thread.outcome().0, thread.runs.clone()), (Stand::Stopped, None));
    assert!(!thread.unread, "{thread:?}");
    assert_eq!(ear.told(), usual.told());
}

#[test]
fn an_agent_that_goes_with_its_command_leaves_the_thread_done() {
    let (rig, id) = leaves(&[check()]);
    exits(&rig, &id, 0);
    until("the end", || later(&rig, &id, 0).awaits().is_none().then_some(()));
    assert!(done(&of(&rig, &id)));
}

#[test]
fn after_a_restart_of_the_service_shed_is_asked_what_still_runs() {
    for left in [vec![check()], vec![]] {
        let (rig, id) = leaves(&[check()]);
        let reported = json!({"state": "running", "children": left});
        rig.shed.with(|w| {
            w.terminal(&format!("ui-{id}")).unwrap().reported = Some(serde_json::from_value(reported).unwrap());
        });
        let (hub, _url, _session, _runtime) = serve(&rig.shed, &kept(&rig));
        hub.mind_left(now());
        assert!(waits(&hub.world().thread(&id).unwrap().clone()));
        hub.mind_left(now() + GRACE);
        let thread = hub.world().thread(&id).unwrap().clone();
        assert_eq!(waits(&thread), !left.is_empty());
        assert_eq!(done(&thread), left.is_empty());
    }
}

#[test]
fn a_thread_hears_of_its_helper_only_after_the_command_of_that() {
    let rig = rig();
    let id = working(&rig);
    let agent = Agent::of(&rig, &id);
    let ask = json!({"prompt": "Run the check", "title": "Check", "wait": false});
    let (fine, said) = agent.call("delegate", &ask);
    assert!(fine, "{said}");
    let helper = said.rsplit(' ').next().unwrap().to_owned();
    crate::late::handed(&rig, &helper, "Run the check");
    begins(&rig, &helper, "Run the check");
    tell(&rig, &helper, json!({"event": "state", "state": "working"}));
    ends(&rig, &helper);
    state(&rig, &helper, &[check()]);
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    assert!(!rig.hub.tells_helpers(&id, now() + 600));
    state(&rig, &helper, &[]);
    assert!(done(&later(&rig, &helper, GRACE)));
    assert!(rig.hub.tells_helpers(&id, now() + 600));
}
