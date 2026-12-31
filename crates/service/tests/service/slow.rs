use serde_json::json;
use shed_ui_core::{Status, ThreadCall};
use shed_ui_service::now;

use crate::answers::{Answer, ends, given};
use crate::commands::{
    Ear, GRACE, HOURS, QUIET, Real, SERVER, SOON, at_work, check, child, later, leaves, state, waits, writes,
};
use crate::late::is;
use crate::over::{begins, tell};
use crate::own::{Agent, after_command, waits_on};
use crate::queue::send;
use crate::rig::{Rig, kept, serve, until};
use crate::stops::asks;

pub fn gone(rig: &Rig, id: &str, prompt: &str) {
    until("the next", || {
        rig.told(id).last().filter(|t| t.contains(prompt)).map(drop)
    });
    is(rig, id, Status::Starting);
}

pub fn goes(rig: &Rig, id: &str, prompt: &str) {
    begins(rig, id, prompt);
    ends(rig, id);
    state(rig, id, &[]);
}

#[test]
fn a_command_that_runs_for_an_hour_is_told_once() {
    let (rig, id) = leaves(&[check()]);
    let mut ear = Ear::of(&rig, &id);
    later(&rig, &id, HOURS / 4 - 120);
    assert_eq!(ear.told(), [""; 0]);
    assert!(waits(&later(&rig, &id, HOURS / 4)));
    later(&rig, &id, HOURS / 2);
    assert_eq!(ear.told(), ["Still runs a command after 1 hour"]);

    let real = Real::new();
    let old = child(i32::try_from(real.0.id()).unwrap(), 70 * 60, "sleep 600");
    let (rig, id) = leaves(&[old]);
    let mut ear = Ear::of(&rig, &id);
    later(&rig, &id, 0);
    assert_eq!(ear.told(), [""; 0], "nobody waited for an hour yet");
    later(&rig, &id, HOURS / 4);
    assert_eq!(ear.told().len(), 1);
    rig.hub.world().live(&id).unwrap().record.left.jobs[0].began = now();
    begins(&rig, &id, "And the footer?");
    ends(&rig, &id);
    state(&rig, &id, &[]);
    assert!(waits(&later(&rig, &id, HOURS / 4)));
    assert_eq!(ear.told(), [""; 0], "it was told of this command");
}

#[test]
fn a_command_is_told_of_once_whatever_its_agent_does_meanwhile() {
    let (rig, id) = leaves(&[check()]);
    let mut ear = Ear::of(&rig, &id);
    later(&rig, &id, HOURS / 4);
    assert_eq!(ear.told().len(), 1);
    writes(&rig, &id);
    later(&rig, &id, HOURS / 4 + QUIET);
    let ask = json!({"event": "approval_request", "id": "7", "tool": "ls", "options": []});
    tell(&rig, &id, ask);
    tell(&rig, &id, json!({"event": "approved", "option": "allow"}));
    assert!(waits(&later(&rig, &id, HOURS / 4 + QUIET)));
    assert_eq!(ear.told(), ["Needs your answer"]);
}

#[test]
fn a_command_that_nobody_waits_for_makes_no_other_one_slow() {
    let (rig, id) = leaves(&[check()]);
    let mut ear = Ear::of(&rig, &id);
    later(&rig, &id, HOURS / 4);
    assert_eq!(ear.told().len(), 1);
    rig.call(ThreadCall::DontWait { thread: id.clone() });
    begins(&rig, &id, "And the footer?");
    ends(&rig, &id);
    state(&rig, &id, &[check(), child(SERVER, 1, "cargo test")]);
    assert_eq!(later(&rig, &id, SOON).runs.unwrap().what, "cargo test");
    ear.told();
    writes(&rig, &id);
    later(&rig, &id, QUIET);
    state(&rig, &id, &[check()]);
    assert!(waits(&later(&rig, &id, SOON)));
    assert_eq!(ear.told(), [""; 0]);
}

#[test]
fn a_command_that_shed_tells_of_only_after_the_next_message_went_is_waited_for() {
    for note in [None, Some("Read the notes")] {
        let real = Real::new();
        let (rig, id) = at_work();
        send(&rig, &id, "And the footer?", false);
        ends(&rig, &id);
        gone(&rig, &id, "And the footer?");
        let left = json!({"event": "state", "state": "running", "note": note, "children": [real.listed()]});
        tell(&rig, &id, left);
        goes(&rig, &id, "And the footer?");
        let thread = later(&rig, &id, GRACE);
        assert!(waits(&thread) && thread.runs.unwrap().what == "sleep 600", "{note:?}");
    }
}

fn read_answer(rig: &Rig, id: &str, agent: &Agent, other: &str, meanwhile: impl FnOnce()) {
    let read = json!({"thread": other, "wait": true});
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| agent.call("thread_read", &read));
        waits_on(rig, id, 1);
        meanwhile();
        assert!(waits(&later(rig, id, 0)));
        writes(rig, other);
        ends(rig, other);
        let (fine, said) = waiting.join().unwrap();
        assert!(fine && said.ends_with("It is fine"), "{said}");
    });
}

#[test]
fn a_restart_keeps_the_quiet_time_from_the_answer_to_a_long_wait() {
    let (rig, id, agent, other) = after_command();
    let before = now();
    read_answer(&rig, &id, &agent, &other, || {
        rig.hub
            .edit(&id, |r| r.left.acts.as_mut().unwrap().at -= QUIET)
            .unwrap();
    });
    let at = rig.hub.world().threads[&id].record.left.acts.unwrap().at;
    assert!(at >= before);
    let (again, _url, _session, _runtime) = serve(&rig.shed, &kept(&rig));
    again.mind_left(at + 59);
    assert!(waits(again.world().thread(&id).unwrap()));
    again.mind_left(at + 60);
    assert!(again.world().thread(&id).unwrap().finished.is_some());
}

#[test]
fn putting_a_thread_away_does_not_stop_its_agent_from_sending() {
    let (rig, id, agent, other) = after_command();
    rig.call(ThreadCall::Settle {
        thread: id.clone(),
        settled: true,
    });
    let message = json!({"thread": other, "text": "Check again"});
    let (fine, said) = agent.call("thread_send", &message);
    assert!(fine, "{said}");
    assert_eq!(crate::over::queued(&rig, &other).len(), 1);
}

fn late_cancel(another: bool) -> (Rig, String) {
    let (rig, id) = at_work();
    let first = rig.hub.world().threads[&id].record.began;
    assert!(asks(&rig, &id, false, Answer::Done, || {
        ends(&rig, &id);
        state(&rig, &id, &[]);
        if another {
            goes(&rig, &id, "Continue after changing accounts");
        }
        is(&rig, &id, Status::Idle);
    }));
    {
        let world = rig.hub.world();
        let record = &world.threads[&id].record;
        assert!(record.parked);
        assert_eq!(record.asked.len(), 0);
        assert_eq!(record.began != first, another);
        assert_eq!(record.last_stop.map(|(turn, _)| turn), Some(first));
    }
    (rig, id)
}

#[test]
fn a_late_cancel_leaves_the_next_turn_free_to_wait_send_and_delegate() {
    let (rig, id) = late_cancel(true);
    let agent = Agent::of(&rig, &id);
    let other = rig.start(&rig.project(false), false).id;
    begins(&rig, &other, "Fix the login page");
    read_answer(&rig, &id, &agent, &other, || ());
    let message = json!({"thread": other, "text": "Check once more"});
    let work = json!({"prompt": "Read the log", "wait": false});
    assert!(agent.call("thread_send", &message).0);
    assert!(agent.call("delegate", &work).0);
    until("both prompts", || {
        (given(&rig, "Check once more") == 1 && given(&rig, "Read the log") == 1).then_some(())
    });
    assert!(rig.hub.world().threads[&id].record.parked);
}

#[test]
fn an_open_stop_of_the_turn_before_is_not_called_a_stop_of_this_one() {
    let (rig, id) = at_work();
    assert!(asks(&rig, &id, false, Answer::Done, || {
        ends(&rig, &id);
        state(&rig, &id, &[]);
        begins(&rig, &id, "Continue after changing accounts");
    }));
    let agent = Agent::of(&rig, &id);
    let other = rig.start(&rig.project(false), false).id;
    rig.finish(&other, "Fix the login page", "Done");
    let read = json!({"thread": other, "wait": true});
    let (fine, said) = agent.call("thread_read", &read);
    assert!(
        !fine && said.ends_with("A stop in this thread is not settled yet"),
        "{said}"
    );
    ends(&rig, &id);
    let (fine, said) = agent.call("thread_read", &read);
    assert!(fine && said.ends_with("Done"), "{said}");
}

#[test]
fn a_late_cancel_still_refuses_the_calls_of_the_turn_it_stopped() {
    let (rig, id) = late_cancel(false);
    let agent = Agent::of(&rig, &id);
    let other = rig.start(&rig.project(false), false).id;
    rig.finish(&other, "Fix the login page", "Done");
    let calls = [
        ("thread_read", json!({"thread": other, "wait": true})),
        ("thread_send", json!({"thread": other, "text": "Check once more"})),
        ("delegate", json!({"prompt": "Read the log", "wait": false})),
    ];
    for (name, given) in calls {
        assert_eq!(
            agent.call(name, &given),
            (false, "The person stopped this turn".into()),
            "{name}"
        );
    }
    assert_eq!(rig.hub.tasks(&id).len(), 0);
    assert_eq!(given(&rig, "Check once more"), 0);
}
