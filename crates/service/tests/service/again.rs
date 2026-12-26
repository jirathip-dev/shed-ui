use serde_json::{Value, json};
use shed_ui_core::{Command, Reply, ThreadCall};

use crate::computers::link;
use crate::leaving::both;
use crate::rig::{allow, rig, until};
use crate::spreading::asked;
use crate::turns::idle;

fn unheard(rig: &crate::rig::Rig) {
    rig.hub.world().db.remove("heard once").unwrap();
}

#[test]
fn a_repeated_start_on_another_computer_makes_one_thread_there() {
    let (here, there) = (rig(), rig());
    let (project, _) = both(&here, &there);
    let far = link(&here, &there, "full");
    let start = || {
        let command: Command = ThreadCall::Start(asked(&project, &far)).into();
        match here.hub.call_once(command, "phone", "1").unwrap() {
            Reply::Outcome { outcome } => outcome.place.unwrap(),
            other => panic!("{other:?}"),
        }
    };
    let place = start();
    unheard(&here);
    assert_eq!(start(), place);
    assert_eq!(there.hub.snapshot().threads.len(), 1);
    until("the prompt", || (there.prompts().len() == 1).then_some(()));
}

#[test]
fn a_repeated_start_makes_nothing_although_the_thread_there_was_deleted() {
    let (here, there) = (rig(), rig());
    let (project, _) = both(&here, &there);
    let far = link(&here, &there, "full");
    let start = || {
        let command: Command = ThreadCall::Start(asked(&project, &far)).into();
        here.hub.call_once(command, "phone", "1").unwrap()
    };
    let first = start();
    until("the prompt", || (there.prompts().len() == 1).then_some(()));
    let id = there.hub.snapshot().threads[0].id.clone();
    let disk = there.refuse("INSERT ON kv WHEN NEW.key = 'started once'");
    assert!(there.hub.delete_thread(&id, false).is_err());
    allow(&disk);
    there.hub.delete_thread(&id, false).unwrap();
    unheard(&here);
    assert_eq!(start(), first);
    assert_eq!((there.hub.snapshot().threads.len(), there.prompts().len()), (0, 1));
}

#[test]
fn a_repeated_snooze_changes_nothing_that_happened_since() {
    let rig = rig();
    let id = idle(&rig);
    let snooze = || {
        unheard(&rig);
        let (thread, when) = (id.clone(), "2 hours".into());
        let command: Command = ThreadCall::SnoozeTill { thread, when }.into();
        rig.hub.call_once(command, "phone", "1").unwrap();
        let thread = rig.hub.world().thread(&id).unwrap().clone();
        (thread.snoozed, thread.unread)
    };
    let earlier = snooze().0.unwrap() - 600;
    rig.hub.edit(&id, |r| r.thread.snoozed = Some(earlier)).unwrap();
    assert_eq!(snooze(), (Some(earlier), false), "it counts from the first time");
    rig.hub
        .edit(&id, |r| (r.thread.snoozed, r.thread.unread) = (None, true))
        .unwrap();
    assert_eq!(snooze(), (None, true), "the person woke it");
}

#[test]
fn what_was_done_is_not_done_again_although_the_disk_took_no_note() {
    let rig = rig();
    let id = idle(&rig);
    let fork = || {
        let (thread, item) = (id.clone(), None);
        let command: Command = ThreadCall::Fork { thread, item }.into();
        rig.hub.call_once(command, "phone", "1")
    };
    let known = json!(["phone 0"]);
    rig.hub.world().db.set("heard once", &known).unwrap();
    let disk = rig.refuse("INSERT ON kv WHEN NEW.key = 'heard once'");
    fork().unwrap();
    fork().unwrap();
    assert_eq!(rig.hub.snapshot().threads.len(), 2);
    allow(&disk);
    let kept: Option<Value> = rig.hub.world().db.get("heard once").unwrap();
    assert_eq!(kept, Some(known));
}
