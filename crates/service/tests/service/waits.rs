use crate::outbox::{away, back, free, packed, prompted, quiet, send, through};
use crate::own::Agent;
use crate::rig::{Rig, allow, rig, until};
use serde_json::json;
use shed_ui_client::{Error, Link, Session};
use shed_ui_core::Moved;
use shed_ui_core::call::StartThread;
use shed_ui_core::{BoardCall, Poke, Slab, ThreadCall};

fn kept_files(rig: &Rig) -> usize {
    std::fs::read_dir(rig.dir.path().join("data/uploads")).map_or(0, Iterator::count)
}

#[test]
fn what_was_refused_stays_refused_also_when_the_phone_forgot_that() {
    let rig = rig();
    let thread = quiet(&rig);
    let moved = |there: bool| {
        let moved = there.then(|| Moved {
            name: "elsewhere".into(),
            ..Moved::default()
        });
        rig.hub.edit(&thread, |r| r.thread.moved = moved).unwrap();
    };
    let (between, phone) = through(&rig);
    between.go_away(true);
    until("the service is away", || (phone.link() != Link::Online).then_some(()));
    let write = |phone: &Session| {
        let sent = phone.post(send(&thread, "And the hall").into(), Vec::new());
        rig.runtime.block_on(sent)
    };
    assert_eq!(write(&phone).unwrap(), None);
    moved(true);
    between.hold("And the hall");
    between.go_away(false);
    phone.retry();
    between.wait();
    let full = rig.dir.path().join("phone/letters.json.half");
    std::fs::create_dir(&full).unwrap();
    between.release();
    let why = |phone: &Session| until("the reason", || phone.letters().first()?.refused.clone());
    let first = why(&phone);
    drop(phone);
    std::fs::remove_dir(&full).unwrap();
    moved(false);
    let phone = away(&rig, between.port);
    assert_eq!(phone.letters()[0].refused, None);
    assert_eq!(why(&phone), first);
    assert_eq!(prompted(&rig, "And the hall"), 0);
    write(&phone).unwrap();
    until("the new one", || (prompted(&rig, "And the hall") == 1).then_some(()));
}

#[test]
fn a_message_waits_while_the_service_itself_fails() {
    let rig = rig();
    let thread = quiet(&rig);
    let (_between, phone) = through(&rig);
    let disk = rig.refuse("INSERT ON items");
    let sent = phone.post(send(&thread, "And the hall").into(), Vec::new());
    assert_eq!(rig.runtime.block_on(sent).unwrap(), None);
    assert_eq!(phone.letters().first().unwrap().refused, None);
    allow(&disk);
    until("it", || (prompted(&rig, "And the hall") == 1).then_some(()));
    until("nothing that waits", || phone.letters().is_empty().then_some(()));
    let disk = rig.refuse("INSERT ON kv");
    let lost = || rig.hub.call_once(send("nowhere", "x").into(), "a", "1").unwrap_err();
    let first = lost();
    assert!(!first.is_own());
    allow(&disk);
    rig.finish(&thread, "And the hall", "ok");
    let again = rig.hub.call_once(send(&thread, "Look").into(), "a", "1");
    assert_eq!(again.unwrap_err(), first);
}

#[test]
fn a_file_goes_up_once_however_often_its_message_has_to_wait() {
    let rig = rig();
    let thread = quiet(&rig);
    let (_between, phone) = through(&rig);
    let disk = rig.refuse("INSERT ON items");
    let write = || {
        let file = packed("lamp.txt", b"lamp");
        let sent = phone.post(send(&thread, "And the hall").into(), vec![file]);
        rig.runtime.block_on(sent).unwrap();
    };
    let tries = || {
        rig.page("log")
            .blocks
            .iter()
            .filter(|b| format!("{b:?}").contains("the disk is full"))
            .count()
    };
    write();
    until("the second try", || (tries() >= 2).then_some(()));
    assert_eq!(phone.link(), Link::Online);
    assert_eq!((kept_files(&rig), phone.letters()[0].refused.clone()), (1, None));
    allow(&disk);
    until("it", || (prompted(&rig, "And the hall") == 1).then_some(()));
    until("nothing that waits", || phone.letters().is_empty().then_some(()));
    assert_eq!(kept_files(&rig), 1);
}

#[test]
fn a_file_that_the_disk_did_not_take_goes_up_later_and_leaves_no_half_one() {
    let rig = rig();
    let thread = quiet(&rig);
    let port = free();
    let phone = away(&rig, port);
    let uploads = rig.dir.path().join("data/uploads");
    std::fs::write(&uploads, "in the way").unwrap();
    let file = packed("lamp.txt", b"lamp");
    let sent = phone.post(send(&thread, "And the hall").into(), vec![file]);
    rig.runtime.block_on(sent).unwrap();
    let second = rig.start(&rig.project(false), false).id;
    let other = phone.post(send(&second, "Not held up").into(), Vec::new());
    rig.runtime.block_on(other).unwrap();
    let after = phone.post(send(&thread, "And the stairs").into(), Vec::new());
    rig.runtime.block_on(after).unwrap();
    assert_eq!(phone.letters().len(), 3);
    back(&rig, port);
    until("the other", || (phone.letters().len() == 2).then_some(()));
    assert_eq!(
        (phone.letters()[0].refused.clone(), prompted(&rig, "And the stairs")),
        (None, 0)
    );
    std::fs::remove_file(&uploads).unwrap();
    until("it", || (prompted(&rig, "And the hall") == 1).then_some(()));
    until("the last", || phone.letters().is_empty().then_some(()));
    assert_eq!(
        rig.hub.world().live(&thread).unwrap().record.held[0].text,
        "And the stairs"
    );
    let long = "x".repeat(300);
    assert!(rig.hub.keep_upload(&long, b"lamp").is_err());
    assert_eq!(kept_files(&rig), 1);
}

#[test]
fn only_a_refusal_of_the_service_says_that_a_message_did_not_arrive() {
    let rig = rig();
    let thread = quiet(&rig);
    let (_between, phone) = through(&rig);
    let share = |phone: &Session, to: &str| {
        let sent = phone.post_as("shared".into(), send(to, "Lamp").into(), Vec::new());
        rig.runtime.block_on(sent)
    };
    assert!(matches!(share(&phone, "nowhere"), Err(Error::Refused(_))));
    assert!(matches!(share(&phone, &thread), Err(Error::Refused(_))));
    let full = rig.dir.path().join("phone/letters.json.half");
    std::fs::create_dir(&full).unwrap();
    assert!(matches!(share(&phone, &thread), Err(Error::Unsure(_))));
}

#[test]
fn a_start_that_the_disk_did_not_take_leaves_no_folder_at_each_try() {
    let rig = rig();
    let start = || {
        let start = StartThread {
            text: "Fix it".into(),
            agent: "claude-acp".into(),
            ..StartThread::default()
        };
        rig.hub.call_once(ThreadCall::Start(start).into(), "a", "1")
    };
    let folders = || std::fs::read_dir(rig.hub.scratch()).map_or(0, Iterator::count);
    let disk = rig.refuse("INSERT ON items");
    assert!(start().unwrap_err().is_own() && start().is_err());
    assert_eq!(folders(), 0);
    allow(&disk);
    start().unwrap();
    assert_eq!(folders(), 1);
}

#[test]
fn what_was_done_counts_as_done_when_only_the_rest_of_it_was_not_saved() {
    let rig = rig();
    let project = rig.project(false);
    let first = rig.start(&project, false).id;
    rig.finish(&first, "Fix the login page", "Done");
    rig.hub.edit(&first, |r| r.thread.group = Some("Lamps".into())).unwrap();
    let count = || rig.hub.snapshot().threads.len();

    let disk = rig.refuse("INSERT ON threads WHEN NEW.json LIKE '%\"group\":\"%'");
    let (thread, item) = (first.clone(), None);
    rig.hub.call(ThreadCall::Fork { thread, item }, "a").unwrap();
    assert_eq!(count(), 2);
    let start = StartThread {
        project: Some(project.id),
        text: "Begin".into(),
        agent: "claude-acp".into(),
        group: Some("Lamps".into()),
        ..StartThread::default()
    };
    rig.hub.call(ThreadCall::Start(start), "a").unwrap();
    assert_eq!(count(), 3);
    allow(&disk);

    let form = [
        ("name", "Look"),
        ("prompt", "Look"),
        ("when", "every"),
        ("minutes", "10"),
        ("to", "one"),
    ];
    rig.act("schedule.save", &form).unwrap();
    let task = rig.hub.schedules().remove(0).id;
    let quiet = "INSERT ON threads WHEN NEW.json LIKE '%\"quiet\":true%'";
    let runs = |text: &str| {
        let ran = rig.hub.run_task(&task, 1, Some(text.into())).unwrap();
        assert_eq!(ran.error, None);
        until("its prompt", || (prompted(&rig, text) == 1).then_some(()));
        ran.thread.unwrap()
    };
    let disk = rig.refuse(quiet);
    let one = runs("Look one");
    allow(&disk);
    rig.finish(&one, "Look one", "ok");
    let disk = rig.refuse(quiet);
    assert_eq!(runs("Look two"), one);
    allow(&disk);
    rig.act("schedule.save", &form).unwrap();
    let fresh = rig.hub.schedules().into_iter().find(|t| t.id != task).unwrap().id;
    let disk = rig.refuse("INSERT ON kv WHEN NEW.key = 'schedules'");
    let ran = rig.hub.run_task(&fresh, 1, Some("Look again".into())).unwrap();
    assert!(ran.thread.is_some() && ran.error.is_none(), "{ran:?}");
    allow(&disk);

    let disk = rig.refuse("INSERT ON items WHEN NEW.json LIKE '%Bags%'");
    let wants = json!({"title": "Trip", "parts": [{"part": "count", "name": "Bags", "count": 2}]});
    let (fine, said) = Agent::of(&rig, &one).call("widget_save", &wants);
    assert!(fine, "{said}");
    assert_eq!(rig.hub.world().boards().unwrap().len(), 1);
    allow(&disk);
}

#[test]
fn what_touches_the_same_thing_goes_in_the_order_it_was_asked_for() {
    let rig = rig();
    let thread = quiet(&rig);
    let wants = json!({"title": "Trip", "parts": [{"part": "check", "name": "Passport"}]});
    assert!(Agent::of(&rig, &thread).call("widget_save", &wants).0);
    let (_between, phone) = through(&rig);
    let card = || rig.hub.world().boards().unwrap().remove(0);
    let tick = |on: bool| {
        let poke = BoardCall::Poke {
            board: card().id,
            at: 0,
            name: "Passport".into(),
            poke: Poke::Tick(on),
        };
        rig.runtime.block_on(phone.post(poke.into(), Vec::new())).unwrap()
    };
    let disk = rig.refuse("INSERT ON kv WHEN NEW.key = 'boards'");
    assert_eq!(tick(true), None);
    allow(&disk);
    assert_eq!(tick(false), None);
    let other = phone.post(send(&thread, "Not held up").into(), Vec::new());
    assert!(rig.runtime.block_on(other).unwrap().is_some());
    assert_eq!(phone.letters().len(), 2);
    until("nothing that waits", || phone.letters().is_empty().then_some(()));
    assert!(matches!(card().parts[0], Slab::Check { on: false, .. }), "{:?}", card());
}
