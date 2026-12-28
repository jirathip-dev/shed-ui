use crate::rig::{rig, texts, until};
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::call::StartThread;
use shed_ui_core::{Reply, ThreadCall};

#[test]
fn a_side_chat_knows_the_conversation_and_goes_with_its_thread() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    rig.finish(&id, "Fix the login page", "It needs a label");
    let start = StartThread {
        text: "Which label?".into(),
        beside: Some(id.clone()),
        ..StartThread::default()
    };
    let Reply::Thread { thread: aside } = rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    assert_eq!((aside.parent.as_ref(), aside.agent.as_str()), (Some(&id), "claude-acp"));
    let sent = until("its prompt", || {
        rig.prompts().into_iter().find(|p| p.contains("Which label?"))
    });
    assert!(sent.contains("It needs a label") && sent.contains("side question"));
    let listed = |parent: &str| rig.session.store().asides(parent).len();
    until("listed", || (listed(&id) == 1).then_some(()));
    assert_eq!(rig.session.store().sections("", None).open.len(), 1);
    rig.call(ThreadCall::Delete {
        thread: id,
        remove_worktree: false,
    });
    until("both gone", || {
        rig.session.store().snapshot.threads.is_empty().then_some(())
    });
}

#[test]
fn a_fork_goes_on_from_a_reply_in_a_thread_of_its_own() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    rig.finish(&id, "Fix the login page", "First");
    let Reply::Thread { thread: fork } = rig.call(ThreadCall::Fork {
        thread: id.clone(),
        item: None,
    }) else {
        panic!()
    };
    assert_ne!(fork.id, id);
    rig.call(ThreadCall::Open {
        thread: fork.id.clone(),
    });
    assert_eq!(texts(&rig.detail(&fork.id)), ["Fix the login page", "First"]);
    rig.call(ThreadCall::Send {
        thread: fork.id,
        text: "Other way".into(),
        files: Vec::new(),
        now: false,
    });
    let sent = until("its prompt", || {
        rig.prompts().into_iter().find(|p| p.contains("Other way"))
    });
    assert!(sent.contains("First"));
}

#[test]
fn an_agent_that_forks_keeps_all_it_knows_while_the_conversation_stands_still() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    rig.finish(&id, "Fix the login page", "First");
    rig.shed.with(|w| {
        let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
        session.capabilities.fork = Some(true);
    });
    let ask = |text: &str, grown: bool| {
        let Reply::Thread { thread: fork } = rig.call(ThreadCall::Fork {
            thread: id.clone(),
            item: None,
        }) else {
            panic!()
        };
        if grown {
            rig.turn(&id, "And more", "Second");
        }
        rig.call(ThreadCall::Send {
            thread: fork.id,
            text: text.into(),
            files: Vec::new(),
            now: false,
        });
        until("its prompt", || rig.prompts().into_iter().find(|p| p.contains(text)))
    };
    let forks = || {
        let seen = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Run);
        seen.filter(|(_, p)| p["fork"] == json!("s1")).count()
    };
    assert!(!ask("Other way", false).contains("First"));
    assert_eq!(forks(), 1);
    assert!(ask("Yet another", true).contains("First"));
    assert_eq!(forks(), 1);
}

#[test]
fn a_cleared_thread_starts_a_new_session_and_a_restarted_one_keeps_it() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    let runs = || {
        let seen = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Run);
        seen.map(|(_, p)| p["resume"].clone()).collect::<Vec<_>>()
    };
    let again = |text: &str| {
        rig.call(ThreadCall::Send {
            thread: id.clone(),
            text: text.into(),
            files: Vec::new(),
            now: false,
        });
        until("the prompt", || {
            rig.prompts().iter().any(|p| p.contains(text)).then_some(())
        });
        rig.finish(&id, text, "Done");
    };
    rig.finish(&id, "Fix the login page", "First");
    rig.call(ThreadCall::Restart { thread: id.clone() });
    again("more");
    assert_eq!(runs(), [json!(null), json!("s1")]);
    rig.call(ThreadCall::Clear { thread: id.clone() });
    again("fresh");
    assert_eq!(runs()[2], json!(null));
    assert!(texts(&rig.detail(&id)).contains(&"New session".into()));
    assert!(!rig.prompts().last().unwrap().contains("First"));
}

#[test]
fn another_agent_takes_over_a_thread_and_hears_what_was_said() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    rig.finish(&id, "Fix the login page", "First");
    let change = |agent: &str| {
        rig.session.call(ThreadCall::SetAgent {
            thread: id.clone(),
            agent: agent.into(),
            model: None,
        })
    };
    assert!(change("nobody").is_err() && change("claude-acp").is_err());
    let Reply::Thread { thread } = change("codex-acp").unwrap() else {
        panic!()
    };
    assert_eq!((thread.agent.as_str(), thread.session), ("codex-acp", None));
    until("the note", || {
        let all = texts(&rig.detail(&id));
        all.iter().any(|t| t.starts_with("Now with")).then_some(())
    });
    rig.call(ThreadCall::Send {
        thread: id.clone(),
        text: "Go on".into(),
        files: Vec::new(),
        now: false,
    });
    let sent = until("its prompt", || rig.prompts().into_iter().find(|p| p.contains("Go on")));
    assert!(sent.contains("First"), "{sent}");
    let mut runs = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Run);
    let last = runs.next_back().unwrap().1;
    assert_eq!((&last["acp"], &last["resume"]), (&json!("codex-acp"), &json!(null)));
}

#[test]
fn a_fork_has_nothing_of_the_turn_it_leaves_behind() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    rig.finish(&id, "Fix the login page", "First");
    rig.hub
        .edit(&id, |r| {
            let t = &mut r.thread;
            t.limit = Some(shed_ui_core::Limit {
                since: 5,
                resets: Some(6),
                resume: Some(7),
            });
            (t.error, t.next, t.glass) = (Some("Old".into()), Some("Old".into()), Some("Old".into()));
            (t.unsent, t.merged, t.watched) = (Some(8), Some(9), true);
            t.moved = Some(shed_ui_core::Moved::default());
        })
        .unwrap();
    let Reply::Thread { thread: fork } = rig.call(ThreadCall::Fork {
        thread: id.clone(),
        item: None,
    }) else {
        panic!()
    };
    let old = rig.hub.world().thread(&id).unwrap().clone();
    let want = shed_ui_core::Thread {
        id: fork.id.clone(),
        created: fork.created,
        updated: fork.updated,
        rank: fork.rank,
        project: old.project,
        title: old.title,
        agent: old.agent,
        model: old.model,
        effort: old.effort,
        cwd: old.cwd,
        agents: old.agents,
        ..shed_ui_core::Thread::default()
    };
    assert_eq!(*fork, want);
}

#[test]
fn a_helper_of_a_side_chat_goes_and_comes_back_with_the_thread_at_the_top() {
    let rig = rig();
    let project = rig.project(false);
    let [top, aside, helper, other] = [0; 4].map(|_| rig.start(&project, false).id);
    for (id, above) in [(&aside, &top), (&helper, &aside)] {
        rig.hub.edit(id, |r| r.thread.parent = Some(above.clone())).unwrap();
    }
    let archived = || {
        let all = rig.hub.snapshot().threads;
        all.iter().filter(|t| t.archived).count()
    };
    for id in [&top, &aside, &helper] {
        crate::late::handed(&rig, id, "Fix the login page");
        rig.finish(id, "Fix the login page", "Done");
    }
    for (gone, count) in [(true, 3), (false, 0)] {
        rig.call(ThreadCall::Archive {
            thread: top.clone(),
            archived: gone,
        });
        assert_eq!(archived(), count);
    }
    rig.call(ThreadCall::Delete {
        thread: top,
        remove_worktree: false,
    });
    let left: Vec<String> = rig.hub.snapshot().threads.into_iter().map(|t| t.id).collect();
    assert_eq!(left, [other]);
}
