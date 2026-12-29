use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::call::{Picked, StartThread};
use shed_ui_core::{Command, DeviceCall, Reply, ThreadCall};

use crate::astray::{Fate, Road};
use crate::computers::{link, link_at};
use crate::leaving::both;
use crate::rig::{Rig, allow, rig, until};
use crate::spreading::asked;
use crate::turns::idle;

fn unheard(rig: &Rig) {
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

struct Pair {
    here: Rig,
    there: Rig,
    road: Arc<Road>,
    start: StartThread,
}

fn over_a_road() -> Pair {
    let (here, there) = (rig(), rig());
    let (project, _) = both(&here, &there);
    let (road, url) = Road::to(&there);
    let far = link_at(&here, &there, &url, "full");
    let start = asked(&project, &far);
    Pair {
        here,
        there,
        road,
        start,
    }
}

impl Pair {
    fn start(&self) -> Result<Reply, shed_ui_service::Error> {
        let command: Command = ThreadCall::Start(self.start.clone()).into();
        self.here.hub.call_once(command, "phone", "1")
    }

    fn threads(&self) -> usize {
        self.there.hub.snapshot().threads.len()
    }
}

#[test]
fn a_start_there_whose_answer_was_lost_stays_open_and_makes_one_thread() {
    let pair = over_a_road();
    pair.road.next("thread_start", Fate::LoseAnswer);
    assert!(pair.start().unwrap_err().is_own());
    until("the thread", || (pair.threads() == 1).then_some(()));
    pair.road.shut.store(true, Ordering::SeqCst);
    assert!(pair.start().unwrap_err().is_own(), "it is still away");
    pair.road.shut.store(false, Ordering::SeqCst);
    let Reply::Outcome { outcome } = pair.start().unwrap() else {
        panic!()
    };
    let one = pair.there.hub.snapshot().threads[0].id.clone();
    assert!(outcome.place.unwrap().ends_with(&one));
    until("the prompt", || (pair.there.prompts().len() == 1).then_some(()));
    assert_eq!(pair.threads(), 1);
}

#[test]
fn a_lost_answer_for_the_second_model_starts_neither_of_them_twice() {
    let mut pair = over_a_road();
    pair.start.also = vec![Picked {
        agent: "claude-acp".into(),
        model: None,
    }];
    pair.road.next("and 1", Fate::LoseAnswer);
    assert!(pair.start().unwrap_err().is_own());
    until("both", || (pair.threads() == 2).then_some(()));
    pair.start().unwrap();
    until("the prompts", || (pair.there.prompts().len() == 2).then_some(()));
    assert_eq!(pair.threads(), 2);
}

#[test]
fn a_no_of_the_other_computer_stays_one_and_one_that_cannot_tell_says_so_at_once() {
    let pair = over_a_road();
    let disk = pair.there.refuse("INSERT ON threads");
    let no = pair.start().unwrap_err();
    assert!(!no.is_own(), "{no}");
    allow(&disk);
    assert_eq!(pair.start().unwrap_err(), no);
    assert_eq!(pair.threads(), 0);

    let pair = over_a_road();
    pair.road.old.store(true, Ordering::SeqCst);
    pair.road.next("thread_start", Fate::Lose);
    let no = pair.start().unwrap_err();
    assert!(no.0.contains("cannot say whether this started there already"), "{no}");
    assert_eq!(pair.start().unwrap_err(), no);
}

#[test]
fn a_computer_that_is_forgotten_after_a_lost_answer_leaves_the_start_to_the_person() {
    let pair = over_a_road();
    pair.road.next("thread_start", Fate::LoseAnswer);
    assert!(pair.start().unwrap_err().is_own());
    let far = pair.start.on.clone().unwrap();
    pair.here.act("computer.forget", &[("id", &far)]).unwrap();
    let no = pair.start().unwrap_err();
    assert!(!no.is_own() && no.0.contains("Look there"), "{no}");
}

#[test]
fn a_no_is_kept_for_each_device_until_that_is_removed() {
    let rig = rig();
    let id = idle(&rig);
    let snooze = |device: &str, once: &str, thread: &str| {
        let (thread, when) = (thread.to_owned(), "2 hours".into());
        let command: Command = ThreadCall::SnoozeTill { thread, when }.into();
        rig.hub.call_once(command, device, once)
    };
    let no = snooze("one", "1", "nowhere").unwrap_err();
    for n in 0..301 {
        assert!(snooze("two", &n.to_string(), "nowhere").is_err());
    }
    assert_eq!(snooze("one", "1", &id).unwrap_err(), no);
    let kept = || {
        let all: Option<Vec<(String, String)>> = rig.hub.world().db.get("refused once").unwrap();
        let of = |device: &str| all.iter().flatten().filter(|(n, _)| n.starts_with(device)).count();
        (of("one "), of("two "))
    };
    assert_eq!(kept(), (1, 300));
    let device = "two".to_owned();
    rig.hub.call(DeviceCall::Revoke { device }, "local").unwrap();
    assert_eq!(kept(), (1, 0));
    assert_eq!(snooze("one", "1", &id).unwrap_err(), no);
}

#[test]
fn an_attachment_that_gets_lost_at_the_second_try_is_no_answer_either() {
    let mut pair = over_a_road();
    pair.there
        .shed
        .answer(Method::Upload, json!({"handle": "h", "size": 1}));
    pair.start.files = vec![pair.here.hub.keep_upload("notes.txt", b"x").unwrap()];
    pair.road.next("thread_start", Fate::LoseAnswer);
    assert!(pair.start().unwrap_err().is_own());
    pair.road.next("/outside/file/notes.txt", Fate::Lose);
    assert!(pair.start().unwrap_err().is_own());
    pair.start().unwrap();
    until("the prompt", || (pair.there.prompts().len() == 1).then_some(()));
    assert_eq!(pair.threads(), 1);
}

#[test]
fn a_link_that_was_ended_there_after_a_lost_answer_ends_the_asking() {
    let pair = over_a_road();
    pair.road.next("thread_start", Fate::LoseAnswer);
    assert!(pair.start().unwrap_err().is_own());
    until("the thread", || (pair.threads() == 1).then_some(()));
    let id = pair.there.hub.outsiders()[0].id.clone();
    pair.there.act("outside.remove", &[("id", &id)]).unwrap();
    let no = pair.start().unwrap_err();
    assert!(!no.is_own() && no.0.contains("Look there"), "{no}");
}

#[test]
fn a_plan_whose_start_is_open_stays_when_many_newer_ones_are_done() {
    let pair = over_a_road();
    pair.road.next("thread_start", Fate::LoseAnswer);
    assert!(pair.start().unwrap_err().is_own());
    until("the thread", || (pair.threads() == 1).then_some(()));
    let plan = |n: usize| (format!("phone old{n}"), ThreadCall::Start(pair.start.clone()).into());
    for (key, all) in [
        (
            "planned once",
            json!((0..300).map(plan).collect::<Vec<(String, Command)>>()),
        ),
        (
            "sent once",
            json!((0..300).map(|n| format!("phone old{n} and 0")).collect::<Vec<_>>()),
        ),
    ] {
        let world = pair.here.hub.world();
        let mut kept: Vec<Value> = world.db.get(key).unwrap().unwrap();
        assert_eq!(kept.len(), 1);
        kept.extend(all.as_array().unwrap().clone());
        world.db.set(key, &kept).unwrap();
    }
    let command: Command = ThreadCall::Start(pair.start.clone()).into();
    pair.here.hub.call_once(command, "phone", "2").unwrap();
    let names = |key: &str| {
        let all: Vec<Value> = pair.here.hub.world().db.get(key).unwrap().unwrap();
        (all.len(), all[0].to_string().contains("phone 1"))
    };
    assert_eq!([names("planned once"), names("sent once")], [(300, true); 2]);
    pair.start().unwrap();
    assert_eq!(pair.threads(), 2);
}
