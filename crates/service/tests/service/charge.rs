use std::path::Path;

use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Block, PageCall, Reply, Status, ThreadCall, warning};
use shed_ui_service::{Hub, now};

use crate::asked::asks;
use crate::control::{LATE, LATER, appoint, call, control, done, fails, hears, of, silent, stays_quiet};
use crate::late::{handed, steer_id, steers};
use crate::rig::{Rig, allow, kept, opened, plain, rig, serve, texts, until};

fn told(rig: &Rig) -> Vec<String> {
    let all = rig.prompts().into_iter().map(|p| plain(&p));
    all.filter(|p| p.contains("News of the threads:")).collect()
}

pub fn news(text: &str) -> &str {
    text.split_once("News of the threads:").unwrap().1
}

pub fn without_done(rig: &Rig) {
    let kinds = [
        ("fails", "true"),
        ("asks", "true"),
        ("limit", "true"),
        ("done", "false"),
    ];
    rig.act("control.hear", &[&kinds[..], &[("every", "1")]].concat())
        .unwrap();
}

fn tells(rig: &Rig, hub: &std::sync::Arc<Hub>, at: u64) -> String {
    let before = told(rig).len();
    hub.mind_control(at);
    until("the news", || told(rig).get(before).cloned())
}

fn refuse(data: &Path) -> rusqlite::Connection {
    let disk = rusqlite::Connection::open(data.join("shed-ui.sqlite")).unwrap();
    let full = "SELECT RAISE(ABORT, 'the disk is full'); END;";
    let refuse = format!(
        "CREATE TRIGGER full BEFORE INSERT ON kv WHEN NEW.key = 'control' BEGIN {full}
         CREATE TRIGGER fuller BEFORE INSERT ON threads WHEN NEW.json LIKE '%\"news\":[{{%' BEGIN {full}"
    );
    disk.execute_batch(&refuse).unwrap();
    disk
}

#[test]
fn a_message_that_is_confirmed_late_takes_only_its_own_news_off_the_list() {
    let rig = rig();
    let id = control(&rig);
    without_done(&rig);
    let (one, two) = (done(&rig), done(&rig));
    fails(&rig, &one);
    rig.shed.hold(Method::Send, None);
    let first = tells(&rig, &rig.hub, now() + LATE);
    rig.call(ThreadCall::Delete {
        thread: one,
        remove_worktree: false,
    });
    let (hub, _url, _session, _runtime) = serve(&rig.shed, &kept(&rig));
    rig.shed.release(Method::Send, None);
    let failed = |r: &mut shed_ui_core::Thread| r.status = Status::Failed;
    hub.edit(&two, |r| failed(&mut r.thread)).unwrap();
    rig.emit(&id, json!({"event": "turn", "prompt": first, "agent": []}));
    let status = || hub.world().thread(&id).unwrap().status;
    until("the turn", || (status() == Status::Working).then_some(()));
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    until("the end", || (status() == Status::Idle).then_some(()));
    let said = tells(&rig, &hub, now() + LATE);
    assert!(news(&said).contains(&two), "{said}");
}

#[test]
fn what_failed_as_the_service_stopped_is_saved_with_its_news_or_not_at_all() {
    let rig = rig();
    control(&rig);
    without_done(&rig);
    let one = done(&rig);
    rig.shed.hold(Method::Send, None);
    rig.hub.send(&one, "Go on", Vec::new()).unwrap();
    until("the handover", || {
        rig.prompts().iter().any(|p| p.contains("Go on")).then_some(())
    });
    let data = kept(&rig);
    let disk = refuse(&data);
    drop(opened(&rig.shed, &data, 1));
    disk.execute_batch("DROP TRIGGER full; DROP TRIGGER fuller").unwrap();
    let (hub, _url, _session, _runtime) = serve(&rig.shed, &data);
    rig.shed.release(Method::Send, None);
    let said = tells(&rig, &hub, now() + LATE);
    assert!(news(&said).contains("failed: The service stopped"), "{said}");
}

#[test]
fn one_thread_is_in_charge_wherever_a_change_of_that_is_cut_off() {
    let rig = rig();
    let old = control(&rig);
    let new = done(&rig);
    let marked = |hub: &Hub| -> Vec<String> {
        let all = hub.snapshot().threads.into_iter().filter(|t| t.control);
        all.map(|t| t.id).collect()
    };
    let disk = rig.refuse(&format!("INSERT ON threads WHEN NEW.id = '{old}'"));
    assert!(rig.act("control.set", &[("thread", &new), ("from", &old)]).is_err());
    allow(&disk);
    assert_eq!(marked(&rig.hub), std::slice::from_ref(&old));
    rig.act("control.off", &[("thread", &old)]).unwrap();
    assert_eq!(marked(&rig.hub), [""; 0]);
    appoint(&rig, &new);
    let (hub, _url, _session, _runtime) = serve(&rig.shed, &kept(&rig));
    assert_eq!(marked(&hub), [new]);
}

#[test]
fn a_note_that_comes_after_the_turn_which_was_asked_for_it_proves_nothing() {
    let rig = rig();
    let id = control(&rig);
    let used = |r: &mut shed_ui_core::Thread| (r.used, r.window) = (90, 100);
    rig.hub.edit(&id, |r| used(&mut r.thread)).unwrap();
    let said = hears(&rig, &id, now() + LATER);
    assert!(said.contains("nearly full"), "{said}");
    silent(&rig, &id, &said);
    let note = json!({"note": "Late"});
    assert!(call(&rig, &id, "control_note", &note).0);
    rig.hub.mind_control(now() + LATER);
    rig.hub.mind_control(now() + 2 * LATER);
    let thread = of(&rig, &id);
    assert_eq!((thread.used, thread.session.is_some()), (90, true));
}

#[test]
fn a_task_does_not_clear_a_thread_that_takes_charge_meanwhile() {
    let rig = rig();
    let id = done(&rig);
    let form = [
        ("name", "Look"),
        ("prompt", "Look for news"),
        ("when", "every"),
        ("minutes", "10"),
        ("thread", id.as_str()),
        ("to", "fresh"),
    ];
    let place = rig.act("schedule.save", &form).unwrap().place.unwrap();
    let task = place.strip_prefix("schedule/").unwrap().to_owned();
    let seen = |method: Method| rig.shed.seen().iter().filter(|(m, _)| *m == method).count();
    rig.shed.hold(Method::Kill, None);
    let before = seen(Method::Kill);
    std::thread::scope(|scope| {
        let runs = scope.spawn(|| rig.hub.run_task(&task, now(), None));
        until("the task", || (seen(Method::Kill) > before).then_some(()));
        scope.spawn(|| rig.hub.set_control(&id, ""));
        until("the charge", || of(&rig, &id).control.then_some(()));
        rig.shed.release(Method::Kill, None);
        assert_eq!(runs.join().unwrap().unwrap().error, None);
    });
    handed(&rig, &id, "Look for news");
    assert!(of(&rig, &id).session.is_some());
    assert!(!texts(&rig.detail(&id)).contains(&"New session".to_owned()));
}

#[test]
fn news_that_waits_follows_a_choice_that_changes() {
    let rig = rig();
    let id = control(&rig);
    without_done(&rig);
    let (one, two) = (done(&rig), done(&rig));
    fails(&rig, &one);
    let mute = |ids: &[&String]| assert!(call(&rig, &id, "control_hear", &json!({"mute": ids})).0);
    mute(&[&one]);
    stays_quiet(&rig, &id, now() + LATER, "it is muted");
    mute(&[]);
    stays_quiet(&rig, &id, now() + LATER, "that was before");
    fails(&rig, &two);
    rig.act("control.hear", &[("done", "true"), ("every", "1")]).unwrap();
    without_done(&rig);
    stays_quiet(&rig, &id, now() + LATER, "the person did not want it for a while");
}

#[test]
fn the_service_still_knows_after_a_start_that_the_person_writes() {
    let rig = rig();
    let id = control(&rig);
    let one = done(&rig);
    fails(&rig, &one);
    rig.hub.edit(&id, |r| r.thread.updated -= 100).unwrap();
    rig.act("control.writing", &[("thread", &id)]).unwrap();
    let (hub, _url, _session, _runtime) = serve(&rig.shed, &kept(&rig));
    hub.mind_control(now() + 20);
    assert!(!hub.world().thread(&id).unwrap().status.busy());
    tells(&rig, &hub, now() + LATE);
}

#[test]
fn what_the_person_says_into_the_turn_for_the_note_keeps_the_session() {
    let rig = rig();
    let id = control(&rig);
    let used = |r: &mut shed_ui_core::Thread| (r.used, r.window) = (90, 100);
    rig.hub.edit(&id, |r| used(&mut r.thread)).unwrap();
    let said = hears(&rig, &id, now() + LATER);
    rig.emit(&id, json!({"event": "turn", "prompt": said, "agent": []}));
    until("the turn", || (of(&rig, &id).status == Status::Working).then_some(()));
    assert!(call(&rig, &id, "control_note", &json!({"note": "Lamps"})).0);
    steers(&rig, &id);
    let into = ThreadCall::Send {
        thread: id.clone(),
        text: "And the hall".into(),
        files: Vec::new(),
        now: true,
    };
    rig.call(into);
    let steer = steer_id(&rig, "And the hall");
    rig.emit(
        &id,
        json!({"event": "steer", "prompt": "And the hall", "id": steer, "outcome": "joined"}),
    );
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    until("the end", || (of(&rig, &id).status == Status::Idle).then_some(()));
    rig.hub.mind_control(now() + LATER);
    assert_eq!(of(&rig, &id).used, 90);
}

#[test]
fn news_that_arrived_stays_off_the_list_after_a_start() {
    let rig = rig();
    let id = control(&rig);
    without_done(&rig);
    let one = done(&rig);
    fails(&rig, &one);
    let said = hears(&rig, &id, now() + LATER);
    silent(&rig, &id, &said);
    let (hub, _url, _session, _runtime) = serve(&rig.shed, &kept(&rig));
    until("the connection", || hub.world().hears.then_some(()));
    hub.mind_control(now() + LATE);
    assert!(!hub.world().thread(&id).unwrap().status.busy());
}

fn ends(rig: &Rig, id: &str) {
    for status in [Status::Working, Status::Idle] {
        let change = |r: &mut shed_ui_core::Thread| (r.status, r.finished) = (status, Some(now()));
        rig.hub.edit(id, |r| change(&mut r.thread)).unwrap();
    }
}

#[test]
fn news_waits_for_the_next_control_thread_when_the_last_one_goes() {
    for way in ["archive", "off", "delete"] {
        let rig = rig();
        let old = control(&rig);
        without_done(&rig);
        let (one, two, next) = (done(&rig), done(&rig), done(&rig));
        fails(&rig, &one);
        let thread = old.clone();
        match way {
            "archive" => drop(rig.call(ThreadCall::Archive { thread, archived: true })),
            "off" => drop(rig.act("control.off", &[("thread", &old)]).unwrap()),
            _ => drop(rig.call(ThreadCall::Delete {
                thread,
                remove_worktree: false,
            })),
        }
        fails(&rig, &two);
        appoint(&rig, &next);
        let said = hears(&rig, &next, now() + LATER);
        assert!(
            news(&said).contains(&one) && news(&said).contains(&two),
            "{way}: {said}"
        );
    }
}

#[test]
fn a_notice_that_the_person_writes_counts_for_a_look_that_began_before() {
    let rig = rig();
    let id = control(&rig);
    let one = done(&rig);
    fails(&rig, &one);
    let at = now() + LATE;
    rig.hub.control_waits(&id, at + 1);
    stays_quiet(&rig, &id, at, "the person began a second later");
}

#[test]
fn another_agent_or_place_does_not_start_over_with_the_proof_of_the_old_session() {
    for place in [false, true] {
        let rig = rig();
        let id = control(&rig);
        let fill = |r: &mut shed_ui_core::Thread| (r.used, r.window) = (90, 100);
        rig.hub.edit(&id, |r| fill(&mut r.thread)).unwrap();
        let said = hears(&rig, &id, now() + LATER);
        rig.emit(&id, json!({"event": "turn", "prompt": said, "agent": []}));
        until("the turn", || (of(&rig, &id).status == Status::Working).then_some(()));
        assert!(call(&rig, &id, "control_note", &json!({"note": "Lamps"})).0);
        rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
        until("the end", || (of(&rig, &id).status == Status::Idle).then_some(()));
        rig.call(if place {
            ThreadCall::Relocate {
                thread: id.clone(),
                project: None,
            }
        } else {
            ThreadCall::SetAgent {
                thread: id.clone(),
                agent: "codex-acp".into(),
                model: None,
            }
        });
        rig.hub.mind_control(now() + LATER);
        assert!(!texts(&rig.detail(&id)).contains(&"New session".to_owned()));
        assert!(rig.hub.world().live(&id).unwrap().record.carry.is_some());
    }
}

#[test]
fn a_record_that_cannot_be_read_is_put_aside_and_told_until_the_person_removes_that() {
    let rig = rig();
    control(&rig);
    let data = kept(&rig);
    let disk = rusqlite::Connection::open(data.join("shed-ui.sqlite")).unwrap();
    let broken = "{\"charge\": 7, \"the rest\": \"of it";
    disk.execute("REPLACE INTO kv (key, json) VALUES ('control', ?1)", [broken])
        .unwrap();
    let mut seen = String::new();
    for first in [true, false] {
        let (_hub, _url, session, _runtime) = serve(&rig.shed, &data);
        let warnings = session.store().snapshot.warnings.clone();
        assert_eq!((warnings.len(), warnings[0].place.as_str()), (1, "control"));
        assert_eq!(warning::fresh(&seen, &warnings).len(), usize::from(first));
        seen = warning::remember(&seen, &warnings, &warnings);
    }
    let kept: i64 = disk
        .query_row("SELECT count(*) FROM kv WHERE json LIKE '%the rest%'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(kept, 1);

    let (_hub, _url, session, _runtime) = serve(&rig.shed, &data);
    let page = |place: &str| match session.call(PageCall::Show { place: place.into() }).unwrap() {
        Reply::Page { page } => *page,
        other => panic!("{other:?}"),
    };
    assert!(format!("{:?}", page("log").blocks).contains("could not be read"));
    let Block::Row(note) = &page("control").blocks[0] else {
        panic!()
    };
    assert_eq!(
        (note.title.as_str(), note.actions[0].name.as_str()),
        ("What was kept for the control thread could not be read", "Remove",)
    );
    let (act, args) = (note.actions[0].act.clone(), Vec::new());
    session.call(PageCall::Act { act, args }).unwrap();
    until("the warning is gone", || {
        session.store().snapshot.warnings.is_empty().then_some(())
    });
    assert!(!format!("{:?}", page("control").blocks).contains("could not be read"));
}

#[test]
fn what_only_home_told_of_a_lost_record_is_told_until_the_person_removes_that() {
    let rig = rig();
    control(&rig);
    let data = kept(&rig);
    let disk = rusqlite::Connection::open(data.join("shed-ui.sqlite")).unwrap();
    let entry = |id: &str, name: &str, until: u64| {
        json!({"id": id, "wrong": true, "title": "Control thread", "line": "What was kept for it could not be read",
            "by": {"name": name}, "at": 7, "until": until})
    };
    let write = |entries: &[serde_json::Value]| {
        let home = json!({"entries": entries}).to_string();
        disk.execute("REPLACE INTO kv (key, json) VALUES ('home', ?1)", [home])
            .unwrap();
    };
    let warned = |remove: bool| {
        let (hub, _url, session, _runtime) = serve(&rig.shed, &data);
        let warnings = session.store().snapshot.warnings.clone();
        if remove {
            hub.forget_lost().unwrap();
        }
        warnings.len()
    };
    write(&[entry("a", "shed-ui", 8), entry("b", "Other", now() + LATER)]);
    assert_eq!(warned(false), 0);
    write(&[entry("c", "shed-ui", now() + LATER)]);
    assert_eq!([warned(false), warned(true), warned(false)], [1, 1, 0]);
}

#[test]
fn a_long_list_puts_what_is_done_together_and_keeps_each_failure_and_question() {
    let rig = rig();
    let id = control(&rig);
    let (one, two, three) = (done(&rig), done(&rig), done(&rig));
    fails(&rig, &one);
    asks(&rig, &two, "Push it");
    for _ in 0..300 {
        ends(&rig, &three);
    }
    let size = rusqlite::Connection::open(rig.dir.path().join("data/shed-ui.sqlite"))
        .unwrap()
        .query_row("SELECT length(json) FROM kv WHERE key = 'control'", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap();
    assert!(size < 80_000, "{size}");
    let mut all = String::new();
    for turn in 1..=12 {
        rig.hub.mind_control(now() + turn * LATE);
        if of(&rig, &id).status.busy() {
            let said = until("the news", || {
                told(&rig).get(usize::try_from(turn).unwrap() - 1).cloned()
            });
            handed(&rig, &id, "");
            all += news(&said);
            silent(&rig, &id, &said);
        }
    }
    assert!(
        all.contains("failed: The disk is full") && all.contains("Push it"),
        "{all}"
    );
    let counted = all.lines().find(|l| l.contains("were done")).unwrap();
    let more: usize = counted.split_whitespace().find_map(|w| w.parse().ok()).unwrap();
    let listed = all
        .lines()
        .filter(|l| l.starts_with("- [") && l.contains(&three))
        .count();
    assert_eq!(more + listed, 303, "{counted}");
}

#[test]
fn a_save_that_has_no_news_leaves_the_list_as_it_is() {
    let rig = rig();
    let id = control(&rig);
    let one = done(&rig);
    fails(&rig, &one);
    let list = || std::sync::Arc::clone(&rig.hub.world().ledger.lines);
    let before = list();
    assert_eq!(before.len(), 2);
    for thread in [&one, &id] {
        rig.hub.edit(thread, |r| r.thread.title = "Lamps".into()).unwrap();
    }
    assert!(call(&rig, &id, "control_note", &json!({"note": "Lamps"})).0);
    rig.act("control.writing", &[("thread", &id)]).unwrap();
    assert!(std::sync::Arc::ptr_eq(&before, &list()));
}

#[test]
fn an_app_only_says_what_is_in_the_composer_and_the_control_thread_waits() {
    let rig = rig();
    let id = control(&rig);
    let other = done(&rig);
    let writes = || rig.hub.world().ledger.charge.as_ref().unwrap().writes;
    until("the list", || rig.session.store().control().map(drop));
    rig.session.writes(&other, "Hello");
    rig.session.writes(&id, "  ");
    rig.session.writes(&id, "H");
    until("the notice", || (writes() > now()).then_some(()));
    rig.hub.edit(&id, |r| r.thread.updated -= 100).unwrap();
    stays_quiet(&rig, &id, now(), "the person writes");
}

#[test]
fn a_question_about_one_control_thread_does_nothing_to_the_next_one() {
    let rig = rig();
    let old = control(&rig);
    let new = done(&rig);
    appoint(&rig, &new);
    for act in ["control.over", "control.off"] {
        let no = rig.act(act, &[("thread", &old)]).unwrap_err().to_string();
        assert!(no.contains("not the control thread any more"), "{no}");
    }
    assert!(rig.act("control.off", &[]).is_err());
    let thread = of(&rig, &new);
    assert_eq!((thread.control, thread.session.is_some()), (true, true));
    rig.act("control.writing", &[("thread", &old)]).unwrap();
    assert_eq!(rig.hub.world().ledger.charge.as_ref().unwrap().writes, 0);
}

#[test]
fn writing_to_the_next_control_thread_is_said_at_once() {
    let rig = rig();
    let old = control(&rig);
    let new = done(&rig);
    let writes = || rig.hub.world().ledger.charge.as_ref().unwrap().writes;
    let shown = |id: &str| {
        until("the list", || {
            rig.session.store().control().filter(|t| t.id == id).map(drop)
        });
    };
    shown(&old);
    rig.session.writes(&old, "Hello");
    until("the first notice", || (writes() > now()).then_some(()));
    appoint(&rig, &new);
    shown(&new);
    assert_eq!(writes(), 0);
    rig.session.writes(&new, "Hello");
    until("the second notice", || (writes() > now()).then_some(()));
}

#[test]
fn a_question_to_take_over_counts_only_for_the_thread_it_was_asked_about() {
    let rig = rig();
    let one = control(&rig);
    let (two, three) = (done(&rig), done(&rig));
    rig.hub.edit(&two, |r| r.thread.title = "Harbour".into()).unwrap();
    let set = |from: &str| rig.act("control.set", &[("thread", &three), ("from", from)]);
    appoint(&rig, &two);
    for from in [one.as_str(), ""] {
        let no = set(from).unwrap_err().to_string();
        assert!(
            no.contains("Harbour") && no.contains("is the control thread now"),
            "{no}"
        );
        assert!(of(&rig, &two).control && !of(&rig, &three).control);
    }
    rig.act("control.off", &[("thread", &two)]).unwrap();
    let no = set(&two).unwrap_err().to_string();
    assert!(no.contains("no control thread"), "{no}");
    set("").unwrap();
    assert!(of(&rig, &three).control);
}

#[test]
fn writing_is_said_again_to_a_thread_that_was_not_in_charge_for_a_while() {
    let rig = rig();
    let one = control(&rig);
    let two = done(&rig);
    let writes = || rig.hub.world().ledger.charge.as_ref().unwrap().writes;
    let says = |id: &str| {
        until("the list", || {
            rig.session.store().control().filter(|t| t.id == id).map(drop)
        });
        assert_eq!(writes(), 0);
        rig.session.writes(id, "Hello");
        until("the notice", || (writes() > now()).then_some(()));
    };
    says(&one);
    appoint(&rig, &two);
    until("the list", || {
        rig.session.store().control().filter(|t| t.id == two).map(drop)
    });
    appoint(&rig, &one);
    says(&one);
}
