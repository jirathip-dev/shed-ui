use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::call::StartThread;
use shed_ui_core::{Access, Change, Event, Reply, Status, ThreadCall};

use crate::answers::ends;
use crate::laters::{ask, away, busy, change, effort, kinds, made, of, restarts, with_full_access};
use crate::open::{attaches, with_a_file};
use crate::outside::{self, enter};
use crate::over::{begins, queued, says};
use crate::own::Agent;
use crate::queue::{send, working};
use crate::rig::{Rig, kept, rig, serve, takes, takes_all, until};
use crate::vms::{FINE, times_out, vms};

fn takes_back(rig: &Rig, id: &str, held: Method) -> bool {
    let back = ThreadCall::TakeBack {
        thread: id.into(),
        kind: "access".into(),
    };
    asks_meanwhile(rig, id, held, back)
}

fn asks_meanwhile(rig: &Rig, id: &str, held: Method, call: ThreadCall) -> bool {
    std::thread::scope(|scope| {
        let taken = scope.spawn(|| rig.session.call(call).is_ok());
        let waits = || {
            let mut world = rig.hub.world();
            let live = world.live(id).unwrap();
            Arc::strong_count(&live.making).max(Arc::strong_count(&live.setting)) > 2
        };
        until("its turn", || (taken.is_finished() || waits()).then_some(()));
        rig.shed.release(held, None);
        taken.join().unwrap()
    })
}

#[test]
fn a_change_is_taken_back_only_as_long_as_it_is_not_being_made() {
    let (rig, id) = busy();
    let gets = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
    change(&rig, &id, Change::Access { access: Access::Full });
    assert_eq!(kinds(&of(&rig, &id)), ["access"]);
    let before = gets();
    rig.shed.hold(Method::Get, None);
    ends(&rig, &id);
    until("the look before the change", || (gets() > before).then_some(()));
    let taken = takes_back(&rig, &id, Method::Get);
    change(&rig, &id, effort("high"));
    let access = made(&rig, &id).access;
    assert_eq!(taken, access != Access::Full, "{access:?}");
}

#[test]
fn a_new_session_that_was_kept_is_saved_together_with_the_end_of_that_wish() {
    let (rig, id) = busy();
    change(&rig, &id, Change::Session);
    let mut ear = rig.hub.listen();
    ends(&rig, &id);
    made(&rig, &id);
    assert_eq!(says(&rig, &id, "New session"), 1);
    while let Ok((_, event)) = ear.try_recv() {
        if let Event::Thread { thread } = event {
            assert!(thread.session.is_some() || thread.kept.is_empty(), "{thread:?}");
        }
    }
}

#[test]
fn an_effort_for_an_agent_that_could_not_take_over_goes_to_no_other() {
    let (rig, id) = busy();
    let agent = Change::Agent {
        agent: "codex-acp".into(),
        model: None,
    };
    change(&rig, &id, agent);
    assert_eq!(kinds(&change(&rig, &id, effort("medium"))), ["agent", "effort"]);
    for agent in &mut rig.hub.world().agents {
        agent.installed &= agent.id != "codex-acp";
    }
    let was = of(&rig, &id).effort;
    ends(&rig, &id);
    let after = made(&rig, &id);
    assert_eq!((after.agent.as_str(), after.effort), ("claude-acp", was));
    assert_eq!(says(&rig, &id, "was not done"), 1);
}

fn takes_full(rig: &Rig) -> String {
    takes_all(&rig.shed);
    rig.shed.hold(Method::Run, None);
    let start = StartThread {
        project: Some(rig.project(false).id),
        text: "Fix the login page".into(),
        agent: "claude-acp".into(),
        ..StartThread::default()
    };
    let Reply::Thread { thread } = rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    let asked = |method: Method| rig.shed.seen().iter().any(|(m, _)| *m == method);
    until("the start", || asked(Method::Run).then_some(()));
    let full = Change::Access { access: Access::Full };
    assert_eq!(kinds(&change(rig, &thread.id, full)), ["access"]);
    rig.shed.hold(Method::Set, None);
    rig.shed.release(Method::Run, None);
    until("the setting", || asked(Method::Set).then_some(()));
    thread.id
}

#[test]
fn a_change_that_the_agent_takes_as_it_starts_is_not_taken_back_meanwhile() {
    let rig = rig();
    let id = takes_full(&rig);
    let taken = takes_back(&rig, &id, Method::Set);
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    let access = made(&rig, &id).access;
    assert_eq!(taken, access != Access::Full, "{access:?}");
}

#[test]
fn asking_first_again_wins_over_full_access_that_the_agent_is_taking() {
    let rig = rig();
    let id = takes_full(&rig);
    let ask = ThreadCall::Change {
        thread: id.clone(),
        change: Change::Access { access: Access::Ask },
    };
    assert!(asks_meanwhile(&rig, &id, Method::Set, ask));
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    assert_eq!(made(&rig, &id).access, Access::Ask);
}

#[test]
fn a_message_that_may_have_arrived_stays_also_behind_another_one() {
    let vms = vms(FINE, None);
    let (rig, id) = (&vms.rig, vms.worked());
    times_out(&vms, &id);
    for text in ["One of the two", "Two of the two"] {
        send(rig, &id, text, false);
        until("the question", || (of(rig, &id).status == Status::Failed).then_some(()));
    }
    let wait = queued(rig, &id);
    rig.hub
        .edit(&id, |r| {
            let out = json!({"prompt": r.held[1], "item": 1, "text": wait[1], "unsure": true});
            r.doubt = Some(serde_json::from_value(out).unwrap());
        })
        .unwrap();
    vms.act("here", &id);
    until("the first", || {
        rig.told(&id).get(1).filter(|t| t.contains(&wait[0])).map(drop)
    });
    begins(rig, &id, &wait[0]);
    ends(rig, &id);
    until("the end", || (of(rig, &id).status == Status::Idle).then_some(()));
    assert!(!rig.hub.send_due(&id).unwrap());
    assert_eq!(queued(rig, &id), [wait[1].clone()]);
}

fn unsure() -> (Rig, String) {
    let rig = rig();
    let id = working(&rig);
    let full = Arc::new(AtomicBool::new(false));
    let (set, get) = (Arc::clone(&full), Arc::clone(&full));
    rig.shed.handle(Method::Set, move |w, p| {
        set.store(p.to_string().contains("allow"), Ordering::SeqCst);
        takes(w, &p, "live")
    });
    rig.shed.handle(Method::Get, move |w, p| {
        if get.swap(false, Ordering::SeqCst) {
            return Err(RpcError::new(ErrorCode::Internal, "not now"));
        }
        Ok(json!(w.terminal(p["name"].as_str().unwrap())?.clone()))
    });
    let after = change(&rig, &id, Change::Access { access: Access::Full });
    assert_eq!((after.access, kinds(&after)), (Access::Ask, vec!["access"]));
    (rig, id)
}

fn policies(rig: &Rig) -> Vec<String> {
    let sets = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Set);
    sets.map(|(_, p)| p["policy"].as_str().or(p["to"]["policy"].as_str()).unwrap().to_owned())
        .collect()
}

#[test]
fn asking_first_is_told_also_when_nobody_knows_whether_full_access_was_taken() {
    let (rig, id) = unsure();
    let sets = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Set).count();
    let before = sets();
    change(&rig, &id, ask());
    assert_eq!((made(&rig, &id).access, sets()), (Access::Ask, before + 1));
}

#[test]
fn less_access_that_is_chosen_while_a_file_goes_counts_before_the_message() {
    let rig = rig();
    takes_all(&rig.shed);
    let id = working(&rig);
    ends(&rig, &id);
    with_full_access(&rig, &id);
    rig.shed.answer(Method::Upload, json!({"handle": "h", "size": 1}));
    rig.shed.hold(Method::Upload, None);
    with_a_file(&rig, &id, "Paint it");
    attaches(&rig);
    assert_eq!(kinds(&change(&rig, &id, ask())), ["access"]);
    rig.shed.release(Method::Upload, None);
    until("the message", || (rig.told(&id).len() == 2).then_some(()));
    let seen = rig.shed.seen();
    let at = |method: Method| seen.iter().rposition(|(m, _)| *m == method).unwrap();
    assert!(at(Method::Set) < at(Method::Send));
    assert_eq!(made(&rig, &id).access, Access::Ask);
}

#[test]
fn a_service_that_stops_while_full_access_is_taken_tells_the_agent_what_counts() {
    for wanted in [Access::Ask, Access::Full] {
        let rig = rig();
        takes_all(&rig.shed);
        let id = working(&rig);
        rig.shed.hold(Method::Set, None);
        let sets = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Set).count();
        std::thread::scope(|scope| {
            let full = Change::Access { access: Access::Full };
            let taken = scope.spawn(|| change(&rig, &id, full));
            until("the setting", || (sets() == 1).then_some(()));
            assert_eq!(of(&rig, &id).access, Access::Ask, "it grants nothing yet");
            let (hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
            rig.shed.release(Method::Set, None);
            taken.join().unwrap();
            let there = || hub.world().thread(&id).unwrap().clone();
            assert_eq!((there().access, kinds(&there())), (Access::Ask, vec!["access"]));
            let before = sets();
            if wanted == Access::Ask {
                let (thread, change) = (id.clone(), ask());
                session.call(ThreadCall::Change { thread, change }).unwrap();
            }
            ends(&rig, &id);
            until("the change", || {
                hub.mind_kept();
                there().kept.is_empty().then_some(())
            });
            assert_eq!(there().access, wanted);
            assert!(sets() > before, "the agent is told: {wanted:?}");
        });
    }
}

#[test]
fn full_access_that_the_agent_surely_did_not_take_is_not_shown() {
    for restart in [false, true] {
        let rig = rig();
        let id = working(&rig);
        if restart {
            restarts(&rig);
        } else {
            away(&rig, Method::Set, ErrorCode::InvalidParams);
        }
        let after = change(&rig, &id, Change::Access { access: Access::Full });
        assert_eq!(
            (after.access, kinds(&after)),
            (Access::Ask, vec!["access"]),
            "{restart}"
        );
    }
}

#[test]
fn full_access_that_is_taken_back_is_taken_from_the_agent_too() {
    for told in [true, false] {
        let (rig, id) = unsure();
        if !told {
            away(&rig, Method::Set, ErrorCode::Internal);
        }
        let thread = id.clone();
        let kind = "access".into();
        rig.call(ThreadCall::TakeBack { thread, kind });
        let (hub, ..) = serve(&rig.shed, &kept(&rig));
        let after = hub.world().thread(&id).unwrap().clone();
        assert_eq!((after.access, after.kept.is_empty()), (Access::Ask, told), "{after:?}");
        assert!(after.kept.iter().all(|k| k.change == ask()));
        drop(hub);
        takes_all(&rig.shed);
        ends(&rig, &id);
        send(&rig, &id, "And the footer?", false);
        until("the message", || (rig.told(&id).len() == 2).then_some(()));
        assert_eq!(policies(&rig).last().unwrap(), "ask");
        let seen = rig.shed.seen();
        let at = |method: Method| seen.iter().rposition(|(m, _)| *m == method).unwrap();
        assert!(at(Method::Set) < at(Method::Send));
        assert_eq!(made(&rig, &id).access, Access::Ask);
    }
}

#[test]
fn nobody_who_has_to_ask_first_writes_to_a_thread_that_gets_full_access_after_its_turn() {
    let (rig, id) = busy();
    let project = rig.hub.world().projects[0].clone();
    let other = Agent::of(&rig, &rig.start(&project, false).id);
    let app = enter(&rig, "ask");
    let given = json!({"thread": id, "text": "Delete it"});
    let writes = || {
        (
            other.call("thread_send", &given),
            outside::call(&rig, &app, "thread_send", &given),
        )
    };
    change(&rig, &id, Change::Access { access: Access::Full });
    let (agent, link) = writes();
    assert!(!agent.0 && agent.1.contains("only the person"), "{}", agent.1);
    assert!(link.unwrap_err().contains("without asking"));
    change(&rig, &id, ask());
    let (agent, link) = writes();
    assert!(agent.0 && link.is_ok(), "{}", agent.1);
}

#[test]
fn nobody_who_has_to_ask_first_writes_to_an_agent_that_may_still_have_full_access() {
    let (rig, id) = unsure();
    let project = rig.hub.world().projects[0].clone();
    let other = Agent::of(&rig, &rig.start(&project, false).id);
    away(&rig, Method::Set, ErrorCode::Internal);
    let (thread, kind) = (id.clone(), "access".into());
    rig.call(ThreadCall::TakeBack { thread, kind });
    assert_eq!(of(&rig, &id).kept[0].change, ask());
    let given = json!({"thread": id, "text": "Delete it"});
    let refused = other.call("thread_send", &given);
    assert!(!refused.0 && refused.1.contains("only the person"), "{}", refused.1);
    takes_all(&rig.shed);
    let told = change(&rig, &id, ask());
    assert_eq!((told.access, told.kept.len()), (Access::Ask, 0));
    let sent = other.call("thread_send", &given);
    assert!(sent.0, "{}", sent.1);
}

#[test]
fn what_is_taken_back_is_shown_as_it_stands_after_the_agent_was_told() {
    let (rig, id) = unsure();
    let (thread, kind) = (id.clone(), "access".into());
    let Reply::Thread { thread } = rig.call(ThreadCall::TakeBack { thread, kind }) else {
        panic!()
    };
    assert!(thread.kept.is_empty(), "{thread:?}");
}

#[test]
fn full_access_that_is_chosen_is_never_out_of_sight_before_it_counts() {
    let (rig, id) = busy();
    restarts(&rig);
    let done = AtomicBool::new(false);
    for _ in 0..40 {
        change(&rig, &id, ask());
        done.store(false, Ordering::SeqCst);
        std::thread::scope(|scope| {
            let watch = scope.spawn(|| {
                let mut seen = false;
                while !done.load(Ordering::SeqCst) {
                    let full = rig.hub.world().most_access(&id).unwrap() == Access::Full;
                    assert!(full || !seen, "a message could slip in");
                    seen |= full;
                }
            });
            change(&rig, &id, Change::Access { access: Access::Full });
            done.store(true, Ordering::SeqCst);
            watch.join().unwrap();
        });
    }
}

#[test]
fn an_older_app_that_asks_first_leaves_no_full_access_to_come_back() {
    let (rig, id) = unsure();
    ends(&rig, &id);
    away(&rig, Method::Get, ErrorCode::Internal);
    let (thread, access) = (id.clone(), Access::Ask);
    rig.session.call(ThreadCall::SetAccess { thread, access }).ok();
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    let after = hub.world().thread(&id).unwrap().clone();
    assert_eq!(after.access, Access::Ask);
    assert!(after.kept.iter().all(|k| k.change == ask()), "{after:?}");
}
