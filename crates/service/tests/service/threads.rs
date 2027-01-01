use crate::outbox::quiet;
use crate::rig::{kept, rig, ring, rows, serve, takes, takes_all, texts, until};
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_client::Link;
use shed_ui_core::call::StartThread;
use shed_ui_core::store::Sections;
use shed_ui_core::{Access, Event, GitCall, Reach, Reply, Status, ThreadCall};
use std::path::Path;

#[test]
fn a_thread_runs_streams_and_ends_unread() {
    let rig = rig();
    let project = rig.project(true);
    let thread = rig.start(&project, true);
    assert_eq!(texts(&rig.detail(&thread.id)), ["Fix the login page"]);
    until("the prompt", || {
        rig.prompts()
            .first()
            .filter(|p| p.contains("Fix the login page"))
            .cloned()
    });
    assert!(Path::new(&thread.cwd).join("a.txt").exists());
    assert!(thread.branch.unwrap().starts_with("shed-ui/fix-the-login-page-"));
    rig.emit(
        &thread.id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    rig.emit(&thread.id, json!({"event": "text", "text": "On "}));
    rig.emit(&thread.id, json!({"event": "text", "text": "it"}));
    until("streamed text", || {
        (texts(&rig.detail(&thread.id)) == ["Fix the login page", "On it"]).then_some(())
    });
    assert_eq!(rig.detail(&thread.id).thread.status, Status::Working);
    rig.emit(
        &thread.id,
        json!({"event": "reply", "text": "On it", "stop_reason": "end_turn"}),
    );
    let done = until("the end", || {
        Some(rig.detail(&thread.id)).filter(|d| d.thread.status == Status::Idle)
    });
    assert!(done.thread.unread);
    assert_eq!(done.thread.session.as_deref(), Some("s1"));
    assert_eq!(texts(&done), ["Fix the login page", "On it"]);
}

#[test]
fn a_prompt_sent_during_a_turn_waits_and_goes_out_after_it() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    for text in ["second", "third"] {
        rig.call(ThreadCall::Send {
            thread: id.clone(),
            text: text.into(),
            files: Vec::new(),
            now: false,
        });
    }
    rig.call(ThreadCall::Unqueue {
        thread: id.clone(),
        index: 1,
        key: None,
    });
    until("the queue", || (rig.detail(&id).queued == ["second"]).then_some(()));
    assert_eq!(rig.prompts().len(), 1);
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    until("the held prompt", || {
        rig.prompts().get(1).filter(|p| p.contains("second")).cloned()
    });
    assert_eq!(rig.detail(&id).queued, [""; 0]);
}

#[test]
fn a_service_restart_keeps_the_card_of_a_thread_that_waits() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    let request = json!({"event": "approval_request", "id": "7", "tool": "ls", "options": []});
    rig.emit(&id, request.clone());
    let first = until("the card", || rig.detail(&id).approval);
    assert_eq!(first.id, "7");
    let (hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    let card = || session.store().details.get(&id)?.approval.clone();
    assert_eq!(until("the card again", card), first);
    let heard = || hub.world().live(&id).unwrap().heard;
    let before = heard();
    rig.emit(&id, request.clone());
    until("the repeated permission", || (heard() > before).then_some(()));
    assert_eq!(hub.world().live(&id).unwrap().waiting().as_ref(), Some(&first));
    rig.emit(&id, json!({"event": "approved", "id": "7", "option": "allow-once"}));
    let working = || Some(session.store().details[&id].clone()).filter(|d| d.thread.status == Status::Working);
    assert_eq!(until("working", working).approval, None);
    rig.emit(&id, request);
    assert!(until("a new permission", card).asking > first.asking);
}

#[test]
fn a_service_restart_loses_nothing_said_while_it_was_away() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    rig.emit(&id, json!({"event": "text", "text": "Half "}));
    until("half", || {
        texts(&rig.detail(&id)).contains(&"Half ".to_owned()).then_some(())
    });
    let data = kept(&rig);
    rig.emit(&id, json!({"event": "text", "text": "and done"}));
    rig.emit(
        &id,
        json!({"event": "reply", "text": "Half and done", "stop_reason": "end_turn"}),
    );
    let (_hub, _url, session, _runtime) = serve(&rig.shed, &data);
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    let ended = || Some(session.store().details[&id].clone()).filter(|d| d.thread.status == Status::Idle);
    assert_eq!(
        texts(&until("caught up", ended)),
        ["Fix the login page", "Half and done"]
    );
}

#[test]
fn an_agent_that_dies_ends_its_turn_and_the_next_prompt_resumes_its_session() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.turn(&id, "Fix the login page", "Done");
    until("idle", || (rig.detail(&id).thread.status == Status::Idle).then_some(()));
    rig.shed.with(|w| w.exit(&format!("ui-{id}"), 0)).unwrap();
    rig.call(ThreadCall::Send {
        thread: id.clone(),
        text: "more".into(),
        files: Vec::new(),
        now: false,
    });
    until("the resumed prompt", || rig.prompts().get(1).cloned());
    let runs: Vec<_> = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Run).collect();
    assert_eq!(runs[1].1["resume"], json!("s1"));
    rig.shed.with(|w| w.exit(&format!("ui-{id}"), 1)).unwrap();
    until("stopped", || (!rig.detail(&id).thread.status.busy()).then_some(()));
}

#[test]
fn asking_first_holds_whatever_mode_the_agent_starts_in() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    let calls: Vec<Method> = rig.shed.seen().into_iter().map(|(m, _)| m).collect();
    let at = |method| calls.iter().position(|m| *m == method).unwrap();
    assert!(at(Method::Run) < at(Method::Mode) && at(Method::Mode) < at(Method::Send));
    let modes = || {
        let seen = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Mode);
        seen.map(|(_, p)| p["mode"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(modes(), ["default"]);
    rig.call(ThreadCall::SetMode {
        thread: id.clone(),
        mode: "auto".into(),
    });
    rig.turn(&id, "Fix the login page", "Done");
    until("idle", || (rig.detail(&id).thread.status == Status::Idle).then_some(()));
    rig.shed.with(|w| w.exit(&format!("ui-{id}"), 0)).unwrap();
    rig.call(ThreadCall::Send {
        thread: id,
        text: "more".into(),
        files: Vec::new(),
        now: false,
    });
    until("the resumed prompt", || rig.prompts().get(1).cloned());
    assert_eq!(modes(), ["default", "auto"]);
}

#[test]
fn a_changed_mode_is_told_even_when_the_agent_sends_no_event() {
    let rig = rig();
    takes_all(&rig.shed);
    let id = rig.start(&rig.project(false), false).id;
    until("the prompt", || rig.prompts().first().cloned());
    rig.turn(&id, "Fix the login page", "Done");
    until("idle", || (rig.detail(&id).thread.status == Status::Idle).then_some(()));
    let mut events = rig.hub.listen();
    let mut told = |call| {
        rig.call(call);
        let told = std::iter::from_fn(|| events.try_recv().ok()).filter_map(|(_, event)| match event {
            Event::Offers { mode, .. } => mode,
            _ => None,
        });
        told.last()
    };
    for silent in [false, true] {
        if silent {
            rig.shed.handle(Method::Set, |w, p| {
                let session = w.terminal(p["name"].as_str().unwrap())?.session.as_mut();
                session.unwrap().mode = Some("default".into());
                takes(w, &p, "live")
            });
        }
        let (thread, mode) = (id.clone(), "auto".into());
        assert_eq!(told(ThreadCall::SetMode { thread, mode }).as_deref(), Some("auto"));
        let (thread, access) = (id.clone(), Access::Ask);
        let now = told(ThreadCall::SetAccess { thread, access });
        assert_eq!(now.as_deref(), Some("default"), "{silent}");
    }
}

#[test]
fn a_mode_can_be_picked_before_the_first_message() {
    let rig = rig();
    let project = rig.project(false);
    rig.start(&project, false);
    let agents = || rig.session.store().snapshot.agents.clone();
    let known = until("what the agent offers", || {
        let agent = agents().into_iter().find(|a| a.id == "claude-acp")?;
        (agent.modes.len() == 2).then_some(agent.modes)
    });
    assert_eq!((known[0].id.as_str(), known[0].name.as_str()), ("default", "Manual"));
    until("the first prompt", || rig.prompts().first().cloned());
    let before = rig.shed.seen().len();
    rig.call(ThreadCall::Start(StartThread {
        project: Some(project.id),
        text: "Look around".into(),
        agent: "claude-acp".into(),
        access: Access::Full,
        mode: Some("default".into()),
        ..StartThread::default()
    }));
    until("the prompt", || (rig.prompts().len() == 2).then_some(()));
    let seen = rig.shed.seen().split_off(before);
    let modes: Vec<_> = seen.iter().filter(|(m, _)| *m == Method::Mode).collect();
    assert_eq!((modes.len(), &modes[0].1["mode"]), (1, &json!("default")));
}

#[test]
fn asking_first_waits_for_an_agent_that_tells_its_modes_late() {
    let rig = rig();
    let early = json!({"id": "s1", "capabilities": {"mode": true}});
    rig.shed.handle(Method::Run, move |w, p| {
        let name = w.run(serde_json::from_value(p).unwrap())?.name;
        w.write(&name, "ACP session ready\n");
        let info = w.terminal(&name)?;
        info.session = Some(serde_json::from_value(early.clone()).unwrap());
        Ok(json!(info.clone()))
    });
    let looks = std::sync::atomic::AtomicUsize::new(0);
    rig.shed.handle(Method::Get, move |w, p| {
        let seen = looks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let info = w.terminal(p["name"].as_str().unwrap())?;
        if seen > 1
            && let Some(session) = &mut info.session
            && session.modes.is_empty()
        {
            session.mode = Some("auto".into());
            session.modes = ["default", "auto"]
                .map(|m| [m.into(), m.into(), String::new()])
                .to_vec();
        }
        Ok(json!(info.clone()))
    });
    rig.start(&rig.project(false), false);
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    let calls: Vec<Method> = rig.shed.seen().into_iter().map(|(m, _)| m).collect();
    let at = |method| calls.iter().position(|m| *m == method);
    assert!(at(Method::Mode).is_some() && at(Method::Mode) < at(Method::Send));
}

#[test]
fn asking_first_sends_nothing_before_the_agent_confirms_the_mode() {
    let rig = rig();
    rig.shed.answer(Method::Mode, json!({}));
    rig.shed.handle(Method::Get, |w, p| {
        ring();
        Ok(json!(w.terminal(p["name"].as_str().unwrap())?.clone()))
    });
    let id = rig.start(&rig.project(false), false).id;
    let name = format!("ui-{id}");
    until("looks after the mode", || {
        let calls: Vec<Method> = rig.shed.seen().into_iter().map(|(m, _)| m).collect();
        let after = calls.iter().skip_while(|m| **m != Method::Mode);
        (after.filter(|m| **m == Method::Get).count() > 1).then_some(())
    });
    assert_eq!(rig.prompts().len(), 0);
    rig.shed
        .with(|w| {
            w.terminal(&name)?.session.as_mut().unwrap().mode = Some("default".into());
            Ok::<_, shed_client::proto::RpcError>(())
        })
        .unwrap();
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
}

#[test]
fn asking_first_also_holds_for_an_agent_already_running() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    until("the first prompt", || rig.prompts().first().cloned());
    rig.turn(&id, "Fix the login page", "Done");
    until("idle", || (rig.detail(&id).thread.status == Status::Idle).then_some(()));
    rig.shed
        .with(|w| {
            let info = w.terminal(&format!("ui-{id}"))?;
            info.session.as_mut().unwrap().mode = Some("auto".into());
            Ok::<_, shed_client::proto::RpcError>(())
        })
        .unwrap();
    rig.call(ThreadCall::Send {
        thread: id,
        text: "more".into(),
        files: Vec::new(),
        now: false,
    });
    until("the second prompt", || rig.prompts().get(1).cloned());
    let calls: Vec<Method> = rig.shed.seen().into_iter().map(|(m, _)| m).collect();
    let last = |method| calls.iter().rposition(|m| *m == method).unwrap();
    assert_eq!(calls.iter().filter(|m| **m == Method::Mode).count(), 2);
    assert!(last(Method::Mode) < last(Method::Send));
}

#[test]
fn a_launch_that_fails_says_why() {
    let rig = rig();
    let project = rig.project(false);
    let why = shed_client::proto::RpcError::new(shed_client::proto::ErrorCode::SpawnFailed, "no such agent");
    rig.shed.fail(Method::Run, why);
    let id = rig.start(&project, false).id;
    let failed = until("failed", || {
        Some(rig.detail(&id).thread).filter(|t| t.status == Status::Failed)
    });
    assert!(failed.error.unwrap().contains("no such agent"));
}

#[test]
fn a_snoozed_thread_comes_back_in_time_or_when_its_agent_finishes_and_an_archived_one_can_be_restored() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    let snooze = |until| {
        rig.call(ThreadCall::Snooze {
            thread: id.clone(),
            until,
        })
    };
    let thread = || rig.session.store().thread(&id).unwrap().clone();
    snooze(Some(shed_ui_service::now() + 9_999));
    rig.finish(&id, "Fix the login page", "Done");
    assert_eq!((thread().snoozed, thread().unread), (None, true));
    snooze(Some(shed_ui_service::now() + 60));
    rig.hub.tidy(shed_ui_service::now());
    assert_eq!(rows(&rig.page("threads/snoozed")).len(), 1);
    rig.hub.tidy(shed_ui_service::now() + 61);
    until("awake", || thread().snoozed.is_none().then_some(()));
    rig.call(ThreadCall::Archive {
        thread: id.clone(),
        archived: true,
    });
    assert_eq!(
        rig.session.store().sections(&Reach::Here, "", None),
        Sections::default()
    );
    rig.act("threads.restore", &[("id", &id)]).unwrap();
    until("restored", || (!thread().archived).then_some(()));
}

#[test]
fn deleting_a_thread_removes_its_worktree_only_when_asked() {
    let rig = rig();
    let project = rig.project(true);
    let (keep, drop) = (rig.start(&project, true), rig.start(&project, true));
    until("both prompts", || (rig.prompts().len() == 2).then_some(()));
    rig.call(ThreadCall::Delete {
        thread: keep.id,
        remove_worktree: false,
    });
    rig.call(ThreadCall::Delete {
        thread: drop.id,
        remove_worktree: true,
    });
    assert!(Path::new(&keep.cwd).exists());
    assert!(!Path::new(&drop.cwd).exists());
    until("gone", || rig.session.store().snapshot.threads.is_empty().then_some(()));
}

#[test]
fn a_thread_that_could_not_be_deleted_keeps_what_its_turns_changed() {
    let rig = rig();
    let thread = rig.start(&rig.project(true), true);
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.finish(&thread.id, "Fix the login page", "Done");
    let file = Path::new(&thread.cwd).join("a.txt");
    std::fs::write(&file, "after\n").unwrap();
    let item = rig.detail(&thread.id).items[0].id;
    let delete = || ThreadCall::Delete {
        thread: thread.id.clone(),
        remove_worktree: true,
    };
    assert!(rig.session.call(delete()).is_err());
    let Reply::Text { text } = rig.call(GitCall::TurnDiff {
        thread: thread.id.clone(),
        item,
    }) else {
        panic!("no diff")
    };
    assert!(text.contains("+after"), "{text}");
    let repo = rig.hub.snapshot().projects.remove(0).path;
    let copies = || crate::leaving::sh(Path::new(&repo), "git for-each-ref refs/shed-ui | wc -l");
    assert_eq!(copies().trim(), "1");
    std::fs::write(&file, "one\n").unwrap();
    rig.call(delete());
    assert_eq!(copies().trim(), "0");
}

#[test]
fn a_thread_is_there_when_it_was_opened_while_everything_is_loaded_again() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    for _ in 0..60 {
        rig.session.close(&id);
        rig.hub.emit(Event::Resync);
        let opened = rig.session.call(ThreadCall::Open { thread: id.clone() });
        assert!(rig.session.store().details.contains_key(&id), "{opened:?}");
    }
}

#[test]
fn an_app_that_falls_behind_what_is_told_loads_everything_again() {
    let rig = rig();
    let id = quiet(&rig);
    let title = || rig.session.store().thread(&id).map(|t| t.title.clone());
    let mut world = rig.hub.world();
    world.keep(&id, |r| r.thread.title = "Nobody told".into()).unwrap();
    drop(world);
    assert_ne!(title().as_deref(), Some("Nobody told"));
    until("what no event told", || {
        for _ in 0..5_000 {
            let (thread, text) = ("elsewhere".into(), "x".into());
            rig.hub.emit(Event::Delta { thread, item: 1, text });
        }
        assert_eq!(rig.session.link(), Link::Online, "it heard that on the same line");
        (title()? == "Nobody told").then_some(())
    });
}
