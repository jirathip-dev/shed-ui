use std::sync::Mutex;
use std::sync::mpsc::channel;

use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::call::StartThread;
use shed_ui_core::{Access, Change, Kept, Reply, Status, Thread, ThreadCall};
use shed_ui_service::now;

use crate::answers::{ends, joins};
use crate::computers::link;
use crate::late::is;
use crate::leaving::both;
use crate::over::{begins, exits, open, says, tell};
use crate::queue::{send, working};
use crate::rig::{Rig, kept, rig, run, serve, takes, takes_all, until};

pub fn effort(to: &str) -> Change {
    Change::Effort { effort: to.into() }
}

pub fn restarts(rig: &Rig) {
    rig.shed.handle(Method::Set, |w, p| {
        let how = if p["confirm"] == json!(true) {
            "restarted"
        } else {
            "restart_needed"
        };
        takes(w, &p, how)
    });
}

pub fn busy() -> (Rig, String) {
    let rig = rig();
    restarts(&rig);
    let id = working(&rig);
    (rig, id)
}

pub fn change(rig: &Rig, id: &str, change: Change) -> Thread {
    let thread = id.to_owned();
    match rig.call(ThreadCall::Change { thread, change }) {
        Reply::Thread { thread } => *thread,
        other => panic!("{other:?}"),
    }
}

pub fn kinds(thread: &Thread) -> Vec<&'static str> {
    thread.kept.iter().map(|k| k.change.kind()).collect()
}

pub fn of(rig: &Rig, id: &str) -> Thread {
    rig.hub.world().thread(id).unwrap().clone()
}

pub fn made(rig: &Rig, id: &str) -> Thread {
    until("the kept changes", || of(rig, id).kept.is_empty().then_some(()));
    of(rig, id)
}

pub fn sets(rig: &Rig, confirm: bool) -> usize {
    let seen = rig.shed.seen().into_iter();
    seen.filter(|(m, p)| *m == Method::Set && p["confirm"].as_bool().unwrap_or(false) == confirm)
        .count()
}

#[test]
fn each_change_during_a_turn_is_kept_and_made_when_it_is_over() {
    let all = [
        effort("high"),
        Change::Access { access: Access::Full },
        Change::Control { from: String::new() },
        Change::Session,
        Change::Agent {
            agent: "codex-acp".into(),
            model: None,
        },
        Change::Restart,
        Change::Project { project: None },
        Change::Archive,
    ];
    for one in all {
        let (rig, id) = busy();
        let before = of(&rig, &id);
        let shown = change(&rig, &id, one.clone());
        assert_eq!(kinds(&shown), [one.kind()]);
        assert_eq!(
            Thread {
                kept: Vec::new(),
                ..shown
            },
            before
        );
        ends(&rig, &id);
        let after = made(&rig, &id);
        assert_eq!(after.status, Status::Idle, "{one:?}");
        match one {
            Change::Effort { .. } => assert_eq!(after.effort.as_deref(), Some("high")),
            Change::Access { .. } => assert_eq!(after.access, Access::Full),
            Change::Control { .. } => assert!(after.control),
            Change::Session => assert_eq!((after.session, says(&rig, &id, "New session")), (None, 1)),
            Change::Agent { .. } => assert_eq!(after.agent, "codex-acp"),
            Change::Restart => until("the end of the agent", || {
                let name = format!("ui-{id}");
                rig.shed
                    .with(|w| w.terminal(&name).map_or(true, |t| t.pid.is_none()))
                    .then_some(())
            }),
            Change::Project { .. } => assert!(after.project.is_none() && after.cwd != before.cwd),
            Change::Archive => assert!(after.archived),
            Change::Other => {}
        }
    }
}

#[test]
fn a_kept_change_can_be_taken_back_and_a_later_one_takes_its_place() {
    let (rig, id) = busy();
    change(&rig, &id, effort("high"));
    change(&rig, &id, effort("medium"));
    let shown = change(&rig, &id, Change::Restart);
    assert_eq!(kinds(&shown), ["restart", "effort"]);
    assert_eq!(shown.kept[1].name, "Medium");
    let kind = "restart".to_owned();
    rig.call(ThreadCall::TakeBack {
        thread: id.clone(),
        kind,
    });
    assert_eq!(kinds(&of(&rig, &id)), ["effort"]);
    let shown = change(&rig, &id, Change::Access { access: Access::Ask });
    assert_eq!(kinds(&shown), ["effort"], "it asks already");
    ends(&rig, &id);
    assert_eq!(made(&rig, &id).effort.as_deref(), Some("medium"));
    assert_eq!(sets(&rig, true), 1);
}

#[test]
fn a_change_that_the_agent_takes_inside_the_turn_is_made_at_once() {
    let rig = rig();
    takes_all(&rig.shed);
    let id = working(&rig);
    let shown = change(&rig, &id, effort("high"));
    assert!(shown.kept.is_empty() && shown.status == Status::Working);
    assert_eq!(shown.effort.as_deref(), Some("high"));
    assert_eq!((sets(&rig, false), sets(&rig, true)), (1, 0));
}

#[test]
fn a_change_at_rest_is_made_at_once() {
    let (rig, id) = busy();
    ends(&rig, &id);
    let shown = change(&rig, &id, effort("high"));
    assert_eq!((shown.effort.as_deref(), shown.kept.len()), (Some("high"), 0));
    assert_eq!((sets(&rig, false), sets(&rig, true)), (0, 1));
}

#[test]
fn a_message_that_waits_goes_after_the_kept_changes() {
    let (rig, id) = busy();
    send(&rig, &id, "And the footer?", false);
    change(&rig, &id, effort("high"));
    change(&rig, &id, Change::Session);
    ends(&rig, &id);
    until("the prompt", || (rig.told(&id).len() == 2).then_some(()));
    assert_eq!(of(&rig, &id).kept.len(), 0);
    let last = rig.starts(&id).pop().unwrap();
    assert_eq!(
        (
            &last["effort"],
            last.get("resume").is_none_or(serde_json::Value::is_null)
        ),
        (&json!("high"), true)
    );
}

#[test]
fn a_thread_that_is_archived_after_its_turn_sends_nothing_that_waits() {
    let (rig, id) = busy();
    send(&rig, &id, "And the footer?", false);
    change(&rig, &id, Change::Archive);
    ends(&rig, &id);
    assert!(made(&rig, &id).archived);
    rig.hub.send_kept();
    assert_eq!(rig.told(&id).len(), 1);
    assert_eq!(rig.hub.world().live(&id).unwrap().record.queued(), ["And the footer?"]);
}

#[test]
fn a_kept_change_waits_for_a_message_that_joined_the_turn() {
    let rig = rig();
    restarts(&rig);
    let id = {
        let (id, _) = open(&rig);
        id
    };
    change(&rig, &id, effort("high"));
    ends(&rig, &id);
    rig.hub.mind_kept();
    assert_eq!(kinds(&of(&rig, &id)), ["effort"]);
    joins(&rig, &id);
    assert_eq!(made(&rig, &id).effort.as_deref(), Some("high"));
}

#[test]
fn a_stopped_a_failed_and_a_lost_turn_are_over_too() {
    for how in ["stop", "fail", "limit", "gone"] {
        let (rig, id) = busy();
        change(&rig, &id, effort("high"));
        match how {
            "stop" => {
                rig.call(ThreadCall::Stop { thread: id.clone() });
                tell(
                    &rig,
                    &id,
                    json!({"event": "reply", "text": "", "stop_reason": "cancelled"}),
                );
            }
            "limit" => tell(
                &rig,
                &id,
                json!({"event": "reply", "text": "You hit your limit", "stop_reason": "rate_limited"}),
            ),
            "fail" => tell(
                &rig,
                &id,
                json!({"event": "state", "state": "error", "note": "It broke"}),
            ),
            _ => exits(&rig, &id, 1),
        }
        assert_eq!(made(&rig, &id).effort.as_deref(), Some("high"), "{how}");
    }
}

#[test]
fn a_change_that_cannot_be_made_says_so_and_what_waits_still_goes() {
    let (rig, id) = busy();
    change(&rig, &id, Change::Control { from: "another".into() });
    send(&rig, &id, "And the footer?", false);
    ends(&rig, &id);
    until("the prompt", || (rig.told(&id).len() == 2).then_some(()));
    let thread = made(&rig, &id);
    assert!(!thread.control);
    assert_eq!(
        says(
            &rig,
            &id,
            "\u{201c}Control thread after this turn\u{201d} was not done: "
        ),
        1
    );
}

#[test]
fn without_shed_a_kept_change_waits_on() {
    let (rig, id) = busy();
    change(&rig, &id, effort("high"));
    let away = |_: &mut _, _| Err(RpcError::new(ErrorCode::Internal, "shed is busy"));
    rig.shed.handle(Method::Get, away);
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    rig.hub.mind_kept();
    assert_eq!(kinds(&of(&rig, &id)), ["effort"]);
    assert_eq!(says(&rig, &id, "was not done"), 0);
}

#[test]
fn a_kept_change_outlives_the_service() {
    let (rig, id) = busy();
    change(&rig, &id, effort("high"));
    let (hub, _url, _session, _runtime) = serve(&rig.shed, &kept(&rig));
    assert_eq!(kinds(hub.world().thread(&id).unwrap()), ["effort"]);
    ends(&rig, &id);
    until("the change", || {
        hub.mind_kept();
        let thread = hub.world().thread(&id).unwrap().clone();
        (thread.kept.is_empty() && thread.effort.as_deref() == Some("high")).then_some(())
    });
}

#[test]
fn a_change_that_needs_a_restart_waits_for_the_command_that_still_runs() {
    let (rig, id) = busy();
    tell(&rig, &id, json!({"event": "state", "state": "working"}));
    ends(&rig, &id);
    let left = json!([{"pid": 900_001, "ppid": 1, "elapsed_s": 60, "command": "./check"}]);
    tell(
        &rig,
        &id,
        json!({"event": "state", "state": "running", "children": left}),
    );
    assert_eq!(kinds(&change(&rig, &id, effort("high"))), ["effort"]);
    rig.hub.mind_kept();
    assert_eq!(kinds(&of(&rig, &id)), ["effort"]);
    tell(&rig, &id, json!({"event": "state", "state": "done"}));
    rig.hub.mind_left(now() + 20);
    rig.hub.mind_kept();
    assert_eq!(made(&rig, &id).effort.as_deref(), Some("high"));
}

#[test]
fn the_older_calls_are_refused_during_a_turn_as_before() {
    let (rig, id) = busy();
    let thread = || id.clone();
    let calls = [
        ThreadCall::SetEffort {
            thread: thread(),
            effort: "high".into(),
        },
        ThreadCall::Clear { thread: thread() },
        ThreadCall::Archive {
            thread: thread(),
            archived: true,
        },
    ];
    for call in calls {
        assert!(rig.session.call(call).is_err());
    }
    assert_eq!(of(&rig, &id).kept.len(), 0);
}

fn first(rig: &Rig, method: Method) -> usize {
    rig.shed.seen().iter().position(|(m, _)| *m == method).unwrap()
}

pub fn ask() -> Change {
    Change::Access { access: Access::Ask }
}

pub fn with_full_access(rig: &Rig, id: &str) {
    rig.hub.edit(id, |r| r.thread.access = Access::Full).unwrap();
}

pub fn away(rig: &Rig, method: Method, code: ErrorCode) {
    rig.shed.handle(method, move |_, _| Err(RpcError::new(code, "not now")));
}

fn commands(rig: &Rig, id: &str) {
    tell(rig, id, json!({"event": "state", "state": "working"}));
    ends(rig, id);
    let left = json!([{"pid": 900_001, "ppid": 1, "elapsed_s": 60, "command": "./check"}]);
    tell(rig, id, json!({"event": "state", "state": "running", "children": left}));
}

#[test]
fn less_access_that_is_chosen_while_the_agent_starts_counts_for_that_turn() {
    let rig = rig();
    takes_all(&rig.shed);
    let (go, gate) = channel::<()>();
    let gate = Mutex::new(gate);
    let (came, at_run) = channel::<()>();
    rig.shed.handle(Method::Run, move |w, p| {
        came.send(()).ok();
        gate.lock().unwrap().recv().ok();
        run(w, p)
    });
    let start = StartThread {
        project: Some(rig.project(false).id),
        text: "Fix the login page".into(),
        agent: "claude-acp".into(),
        access: Access::Full,
        ..StartThread::default()
    };
    let Reply::Thread { thread } = rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    at_run.recv().unwrap();
    assert_eq!(kinds(&change(&rig, &thread.id, ask())), ["access"]);
    go.send(()).unwrap();
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    let after = made(&rig, &thread.id);
    assert_eq!(after.access, Access::Ask);
    assert!(first(&rig, Method::Set) < first(&rig, Method::Send));
    assert!(first(&rig, Method::Mode) < first(&rig, Method::Send));
}

#[test]
fn less_access_inside_a_turn_is_shown_when_the_agent_really_asks() {
    for broken in [false, true] {
        let rig = rig();
        takes_all(&rig.shed);
        let id = working(&rig);
        with_full_access(&rig, &id);
        rig.hub.world().live(&id).unwrap().record.mode = Some("auto".into());
        rig.shed.with(|w| {
            let session = &mut w.terminal(&format!("ui-{id}")).unwrap().session;
            session.as_mut().unwrap().mode = Some("auto".into());
        });
        if broken {
            away(&rig, Method::Mode, ErrorCode::Internal);
        }
        let shown = change(&rig, &id, ask());
        assert_eq!((shown.access == Access::Full, shown.kept.len() == 1), (broken, broken));
        assert_eq!(rig.hub.world().live(&id).unwrap().record.mode.is_some(), broken);
    }
}

#[test]
fn asking_first_is_a_change_while_the_agent_is_in_a_mode_that_does_not_ask() {
    let (rig, id) = busy();
    rig.hub.world().live(&id).unwrap().record.mode = Some("auto".into());
    assert_eq!(kinds(&change(&rig, &id, ask())), ["access"]);
}

#[test]
fn a_change_waits_with_the_messages_while_shed_fails_and_is_then_made() {
    let (rig, id) = busy();
    send(&rig, &id, "And the footer?", false);
    change(&rig, &id, effort("high"));
    away(&rig, Method::Set, ErrorCode::Internal);
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    rig.hub.send_kept();
    assert_eq!((kinds(&of(&rig, &id)), rig.told(&id).len()), (vec!["effort"], 1));
    assert_eq!(says(&rig, &id, "was not done"), 0);
    restarts(&rig);
    rig.hub.mind_kept();
    until("the prompt", || (rig.told(&id).len() == 2).then_some(()));
    assert_eq!(made(&rig, &id).effort.as_deref(), Some("high"));
}

#[test]
fn a_change_that_fails_for_a_minute_is_let_go_and_said() {
    let (rig, id) = busy();
    change(&rig, &id, effort("high"));
    away(&rig, Method::Set, ErrorCode::Internal);
    ends(&rig, &id);
    until("the first try", || rig.hub.world().live(&id).unwrap().tried);
    rig.hub.world().live(&id).unwrap().tried = Some(now() - 61);
    rig.hub.make_kept(&id);
    assert_eq!((of(&rig, &id).kept.len(), says(&rig, &id, "was not done")), (0, 1));
}

#[test]
fn an_agent_that_cannot_be_given_less_access_is_ended() {
    let (rig, id) = busy();
    with_full_access(&rig, &id);
    change(&rig, &id, ask());
    away(&rig, Method::Set, ErrorCode::InvalidParams);
    ends(&rig, &id);
    assert_eq!(made(&rig, &id).access, Access::Ask);
    assert_eq!(says(&rig, &id, "was not done"), 0);
    let name = format!("ui-{id}");
    assert!(rig.shed.with(|w| w.terminal(&name).map_or(true, |t| t.pid.is_none())));
}

#[test]
fn an_effort_goes_to_the_agent_that_was_chosen_with_it() {
    let (rig, id) = busy();
    change(&rig, &id, effort("high"));
    let agent = Change::Agent {
        agent: "codex-acp".into(),
        model: None,
    };
    assert_eq!(kinds(&change(&rig, &id, agent)), ["agent"]);
    let shown = change(&rig, &id, effort("medium"));
    assert_eq!(kinds(&shown), ["agent", "effort"]);
    ends(&rig, &id);
    let after = made(&rig, &id);
    assert_eq!(
        (after.agent.as_str(), after.effort.as_deref()),
        ("codex-acp", Some("medium"))
    );
}

#[test]
fn a_thread_does_not_become_the_control_thread_and_leave_the_list() {
    let (rig, id) = busy();
    let control = Change::Control { from: String::new() };
    change(&rig, &id, Change::Archive);
    assert_eq!(kinds(&change(&rig, &id, control)), ["control"]);
    let thread = id.clone();
    let archive = ThreadCall::Change {
        thread,
        change: Change::Archive,
    };
    assert!(rig.session.call(archive).is_err());
}

#[test]
fn a_copy_made_during_the_turn_gets_the_access_that_was_chosen() {
    let (rig, id) = busy();
    ends(&rig, &id);
    with_full_access(&rig, &id);
    send(&rig, &id, "And the footer?", false);
    until("the prompt", || (rig.told(&id).len() == 2).then_some(()));
    begins(&rig, &id, "And the footer?");
    change(&rig, &id, ask());
    let fork = ThreadCall::Fork {
        thread: id.clone(),
        item: None,
    };
    let Reply::Thread { thread } = rig.call(fork) else {
        panic!()
    };
    assert_eq!((thread.access, of(&rig, &id).access), (Access::Ask, Access::Full));
}

#[test]
fn a_message_while_a_command_runs_takes_along_what_needs_no_restart() {
    for live in [true, false] {
        let (rig, id) = busy();
        commands(&rig, &id);
        change(&rig, &id, effort("high"));
        if live {
            takes_all(&rig.shed);
        }
        send(&rig, &id, "And the footer?", false);
        until("the prompt", || (rig.told(&id).len() == 2).then_some(()));
        if live {
            assert_eq!(made(&rig, &id).effort.as_deref(), Some("high"));
        }
        assert_eq!(of(&rig, &id).kept.is_empty(), live);
        assert_eq!(sets(&rig, true), 0, "a restart would end the command");
    }
}

#[test]
fn a_planned_move_waits_for_a_change_that_was_kept() {
    let (here, there) = (rig(), rig());
    let (project, _) = both(&here, &there);
    let far = link(&here, &there, "full");
    let id = here.start(&project, true).id;
    here.finish(&id, "Fix the login page", "Done");
    let args = [("thread", id.as_str()), ("computer", far.as_str()), ("next", "")];
    here.act("move.later", &args).unwrap();
    let kept = Kept {
        change: effort("high"),
        name: "High".into(),
        at: 1,
        keeps_mode: false,
        refused: false,
    };
    here.hub.edit(&id, |r| r.thread.keep(kept)).unwrap();
    let moved = || {
        here.hub.mind_moves();
        of(&here, &id).moved.is_some()
    };
    assert!(!moved());
    takes_all(&here.shed);
    here.hub.make_kept(&id);
    assert!(moved());
    assert_eq!(made(&here, &id).effort.as_deref(), Some("high"));
}
