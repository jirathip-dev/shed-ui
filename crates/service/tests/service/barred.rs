use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use shed_client::fake::Server;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Access, Change, Status, ThreadCall};
use shed_ui_service::Hub;

use crate::answers::ends;
use crate::control::control;
use crate::helpers::pair;
use crate::late::{is, steers};
use crate::laters::{ask, away, busy, change, kinds, made, of, restarts, with_full_access};
use crate::outside::{self, enter};
use crate::over::{begins, queued, says};
use crate::own::Agent;
use crate::queue::{send, working};
use crate::rig::{Rig, kept, rig, run, serve, takes, takes_all, until};

const FULL: Change = Change::Access { access: Access::Full };
const WORDS: &str = "Delete it";

fn beside(rig: &Rig) -> (String, Agent) {
    let project = rig.hub.world().projects[0].clone();
    let id = rig.start(&project, false).id;
    let agent = Agent::of(rig, &id);
    until("the prompt", || (rig.told(&id).len() == 1).then_some(()));
    begins(rig, &id, "Fix the login page");
    (id, agent)
}

fn sets(shed: &Server) -> usize {
    shed.seen().iter().filter(|(m, _)| *m == Method::Set).count()
}

fn waits_for_the_person(hub: &Hub, id: &str) -> bool {
    let mut world = hub.world();
    let record = &world.live(id).unwrap().record;
    let waits = matches!(&record.queued()[..], [one] if one.ends_with(WORDS));
    waits && record.held[0].by_hand && record.thread.status == Status::Idle
}

fn is_at_rest_with_full_access(hub: &Hub, id: &str) {
    until("full access", || {
        let thread = hub.world().thread(id).unwrap().clone();
        (thread.access == Access::Full && thread.kept.is_empty() && !thread.active()).then_some(())
    });
}

#[test]
fn an_agent_that_was_told_to_ask_first_counts_as_one_also_before_that_is_known() {
    let rig = rig();
    let id = working(&rig);
    let (own, agent) = beside(&rig);
    for thread in [&id, &own] {
        with_full_access(&rig, thread);
    }
    let given = json!({"thread": id, "text": WORDS});
    assert!(agent.call("thread_send", &given).0);
    takes_all(&rig.shed);
    away(&rig, Method::Get, ErrorCode::Internal);
    let after = change(&rig, &own, ask());
    assert_eq!((after.access, kinds(&after)), (Access::Full, vec!["access"]));
    let refused = agent.call("thread_send", &given);
    assert!(!refused.0 && refused.1.contains("only the person"), "{}", refused.1);
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    assert!(hub.world().reach(&own, &id).is_err(), "nor after a restart");
}

#[test]
fn a_message_that_waits_already_does_not_go_to_an_agent_that_gets_full_access() {
    for restart in [false, true] {
        for link in [false, true] {
            let (rig, id) = busy();
            let given = json!({"thread": id, "text": WORDS});
            if link {
                let app = enter(&rig, "ask");
                outside::call(&rig, &app, "thread_send", &given).unwrap();
            } else {
                assert!(beside(&rig).1.call("thread_send", &given).0);
            }
            change(&rig, &id, FULL);
            assert_eq!(says(&rig, &id, "waits here for you"), 1);
            let again = restart.then(|| serve(&rig.shed, &kept(&rig)));
            ends(&rig, &id);
            let hub = again.as_ref().map_or(&rig.hub, |(hub, ..)| hub);
            is_at_rest_with_full_access(hub, &id);
            hub.send_due(&id).unwrap();
            hub.send_left();
            assert!(waits_for_the_person(hub, &id), "{restart} {link}");
            assert_eq!(rig.told(&id).len(), 1);
        }
    }
}

#[test]
fn a_message_that_waits_for_the_person_goes_when_they_send_it_or_take_full_access_back() {
    for sends in [true, false] {
        let (rig, id) = busy();
        let given = json!({"thread": id, "text": WORDS});
        assert!(beside(&rig).1.call("thread_send", &given).0);
        change(&rig, &id, FULL);
        ends(&rig, &id);
        is_at_rest_with_full_access(&rig.hub, &id);
        assert_eq!(says(&rig, &id, "lets the message go"), 1);
        assert!(waits_for_the_person(&rig.hub, &id));
        if sends {
            let (thread, index, key) = (id.clone(), 0, None);
            rig.call(ThreadCall::Hurry { thread, index, key });
        } else {
            change(&rig, &id, ask());
        }
        until("the message", || (rig.told(&id).len() == 2).then_some(()));
        assert!(rig.told(&id)[1].contains(WORDS) && queued(&rig, &id).is_empty());
        assert_eq!(of(&rig, &id).access == Access::Full, sends);
    }
}

#[test]
fn full_access_waits_for_the_end_of_a_turn_that_somebody_began_who_has_to_ask_first() {
    let rig = rig();
    takes_all(&rig.shed);
    let id = working(&rig);
    let agent = Agent::of(&rig, &id);
    rig.shed.hold(Method::Run, None);
    let started = agent
        .call("thread_start", &json!({"prompt": WORDS, "project": "repo"}))
        .1;
    let new = started.strip_prefix("Started as thread ").unwrap().to_owned();
    assert_eq!(kinds(&change(&rig, &new, FULL)), ["access"]);
    rig.shed.release(Method::Run, None);
    until("the prompt", || (rig.told(&new).len() == 1).then_some(()));
    begins(&rig, &new, WORDS);
    rig.hub.mind_kept();
    let during = of(&rig, &new);
    assert_eq!((during.access, sets(&rig.shed)), (Access::Ask, 0));
    ends(&rig, &new);
    assert_eq!(made(&rig, &new).access, Access::Full);
}

#[test]
fn full_access_waits_when_an_urgent_message_of_such_an_agent_is_on_its_way() {
    let rig = rig();
    takes_all(&rig.shed);
    let own = working(&rig);
    let agent = Agent::of(&rig, &own);
    let work = json!({"prompt": "Look", "wait": false});
    let started = agent.call("delegate", &work).1;
    let id = started.rsplit(' ').next().unwrap().to_owned();
    until("the prompt", || (rig.told(&id).len() == 1).then_some(()));
    begins(&rig, &id, "Look");
    ends(&rig, &id);
    send(&rig, &id, "And now for me", false);
    begins(&rig, &id, "And now for me");
    steers(&rig, &id);
    let before = rig.told(&id).len();
    rig.shed.hold(Method::Send, None);
    let urgent = json!({"thread": id, "text": WORDS, "urgent": true});
    std::thread::scope(|scope| {
        let sent = scope.spawn(|| agent.call("thread_send", &urgent));
        until("the message", || (rig.told(&id).len() > before).then_some(()));
        let chosen = scope.spawn(|| change(&rig, &id, FULL));
        assert_eq!(sets(&rig.shed), 0);
        rig.shed.release(Method::Send, None);
        assert!(sent.join().unwrap().0);
        let during = chosen.join().unwrap();
        assert_eq!((during.access, kinds(&during)), (Access::Ask, vec!["access"]));
    });
    assert_eq!(sets(&rig.shed), 0);
}

#[test]
fn a_task_of_an_agent_that_had_to_ask_first_goes_to_no_thread_with_full_access() {
    for here in [true, false] {
        let rig = rig();
        restarts(&rig);
        let own = working(&rig);
        let agent = Agent::of(&rig, &own);
        let task = json!({"name": "Sweep", "prompt": WORDS, "when": "every", "minutes": 90, "to": "one", "here": here});
        let saved = agent.call("task_save", &task);
        assert!(saved.0, "{}", saved.1);
        let task = rig.hub.schedules().pop().unwrap().id;
        let id = if here {
            own
        } else {
            let id = rig.act("schedule.run", &[("id", &task)]).unwrap().thread.unwrap();
            until("the prompt", || (rig.told(&id).len() == 1).then_some(()));
            begins(&rig, &id, WORDS);
            id
        };
        change(&rig, &id, FULL);
        ends(&rig, &id);
        assert_eq!(made(&rig, &id).access, Access::Full);
        let told = rig.told(&id).len();
        let refused = rig.act("schedule.run", &[("id", &task)]).unwrap_err().to_string();
        assert!(refused.contains("Save the task again"), "{refused}");
        assert_eq!((rig.told(&id).len(), queued(&rig, &id).len()), (told, 0));
        change(&rig, &id, ask());
        rig.act("schedule.run", &[("id", &task)]).unwrap();
        until("the prompt", || (rig.told(&id).len() > told).then_some(()));
    }
}

#[test]
fn a_request_to_another_computer_carries_no_right_that_was_taken_meanwhile() {
    let pair = pair();
    with_full_access(&pair.here, &pair.id);
    takes_all(&pair.here.shed);
    pair.road.waits.store(false, Ordering::SeqCst);
    let before = pair.there.hub.world().threads.len();
    let given = json!({"prompt": WORDS, "project": "repo", "computer": pair.far});
    let (fine, said) = std::thread::scope(|scope| {
        let door = pair.road.gate.lock().unwrap();
        let start = scope.spawn(|| pair.agent.call("thread_start", &given));
        until("the look", || pair.road.waits.load(Ordering::SeqCst).then_some(()));
        assert_eq!(change(&pair.here, &pair.id, ask()).access, Access::Ask);
        drop(door);
        start.join().unwrap()
    });
    let world = pair.there.hub.world();
    assert!(world.threads.values().all(|l| l.record.thread.access == Access::Ask));
    assert!(fine || said.contains("ask first"), "{said}");
    assert_eq!(world.threads.len() > before, fine);
}

#[test]
fn an_agent_that_turns_out_to_have_full_access_after_a_restart_is_told_to_ask_first() {
    let rig = rig();
    let id = working(&rig);
    let (own, _) = beside(&rig);
    rig.shed.with(|w| {
        let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
        session.policy = serde_json::from_value(json!("allow")).unwrap();
    });
    takes_all(&rig.shed);
    rig.shed.hold(Method::Set, None);
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    assert!(hub.world().reach(&own, &id).is_err());
    rig.shed.release(Method::Set, None);
    until("the change", || {
        hub.world().thread(&id).unwrap().kept.is_empty().then_some(())
    });
    assert_eq!(sets(&rig.shed), 1);
    assert!(hub.world().reach(&own, &id).is_ok());
}

fn at_rest(rig: &Rig) -> (String, Agent) {
    let id = working(rig);
    let agent = beside(rig).1;
    ends(rig, &id);
    is(rig, &id, Status::Idle);
    (id, agent)
}

#[test]
fn a_message_meets_what_the_agent_really_may_do_and_not_what_its_thread_says() {
    for found in ["allow", "nothing", "no mode"] {
        let rig = rig();
        let (id, agent) = at_rest(&rig);
        rig.shed.with(|w| {
            let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
            match found {
                "no mode" => (session.mode, session.modes) = (None, Vec::new()),
                "nothing" => session.policy = None,
                _ => session.policy = serde_json::from_value(json!(found)).unwrap(),
            }
        });
        takes_all(&rig.shed);
        rig.shed.hold(Method::Set, None);
        assert!(agent.call("thread_send", &json!({"thread": id, "text": WORDS})).0);
        until("the note", || {
            (says(&rig, &id, "waits here for you") == 1).then_some(())
        });
        assert_eq!((rig.told(&id).len(), queued(&rig, &id).len()), (1, 1), "{found}");
        rig.shed.release(Method::Set, None);
        if found == "no mode" {
            until("the wait", || waits_for_the_person(&rig.hub, &id).then_some(()));
            let (thread, index, key) = (id.clone(), 0, None);
            rig.call(ThreadCall::Hurry { thread, index, key });
        } else {
            rig.hub.mind_kept();
        }
        until("the message", || (rig.told(&id).len() == 2).then_some(()));
    }
}

#[test]
fn a_message_waits_when_its_sender_has_to_ask_first_by_now_or_nobody_can_know() {
    for sender in ["less", "gone", "not written down"] {
        let rig = rig();
        takes_all(&rig.shed);
        let id = working(&rig);
        let (own, agent) = beside(&rig);
        for thread in [&id, &own] {
            with_full_access(&rig, thread);
        }
        rig.shed.with(|w| {
            let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
            session.policy = serde_json::from_value(json!("allow")).unwrap();
        });
        if sender == "not written down" {
            let held = serde_json::from_value(json!({"text": WORDS, "files": []})).unwrap();
            rig.hub.edit(&id, |r| r.held.push(held)).unwrap();
        } else {
            assert!(agent.call("thread_send", &json!({"thread": id, "text": WORDS})).0);
            change(&rig, &own, ask());
            if sender == "gone" {
                rig.call(ThreadCall::Delete {
                    thread: own.clone(),
                    remove_worktree: false,
                });
            }
        }
        ends(&rig, &id);
        until(sender, || waits_for_the_person(&rig.hub, &id).then_some(()));
        assert_eq!(rig.told(&id).len(), 1);
    }
}

fn runs(rig: &Rig, id: &str) -> usize {
    let name = json!(format!("ui-{id}"));
    let seen = rig.shed.seen();
    let ours = seen.iter().filter(|(m, p)| *m == Method::Run && p["name"] == name);
    ours.count()
}

#[test]
fn an_agent_that_does_not_ask_in_the_end_is_not_started_again_and_again() {
    for named in [&[None][..], &[None, Some("allow")], &[Some("allow")]] {
        for fails in [false, true] {
            stays_unclear(named, fails);
        }
    }
}

fn contradicts(rig: &Rig, named: &'static [Option<&str>], fails: bool) -> Arc<AtomicUsize> {
    rig.shed.handle(Method::Set, |w, p| takes(w, &p, "restart_needed"));
    let (started, ended) = (Arc::new(AtomicUsize::new(0)), AtomicUsize::new(0));
    let well = Arc::new(AtomicUsize::new(usize::MAX));
    let from = Arc::clone(&well);
    let count = Arc::clone(&started);
    rig.shed.handle(Method::Run, move |w, p| {
        count.fetch_add(1, Ordering::SeqCst);
        run(w, p)
    });
    rig.shed.handle(Method::Kill, move |w, p| {
        if ended.fetch_add(1, Ordering::SeqCst) % 2 == 1 && fails {
            return Err(RpcError::new(ErrorCode::Internal, "not now"));
        }
        w.exit(p["name"].as_str().unwrap(), 0).map(|t| json!(t))
    });
    rig.shed.handle(Method::Get, move |w, p| {
        let mut info = json!(w.terminal(p["name"].as_str().unwrap())?);
        let at = started.load(Ordering::SeqCst);
        let asks = at >= from.load(Ordering::SeqCst);
        info["session"]["policy"] = json!(if asks {
            Some("ask")
        } else {
            named[at.min(named.len() - 1)]
        });
        Ok(info)
    });
    well
}

fn stays_unclear(named: &'static [Option<&str>], fails: bool) {
    let rig = rig();
    let (id, agent) = at_rest(&rig);
    let well = contradicts(&rig, named, fails);
    assert!(agent.call("thread_send", &json!({"thread": id, "text": WORDS})).0);
    let rests = |starts: usize, told: usize| {
        until("the wait", || {
            rig.hub.mind_kept();
            let waits = waits_for_the_person(&rig.hub, &id) && of(&rig, &id).kept.is_empty();
            (waits && runs(&rig, &id) == starts).then_some(())
        });
        rig.hub.mind_kept();
        assert!(waits_for_the_person(&rig.hub, &id), "{named:?} {fails}");
        assert_eq!(
            (runs(&rig, &id), rig.told(&id).len()),
            (starts, told),
            "{named:?} {fails}"
        );
    };
    rests(2, 1);
    assert_eq!(says(&rig, &id, "does not go by itself"), 1, "{named:?} {fails}");
    assert!(rig.shed.with(|w| w.terminal(&format!("ui-{id}")).is_err()));
    send(&rig, &id, "And now for me", false);
    until("the own message", || (rig.told(&id).len() == 2).then_some(()));
    begins(&rig, &id, "And now for me");
    ends(&rig, &id);
    rests(3, 2);
    let (thread, index, key) = (id.clone(), 0, None);
    rig.call(ThreadCall::Hurry { thread, index, key });
    until("the message", || (rig.told(&id).len() == 3).then_some(()));
    begins(&rig, &id, WORDS);
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    well.store(runs(&rig, &id), Ordering::SeqCst);
    assert!(
        agent
            .call("thread_send", &json!({"thread": id, "text": "Look again"}))
            .0
    );
    until("the next message", || {
        rig.hub.mind_kept();
        (rig.told(&id).len() == 4).then_some(())
    });
    assert_eq!(says(&rig, &id, "does not go by itself"), 1, "{named:?} {fails}");
}

#[test]
fn each_message_that_stays_for_the_person_is_explained() {
    let rig = rig();
    let (id, _) = at_rest(&rig);
    contradicts(&rig, &[None], false);
    let held = |text: &str, key: u64| json!({"key": key, "text": text, "files": [], "by": "computer c"});
    let two = [held(WORDS, 1), held("Look again", 2)].map(|h| serde_json::from_value(h).unwrap());
    rig.hub.edit(&id, |r| r.held.extend(two)).unwrap();
    send(&rig, &id, "And now for me", false);
    until("the own message", || (rig.told(&id).len() == 2).then_some(()));
    begins(&rig, &id, "And now for me");
    ends(&rig, &id);
    for (told, words) in [(3, WORDS), (4, "Look again")] {
        until("the note", || {
            rig.hub.mind_kept();
            (says(&rig, &id, "does not go by itself") == told - 2).then_some(())
        });
        until("the wait", || {
            rig.hub.mind_kept();
            let thread = of(&rig, &id);
            (thread.kept.is_empty() && thread.status == Status::Idle).then_some(())
        });
        let (thread, index, key) = (id.clone(), 0, None);
        rig.call(ThreadCall::Hurry { thread, index, key });
        until(words, || (rig.told(&id).len() == told).then_some(()));
        begins(&rig, &id, words);
        ends(&rig, &id);
    }
}

#[test]
fn an_urgent_message_does_not_join_a_turn_in_a_mode_that_does_not_ask() {
    let rig = rig();
    let id = working(&rig);
    let lead = control(&rig);
    steers(&rig, &id);
    rig.shed.with(|w| {
        let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
        session.mode = Some("auto".into());
    });
    rig.hub.world().live(&id).unwrap().puzzled = Some(1);
    let urgent = json!({"thread": id, "text": WORDS, "urgent": true});
    assert!(Agent::of(&rig, &lead).call("thread_send", &urgent).0);
    until("the wait", || (queued(&rig, &id).len() == 1).then_some(()));
    let joined = |(m, p): &(Method, Value)| *m == Method::Send && p["steer"] == json!(true);
    assert!(!rig.shed.seen().iter().any(joined));
    assert_eq!(says(&rig, &id, "does not go by itself"), 0);
    rig.shed.with(|w| {
        let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
        session.mode = Some("default".into());
    });
    rig.hub.world().live(&id).unwrap().hear_mode(Some("default"));
    ends(&rig, &id);
    until("the end of the wait", || {
        let mut world = rig.hub.world();
        let record = &world.live(&id).unwrap().record;
        (record.held.iter().all(|h| !h.by_hand)).then_some(())
    });
}

#[test]
fn a_mode_that_does_not_ask_waits_for_the_end_of_a_turn_with_words_of_who_asks_first() {
    let rig = rig();
    let (id, agent) = at_rest(&rig);
    assert!(agent.call("thread_send", &json!({"thread": id, "text": WORDS})).0);
    until("the message", || (rig.told(&id).len() == 2).then_some(()));
    begins(&rig, &id, WORDS);
    let picks = || ThreadCall::SetMode {
        thread: id.clone(),
        mode: "auto".into(),
    };
    let refused = rig.session.call(picks()).unwrap_err().to_string();
    assert!(refused.contains("Wait for the turn to end"), "{refused}");
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    rig.call(picks());
}

#[test]
fn an_agent_gets_no_more_while_an_earlier_message_of_who_asks_first_may_still_reach_it() {
    let rig = rig();
    takes_all(&rig.shed);
    let (id, _) = at_rest(&rig);
    let earlier = json!({"prompt": {"text": WORDS, "files": []}, "item": 1, "text": WORDS});
    let earlier = serde_json::from_value(earlier).unwrap();
    rig.hub.edit(&id, |r| r.told.late.push(earlier)).unwrap();
    let thread = || id.clone();
    let mode = "auto".to_owned();
    for more in [
        ThreadCall::Change {
            thread: thread(),
            change: FULL,
        },
        ThreadCall::SetMode { thread: thread(), mode },
    ] {
        let refused = rig.session.call(more).unwrap_err().to_string();
        assert!(refused.contains("may still reach the agent"), "{refused}");
    }
    assert_eq!((of(&rig, &id).access, kinds(&of(&rig, &id))), (Access::Ask, vec![]));
    send(&rig, &id, "Go on", false);
    until("the message", || (rig.told(&id).len() == 2).then_some(()));
    begins(&rig, &id, "Go on");
    ends(&rig, &id);
    is(&rig, &id, Status::Idle);
    assert_eq!(change(&rig, &id, FULL).access, Access::Full);
}

#[test]
fn a_computer_with_full_access_can_send_the_words_of_an_agent_that_has_to_ask_first() {
    let rig = rig();
    let (id, _) = at_rest(&rig);
    let app = enter(&rig, "full");
    let given = json!({"thread": id, "text": WORDS});
    with_full_access(&rig, &id);
    let refused = outside::call(&rig, &app, "asking:thread_send", &given).unwrap_err();
    assert!(refused.contains("without asking"), "{refused}");
    assert!(outside::call(&rig, &app, "asking:project_add", &json!({"address": "x"})).is_err());
    outside::call(&rig, &app, "thread_send", &given).unwrap();
    until("the message", || (rig.told(&id).len() == 2).then_some(()));
}
