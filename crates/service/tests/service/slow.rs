use serde_json::json;
use shed_ui_core::{Status, ThreadCall};
use shed_ui_service::now;

use crate::answers::ends;
use crate::commands::{
    Ear, GRACE, HOURS, QUIET, Real, SERVER, SOON, at_work, check, child, later, leaves, state, waits, writes,
};
use crate::late::is;
use crate::over::{begins, tell};
use crate::queue::send;
use crate::rig::{Rig, until};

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
