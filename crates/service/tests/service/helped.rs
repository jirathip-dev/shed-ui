use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::{Status, ThreadCall};

use crate::answers::Answer::{self, Gone, Refused};
use crate::answers::{ends, error, given, goes_after};
use crate::astray::Road;
use crate::computers::{link, link_at, project};
use crate::late::{is, kills};
use crate::over::queued;
use crate::own::Agent;
use crate::queue::{send, working};
use crate::rig::{Rig, kept, rig, serve, until};
use crate::schedules::joining;

const C: &str = "later";
const WORK: &str = "Find the slow test";

fn helped() -> (Rig, Agent, String, String) {
    let rig = rig();
    let id = working(&rig);
    let agent = Agent::of(&rig, &id);
    let work = json!({"prompt": WORK, "title": "Slow tests", "wait": false});
    let (fine, said) = agent.call("delegate", &work);
    assert!(fine, "{said}");
    let helper = said.strip_prefix("Started as thread ").unwrap().to_owned();
    until("its prompt", || (given(&rig, WORK) == 1).then_some(()));
    rig.emit(&helper, json!({"event": "turn", "prompt": WORK, "agent": []}));
    is(&rig, &helper, Status::Working);
    send(&rig, &id, C, false);
    (rig, agent, id, helper)
}

fn cancels(rig: &Rig, id: &str) -> usize {
    let name = format!("ui-{id}");
    let own = |p: &Value| p["name"] == name.as_str() && p["text"].as_str().is_some_and(|t| t.contains("cancel"));
    let seen = rig.shed.seen();
    seen.iter().filter(|(m, p)| *m == Method::Send && own(p)).count()
}

fn cannot_stop(rig: &Rig, threads: &[&str], answer: Answer) {
    let names: Vec<String> = threads.iter().map(|id| format!("ui-{id}")).collect();
    rig.shed.handle(Method::Send, move |_, p| {
        let asked = p["text"].as_str().is_some_and(|t| t.contains("cancel"));
        if asked && names.iter().any(|n| p["name"] == n.as_str()) {
            return Err(error(answer));
        }
        Ok(json!({}))
    });
}

fn waits(rig: &Rig, id: &str) {
    is(rig, id, Status::Idle);
    rig.hub.send_left();
    assert_eq!((given(rig, C), queued(rig, id)), (0, vec![C.into()]));
}

#[test]
fn a_slow_helper_does_not_let_the_queue_go_on_when_the_turn_ends_meanwhile() {
    let (rig, _, id, helper) = helped();
    let slow = format!("ui-{helper}");
    rig.shed.hold(Method::Send, Some(&slow));
    std::thread::scope(|scope| {
        let stopping = scope.spawn(|| rig.hub.stop(&id));
        until("the helper", || (cancels(&rig, &helper) == 1).then_some(()));
        ends(&rig, &id);
        waits(&rig, &id);
        assert!(!stopping.is_finished());
        rig.shed.release(Method::Send, Some(&slow));
        stopping.join().unwrap().unwrap();
    });
    waits(&rig, &id);
    assert_eq!(cancels(&rig, &id), 1);
}

#[test]
fn a_helper_that_refuses_is_named_and_keeps_nobody_from_stopping() {
    let (rig, _, id, helper) = helped();
    cannot_stop(&rig, &[&helper], Refused);
    let why = rig.hub.stop(&id).unwrap_err().0;
    assert!(
        why.starts_with("Its helper \u{201c}Slow tests\u{201d} was not stopped: "),
        "{why}"
    );
    assert_eq!((cancels(&rig, &id), cancels(&rig, &helper)), (1, 1));
    ends(&rig, &id);
    waits(&rig, &id);
    is(&rig, &helper, Status::Working);
}

#[test]
fn a_helper_that_is_gone_ends_with_the_stop() {
    let (rig, _, id, helper) = helped();
    cannot_stop(&rig, &[&helper], Gone);
    rig.hub.stop(&id).unwrap();
    is(&rig, &helper, Status::Idle);
    ends(&rig, &id);
    waits(&rig, &id);
}

#[test]
fn a_helper_stops_although_the_agent_above_it_does_not() {
    let (rig, _, id, helper) = helped();
    cannot_stop(&rig, &[&id], Refused);
    let why = rig.hub.stop(&id).unwrap_err().0;
    assert!(!why.contains("Its helper"), "{why}");
    assert_eq!(cancels(&rig, &helper), 1);
    ends(&rig, &id);
    goes_after(&rig, &id, C);
}

#[test]
fn the_person_hears_of_everything_that_was_not_stopped() {
    let (rig, _, id, helper) = helped();
    cannot_stop(&rig, &[&id, &helper], Refused);
    let why = rig.hub.stop(&id).unwrap_err().0;
    assert_eq!(why.matches("shed is busy").count(), 2, "{why}");
    assert!(why.contains(". Its helper \u{201c}Slow tests\u{201d}"), "{why}");
}

fn between_the_tap_and_the_save(rig: &Rig, id: &str, meanwhile: impl FnOnce()) -> Option<String> {
    let stopping = Arc::clone(&rig.hub.world().live(id).unwrap().stopping);
    std::thread::scope(|scope| {
        let door = stopping.lock().unwrap();
        let stop = scope.spawn(|| rig.hub.stop(id));
        until("the tap", || {
            rig.hub.world().live(id).unwrap().held_back().then_some(())
        });
        meanwhile();
        drop(door);
        stop.join().unwrap().err().map(|e| e.0)
    })
}

fn turn_ends(rig: &Rig, id: &str) {
    ends(rig, id);
    waits(rig, id);
}

#[test]
fn nothing_starts_by_itself_between_the_tap_and_the_moment_it_is_saved() {
    let (rig, _, id, _) = helped();
    assert_eq!(between_the_tap_and_the_save(&rig, &id, || turn_ends(&rig, &id)), None);
    waits(&rig, &id);
}

#[test]
fn a_stop_never_hits_a_turn_that_the_person_began_after_it() {
    let (rig, _, id, helper) = helped();
    let begins = || {
        turn_ends(&rig, &id);
        send(&rig, &id, "Go on then", false);
    };
    assert_eq!(between_the_tap_and_the_save(&rig, &id, begins), None);
    until("the prompt", || (given(&rig, "Go on then") == 1).then_some(()));
    assert_eq!((cancels(&rig, &id), cancels(&rig, &helper)), (0, 1));
    is(&rig, &id, Status::Starting);
}

#[test]
fn a_helper_of_the_stopped_turn_that_refuses_is_named_although_a_new_turn_runs() {
    let (rig, _, id, helper) = helped();
    cannot_stop(&rig, &[&helper], Refused);
    let begins = || {
        turn_ends(&rig, &id);
        send(&rig, &id, "Go on then", false);
    };
    let why = between_the_tap_and_the_save(&rig, &id, begins).unwrap();
    assert!(why.starts_with("Its helper"), "{why}");
}

#[test]
fn a_stop_holds_a_helper_from_the_tap_on_and_never_hits_its_next_turn() {
    for person in [false, true] {
        let (rig, _, id, helper) = helped();
        send(&rig, &helper, "Now fix it", false);
        let stopping = Arc::clone(&rig.hub.world().live(&helper).unwrap().stopping);
        let mut door = Some(stopping.lock().unwrap());
        let why = between_the_tap_and_the_save(&rig, &id, || {
            ends(&rig, &helper);
            is(&rig, &helper, Status::Idle);
            rig.hub.send_left();
            if person {
                let thread = helper.clone();
                rig.call(ThreadCall::Resume { thread });
            }
            let next = if person { Status::Starting } else { Status::Idle };
            assert_eq!(rig.hub.world().thread(&helper).unwrap().status, next);
            drop(door.take());
        });
        if person {
            until("the prompt", || (given(&rig, "Now fix it") == 1).then_some(()));
        }
        rig.hub.send_left();
        assert_eq!((why, given(&rig, "Now fix it")), (None, usize::from(person)));
        assert_eq!(cancels(&rig, &helper), usize::from(!person));
    }
}

#[test]
fn an_agent_gets_no_new_helper_between_the_tap_and_the_save() {
    let (rig, agent, id, _) = helped();
    let mut told = (true, String::new());
    let why = between_the_tap_and_the_save(&rig, &id, || {
        told = agent.call("delegate", &json!({"prompt": "Look", "wait": false}));
    });
    assert!(!told.0 && told.1.contains("The person stopped this turn"), "{}", told.1);
    assert_eq!((why, rig.hub.tasks(&id).len()), (None, 1));
}

fn with_git() -> (Rig, String, Agent, PathBuf) {
    let rig = rig();
    let project = rig.project(true);
    let id = rig.start(&project, false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    let turn = json!({"event": "turn", "prompt": "Fix the login page", "agent": []});
    rig.emit(&id, turn);
    is(&rig, &id, Status::Working);
    let agent = Agent::of(&rig, &id);
    (rig, id, agent, project.path.into())
}

fn slow_folder(project: &Path) -> PathBuf {
    let inner = project.join("inner");
    std::fs::create_dir(&inner).unwrap();
    slow_file(&inner.join(".git"))
}

pub fn slow_file(at: &Path) -> PathBuf {
    let made = Command::new("mkfifo").arg(at).status().unwrap();
    assert!(made.success());
    at.to_owned()
}

pub fn while_read<T>(slow: &Path, meanwhile: impl FnOnce() -> T) -> T {
    let reads = OpenOptions::new().write(true).open(slow).unwrap();
    std::fs::remove_file(slow).unwrap();
    let out = meanwhile();
    drop(reads);
    out
}

fn while_a_helper_is_prepared(stop: impl FnOnce(&Rig, &str)) -> (Rig, String, (bool, String)) {
    let (rig, id, agent, project) = with_git();
    let slow = slow_folder(&project);
    let work = json!({"prompt": WORK, "wait": false, "worktree": true});
    let said = std::thread::scope(|scope| {
        let asking = scope.spawn(|| agent.call("delegate", &work));
        while_read(&slow, || stop(&rig, &id));
        asking.join().unwrap()
    });
    (rig, id, said)
}

#[test]
fn a_helper_asked_for_while_its_agent_is_being_ended_never_starts() {
    let (rig, id, agent, project) = with_git();
    crate::late::steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, "And the hall", true);
    let slow = slow_folder(&project);
    let reads = OpenOptions::new().read(true).write(true).open(&slow).unwrap();
    rig.shed.hold(Method::Kill, None);
    let work = json!({"prompt": WORK, "wait": false, "worktree": true});
    std::thread::scope(|scope| {
        let stop = scope.spawn(|| rig.hub.stop(&id));
        until("the kill", || (kills(&rig) == 1).then_some(()));
        let asking = scope.spawn(|| agent.call("delegate", &work));
        for _ in 0..200 {
            if asking.is_finished() {
                break;
            }
            rig.page("threads");
        }
        rig.shed.release(Method::Kill, None);
        stop.join().unwrap().unwrap();
        std::fs::remove_file(&slow).unwrap();
        drop(reads);
        let (fine, said) = asking.join().unwrap();
        assert!(!fine && said.contains("The person stopped this turn"), "{said}");
    });
    assert_eq!((rig.hub.tasks(&id).len(), given(&rig, WORK)), (0, 0));
}

#[test]
fn a_task_that_joins_waits_from_the_tap_on() {
    let (rig, _, id, _) = helped();
    crate::late::steers(&rig, &id);
    let task = joining(&rig, &id);
    let why = between_the_tap_and_the_save(&rig, &id, || {
        rig.act("schedule.run", &[("id", &task)]).unwrap();
        let record = rig.hub.world().live(&id).unwrap().record.clone();
        assert_eq!((record.joining.len(), record.queued().len()), (0, 2));
    });
    assert_eq!((why, given(&rig, "Look for news")), (None, 0));
}

#[test]
fn a_stop_that_a_helper_did_not_hear_of_yet_is_kept_over_a_restart() {
    let (rig, _, id, helper) = helped();
    send(&rig, &helper, "Now fix it", false);
    let stopping = Arc::clone(&rig.hub.world().live(&helper).unwrap().stopping);
    std::thread::scope(|scope| {
        let door = stopping.lock().unwrap();
        let stop = scope.spawn(|| rig.hub.stop(&id));
        until("the parent", || (cancels(&rig, &id) == 1).then_some(()));
        ends(&rig, &helper);
        is(&rig, &helper, Status::Idle);
        let (again, ..) = serve(&rig.shed, &kept(&rig));
        again.send_left();
        let record = again.world().live(&helper).unwrap().record.clone();
        assert_eq!((record.thread.status, record.first_free()), (Status::Idle, None));
        assert_eq!(record.queued(), ["Now fix it"]);
        drop(door);
        stop.join().unwrap().unwrap();
    });
    assert_eq!(given(&rig, "Now fix it"), 0);
}

fn elsewhere(
    tool: &str,
    slow: impl FnOnce(&Path) -> PathBuf,
    before_the_door: impl FnOnce(&Path),
) -> (Rig, (bool, String)) {
    let (here, there) = (rig(), rig());
    let far = link(&here, &there, "full");
    let at: PathBuf = project(&there).path.into();
    let id = here.start(&project(&here), false).id;
    until("the prompt", || (here.prompts().len() == 1).then_some(()));
    here.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    is(&here, &id, Status::Working);
    let agent = Agent::of(&here, &id);
    let slow = slow(&at);
    let work = json!({"computer": far, "prompt": WORK, "wait": false});
    let said = std::thread::scope(|scope| {
        let asking = scope.spawn(|| agent.call(tool, &work));
        while_read(&slow, || {
            before_the_door(&at);
            here.hub.stop(&id).unwrap();
        });
        asking.join().unwrap()
    });
    (there, said)
}

#[test]
fn no_work_starts_on_another_computer_for_an_agent_that_was_stopped_meanwhile() {
    let include = |at: &Path| {
        let (config, door) = (at.join(".git/config"), slow_file(&at.join("door")));
        let text = std::fs::read_to_string(&config).unwrap();
        std::fs::write(at.join("config"), &text).unwrap();
        std::fs::write(&config, format!("{text}[include]\n\tpath = {}\n", door.display())).unwrap();
        door
    };
    let back = |at: &Path| {
        std::fs::copy(at.join("config"), at.join(".git/config")).unwrap();
    };
    for tool in ["delegate", "thread_start"] {
        let (there, (fine, said)) = elsewhere(tool, include, back);
        assert!(!fine && said.contains("The person stopped this turn"), "{said}");
        assert_eq!(there.hub.snapshot().threads, []);

        let (there, (fine, said)) = elsewhere(tool, slow_folder, |_| ());
        assert!(!fine && said.contains("The person stopped this turn"), "{said}");
        let started = there.hub.snapshot().threads;
        assert_eq!((started.len(), given(&there, WORK)), (1, 0));
        assert!(!started[0].status.busy());
    }
}

fn started_late(tool: &str, old: bool, meanwhile: impl FnOnce(&Rig, &str)) -> (Rig, String, (bool, String)) {
    let (here, there) = (rig(), rig());
    let (road, url) = Road::to(&there);
    let far = link_at(&here, &there, &url, "full");
    road.old.store(old, Ordering::SeqCst);
    let slow = slow_folder(&PathBuf::from(project(&there).path));
    let id = working(&here);
    let agent = Agent::of(&here, &id);
    let work = json!({"computer": far, "project": "repo", "prompt": WORK, "wait": false});
    let (new, said) = std::thread::scope(|scope| {
        let asking = scope.spawn(|| agent.call(tool, &work));
        let world = while_read(&slow, || {
            here.hub.stop(&id).unwrap();
            here.hub.world()
        });
        until("the start", || (given(&there, WORK) == 1).then_some(()));
        let new = there.hub.snapshot().threads[0].id.clone();
        there.emit(&new, json!({"event": "turn", "prompt": WORK, "agent": []}));
        is(&there, &new, Status::Working);
        meanwhile(&there, &new);
        drop(world);
        (new, asking.join().unwrap())
    });
    let listed = here.hub.world().thread(&id).unwrap().helpers.clone();
    let listed: Vec<_> = listed.into_iter().map(|h| h.thread).collect();
    let kept = if tool == "delegate" {
        vec![Some(new.clone())]
    } else {
        vec![]
    };
    assert_eq!(listed, kept);
    (there, new, said)
}

#[test]
fn work_that_started_late_elsewhere_is_stopped_only_in_its_own_turn() {
    for tool in ["delegate", "thread_start"] {
        let (there, new, (fine, said)) = started_late(tool, false, |_, _| ());
        assert!(!fine && said.ends_with("The person stopped this turn"), "{said}");
        assert_eq!(cancels(&there, &new), 1);
    }

    let next = |there: &Rig, new: &str| {
        ends(there, new);
        is(there, new, Status::Idle);
        send(there, new, "Go on then", false);
        until("the next turn", || (given(there, "Go on then") == 1).then_some(()));
        there.emit(new, json!({"event": "turn", "prompt": "Go on then", "agent": []}));
        is(there, new, Status::Working);
    };
    let ended = |there: &Rig, new: &str| {
        ends(there, new);
        is(there, new, Status::Idle);
    };
    let own = |there: &Rig, new: &str| {
        ended(there, new);
        there.emit(new, json!({"event": "turn", "prompt": "Look again", "agent": []}));
        is(there, new, Status::Working);
    };
    let late = [
        (started_late("delegate", false, next), Status::Working),
        (started_late("delegate", false, own), Status::Working),
        (started_late("delegate", false, ended), Status::Idle),
        (started_late("thread_start", true, next), Status::Working),
        (started_late("delegate", true, |_, _| ()), Status::Working),
    ];
    for ((there, new, (fine, said)), status) in late {
        assert!(!fine && said.contains(&format!("as thread {new} on ")), "{said}");
        assert_eq!(cancels(&there, &new) + kills(&there), 0, "{said}");
        is(&there, &new, status);
    }
}

#[test]
fn a_helper_that_was_being_prepared_when_its_agent_was_stopped_never_starts() {
    let (rig, id, (fine, said)) = while_a_helper_is_prepared(|rig, id| rig.hub.stop(id).unwrap());
    assert!(!fine && said.contains("The person stopped this turn"), "{said}");
    assert_eq!((rig.hub.tasks(&id).len(), given(&rig, WORK)), (0, 0));
    let agent = Agent::of(&rig, &id);
    let (fine, said) = agent.call("delegate", &json!({"prompt": WORK, "wait": false}));
    assert!(!fine && said.contains("The person stopped this turn"), "{said}");

    let (_, _, (fine, said)) = while_a_helper_is_prepared(|rig, id| {
        ends(rig, id);
        is(rig, id, Status::Idle);
        send(rig, id, "Go on then", false);
    });
    assert!(!fine && said.contains("The person stopped this turn"), "{said}");

    let (rig, id, (fine, said)) = while_a_helper_is_prepared(|rig, id| {
        cannot_stop(rig, &[id], Refused);
        assert!(rig.hub.stop(id).is_err());
    });
    assert!(fine, "{said}");
    assert_eq!(rig.hub.tasks(&id).len(), 1);
}

#[test]
fn a_helper_that_was_being_prepared_when_its_agent_was_ended_never_starts() {
    let (rig, id, (fine, said)) = while_a_helper_is_prepared(|rig, id| {
        crate::late::steers(rig, id);
        rig.shed.answer(Method::Send, json!({}));
        send(rig, id, "And the hall", true);
        rig.hub.stop(id).unwrap();
        assert_eq!(kills(rig), 1);
        let world = rig.hub.world();
        let record = &world.threads[id].record;
        assert!(record.asked.is_empty() && !record.thread.status.busy());
    });
    assert!(!fine && said.contains("The person stopped this turn"), "{said}");
    assert_eq!((rig.hub.tasks(&id).len(), given(&rig, WORK)), (0, 0));
}

#[test]
fn an_agent_that_is_being_stopped_gets_no_new_helper() {
    let (rig, agent, id, _) = helped();
    let name = format!("ui-{id}");
    rig.shed.hold(Method::Send, Some(&name));
    std::thread::scope(|scope| {
        let stop = scope.spawn(|| rig.hub.stop(&id));
        until("the stop", || (cancels(&rig, &id) == 1).then_some(()));
        let (fine, said) = agent.call("delegate", &json!({"prompt": "Look", "wait": false}));
        rig.shed.release(Method::Send, Some(&name));
        stop.join().unwrap().unwrap();
        assert!(!fine && said.contains("The person stopped this turn"), "{said}");
    });
    assert_eq!(rig.hub.tasks(&id).len(), 1);
}
