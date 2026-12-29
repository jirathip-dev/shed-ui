use std::path::PathBuf;
use std::sync::Arc;

use crate::back::FIRST;
use crate::late::{handed, steers};
use crate::leaving::sh;
use crate::queue::send;
use crate::rig::{Rig, fake, kept, plain, rig, rig_with, serve, texts, until};
use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::call::StartThread;
use shed_ui_core::{Body, GitCall, Reply, Status, ThreadCall};

const START: (&str, &str) = ("Fix the lamp", "It shines");
const EARLIER: [&str; 2] = [START.0, START.1];

fn talk(turns: &[(&str, &str)]) -> String {
    let lines = |(prompt, reply): &(&str, &str)| {
        [
            json!({"event": "turn", "prompt": prompt, "agent": []}),
            json!({"event": "text", "text": reply}),
            json!({"event": "reply", "text": reply, "stop_reason": "end_turn"}),
        ]
    };
    turns
        .iter()
        .flat_map(lines)
        .flat_map(|l| [l.to_string(), "\n".into()])
        .collect()
}

struct Outside {
    _dir: tempfile::TempDir,
    rig: Rig,
    id: String,
    file: PathBuf,
}

fn adopted(repo: bool, there: bool) -> Outside {
    outside(repo, there.then(|| talk(&[START])))
}

fn empty() -> Outside {
    outside(false, Some(String::new()))
}

fn outside(repo: bool, holds: Option<String>) -> Outside {
    let (shed, dir) = (fake(), tempfile::tempdir().unwrap());
    let (cwd, file) = (dir.path().join("work"), dir.path().join("s0.jsonl"));
    std::fs::create_dir(&cwd).unwrap();
    if repo {
        sh(&cwd, FIRST);
    }
    if let Some(text) = holds {
        std::fs::write(&file, text).unwrap();
    }
    let session = json!({"id": "s0", "agent": "claude-acp", "cwd": cwd, "title": "Lamps", "updated": 1_700_000_000,
        "turns": 1, "transcript": file});
    shed.answer(Method::SessionsLs, json!([session]));
    let rig = rig_with(shed);
    let id = rig.hub.snapshot().threads.pop().unwrap().id;
    Outside {
        _dir: dir,
        rig,
        id,
        file,
    }
}

fn brought_in(repo: bool) -> Outside {
    let all = adopted(repo, true);
    assert_eq!(says(&all.rig, &all.id), EARLIER);
    all
}

fn says(rig: &Rig, id: &str) -> Vec<String> {
    rig.call(ThreadCall::Open { thread: id.into() });
    texts(&rig.detail(id))
}

fn away(rig: &Rig, id: &str) {
    let start = says(rig, id);
    assert!(start[0].contains("cannot be read right now"), "{start:?}");
}

fn goes_back(rig: &Rig, id: &str, text: &str) {
    let asked = |i: &&shed_ui_core::Item| matches!(&i.body, Body::User { text: t, .. } if t == text);
    let items = rig.hub.world().detail(id).unwrap().items;
    let (item, thread) = (items.iter().rfind(asked).unwrap().id, id.into());
    let forget = true;
    rig.call(GitCall::Rewind { thread, item, forget });
}

fn again(rig: &Rig, id: &str) -> Vec<String> {
    let data = kept(rig);
    let (_hub, _url, session, _runtime) = serve(&rig.shed, &data);
    session.call(ThreadCall::Open { thread: id.into() }).unwrap();
    texts(&session.store().details[id])
}

fn asks(rig: &Rig, id: &str, text: &str) {
    let before = rig.prompts().len();
    send(rig, id, text, false);
    let sent = until("the prompt", || rig.prompts().get(before).cloned());
    rig.finish(id, &plain(&sent), "Done");
}

#[test]
fn a_conversation_from_outside_keeps_its_start_after_a_restart() {
    let Outside { rig, id, .. } = &brought_in(false);
    asks(rig, id, "And the hall");
    let whole = [&EARLIER[..], &["And the hall", "Done"]].concat();
    assert_eq!(texts(&rig.detail(id)), whole);
    assert_eq!(again(rig, id), whole);
}

#[test]
fn a_conversation_from_outside_keeps_its_start_when_it_goes_back() {
    for repo in [false, true] {
        let Outside { rig, id, .. } = &brought_in(repo);
        asks(rig, id, "And the hall");
        let items = rig.detail(id).items;
        let last = items.iter().rfind(|i| matches!(i.body, Body::User { .. })).unwrap().id;
        rig.call(GitCall::Rewind {
            thread: id.clone(),
            item: last,
            forget: true,
        });
        rig.call(ThreadCall::Open { thread: id.clone() });
        assert_eq!(texts(&rig.detail(id)), EARLIER);
        assert_eq!(again(rig, id), EARLIER);
    }
}

#[test]
fn a_conversation_that_lost_its_start_in_an_older_version_gets_it_back() {
    let Outside { rig, id, file, .. } = &brought_in(false);
    asks(rig, id, "And the hall");
    let data = kept(rig);
    let disk = rusqlite::Connection::open(data.join("shed-ui.sqlite")).unwrap();
    let was = "UPDATE threads SET json = json_set(json_remove(json, '$.start'), '$.transcript', ?1)";
    assert_eq!(disk.execute(was, [file.display().to_string()]).unwrap(), 1);
    let items = rig.detail(id).items;
    let first = items.iter().rfind(|i| matches!(i.body, Body::User { .. })).unwrap().id;
    let lost = disk.execute("DELETE FROM items WHERE id < ?1", [i64::try_from(first).unwrap()]);
    assert!(lost.unwrap() > 0);
    let (hub, _url, session, _runtime) = serve(&rig.shed, &data);
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    let whole = [&EARLIER[..], &["And the hall", "Done"]].concat();
    assert_eq!(texts(&session.store().details[id]), whole);
    assert_eq!(hub.world().db.items(id).unwrap(), items);
    drop((session, hub));
    let was = format!("{was} WHERE id = ?2");
    assert_eq!(disk.execute(&was, [&file.display().to_string(), id]).unwrap(), 1);
    disk.execute("DELETE FROM items", []).unwrap();
    let (hub, ..) = serve(&rig.shed, &data);
    let shown = texts(&hub.world().detail(id).unwrap());
    assert!(
        shown.len() == 1 && shown[0].contains("cannot be read right now"),
        "{shown:?}"
    );
}

#[test]
fn a_start_that_is_away_is_told_of_and_read_when_it_is_back() {
    for damage in ["gone", "empty", "cut", "short", "closed"] {
        for back in [false, true] {
            let Outside { rig, id, file, .. } = &adopted(false, true);
            let whole = std::fs::read(file).unwrap();
            std::fs::remove_file(file).unwrap();
            match damage {
                "gone" => {}
                "empty" => std::fs::write(file, "").unwrap(),
                "cut" => std::fs::write(file, &whole[..whole.len() - 9]).unwrap(),
                "short" => {
                    let line = whole.iter().rposition(|b| *b == b'{').unwrap();
                    std::fs::write(file, &whole[..line]).unwrap();
                }
                _ => std::fs::create_dir(file).unwrap(),
            }
            away(rig, id);
            asks(rig, id, "And the hall");
            away(rig, id);
            assert_eq!(says(rig, id)[1..], ["And the hall", "Done"], "{damage}");
            if back {
                goes_back(rig, id, "And the hall");
                assert_eq!(says(rig, id).len(), 1);
                away(rig, id);
            }
            if damage == "closed" {
                std::fs::remove_dir(file).unwrap();
            }
            std::fs::write(file, &whole).unwrap();
            let newer: &[&str] = if back { &[] } else { &["And the hall", "Done"] };
            let all = [&EARLIER, newer].concat();
            assert_eq!(says(rig, id), all, "{damage}");
            std::fs::remove_file(file).unwrap();
            assert_eq!(says(rig, id), all);
            assert_eq!(again(rig, id), all);
            assert_eq!(rig.hub.world().db.items(id).unwrap(), rig.detail(id).items);
        }
    }
}

#[test]
fn only_what_was_there_when_a_conversation_was_brought_in_is_its_start() {
    let Outside { rig, id, file, .. } = &adopted(false, true);
    let (whole, hidden) = (std::fs::read_to_string(file).unwrap(), file.with_extension("away"));
    std::fs::rename(file, &hidden).unwrap();
    away(rig, id);
    asks(rig, id, START.0);
    asks(rig, id, "Never mind");
    goes_back(rig, id, "Never mind");
    asks(rig, id, "And the hall");
    let later = [(START.0, "Done"), ("Never mind", "Done"), ("And the hall", "Done")];
    std::fs::write(file, talk(&later).repeat(3)).unwrap();
    away(rig, id);
    std::fs::write(file, format!("{whole}{}", talk(&later))).unwrap();
    let newer = [START.0, "Done", "And the hall", "Done"];
    assert_eq!(says(rig, id), [&EARLIER[..], &newer].concat());
}

#[test]
fn a_start_nobody_knows_the_end_of_is_read_only_while_nothing_went_on_here() {
    for (asked, back) in [(false, false), (true, false), (true, true)] {
        let Outside { rig, id, file, .. } = &adopted(false, false);
        away(rig, id);
        if asked {
            asks(rig, id, "And the hall");
        }
        if back {
            goes_back(rig, id, "And the hall");
        }
        std::fs::write(file, talk(&[START, ("And the hall", "Done")])).unwrap();
        if asked {
            away(rig, id);
            assert_eq!(says(rig, id).len(), if back { 1 } else { 3 });
        } else {
            assert_eq!(says(rig, id), [&EARLIER[..], &["And the hall", "Done"]].concat());
        }
    }
}

#[test]
fn a_message_to_a_conversation_nobody_opened_leaves_its_start_there_once() {
    let Outside { rig, id, file, .. } = &adopted(false, true);
    rig.hub.send(id, "And the hall", Vec::new()).unwrap();
    until("the prompt", || rig.prompts().first().cloned());
    let kept = rig.hub.world().live(id).unwrap().record.start.clone();
    assert_eq!(kept, None);
    rig.call(ThreadCall::Open { thread: id.clone() });
    rig.finish(id, "And the hall", "Done");
    let whole = [&EARLIER[..], &["And the hall", "Done"]].concat();
    assert_eq!(says(rig, id), whole);
    assert_eq!(again(rig, id), whole);
    std::fs::remove_file(file).unwrap();
    assert_eq!(says(rig, id), whole);
}

#[test]
fn a_branch_of_a_conversation_waits_for_the_same_start() {
    let Outside { rig, id, file, .. } = &adopted(false, true);
    let hidden = file.with_extension("away");
    std::fs::rename(file, &hidden).unwrap();
    away(rig, id);
    asks(rig, id, "And the hall");
    let branch = ThreadCall::Fork {
        thread: id.clone(),
        item: None,
    };
    let Reply::Thread { thread } = rig.call(branch) else {
        panic!()
    };
    away(rig, &thread.id);
    std::fs::rename(&hidden, file).unwrap();
    let whole = [&EARLIER[..], &["And the hall", "Done"]].concat();
    assert_eq!(says(rig, &thread.id), whole);
    assert_eq!(says(rig, id), whole);
}

#[test]
fn a_start_that_is_back_after_a_restart_stays_there_once_whatever_comes_first() {
    for joins in [false, true] {
        let Outside { rig, id, file, .. } = &adopted(false, true);
        let hidden = file.with_extension("away");
        std::fs::rename(file, &hidden).unwrap();
        away(rig, id);
        if !joins {
            rig.shed.hold(Method::Run, None);
        }
        send(rig, id, "And the hall", false);
        if joins {
            until("the prompt", || rig.prompts().first().cloned());
            rig.emit(id, json!({"event": "turn", "prompt": "And the hall", "agent": []}));
            until("the turn", || {
                (rig.hub.world().thread(id).unwrap().status == Status::Working).then_some(())
            });
        }
        std::fs::rename(&hidden, file).unwrap();
        rig.hub.world().live(id).unwrap().fold = None;
        if joins {
            steers(rig, id);
            send(rig, id, "And the stairs", true);
        } else {
            let turn = rig.hub.world().live(id).unwrap().turn;
            rig.hub.failed(id, turn, &shed_ui_service::Error("no".into()));
            rig.shed.release(Method::Run, None);
        }
        assert_eq!(rig.hub.world().live(id).unwrap().record.start, None);
        for said in [says(rig, id), again(rig, id)] {
            assert_eq!(said[..EARLIER.len()], EARLIER);
            assert_eq!(said.iter().filter(|t| **t == EARLIER[0]).count(), 1, "{said:?}");
        }
    }
}

#[test]
fn a_start_that_is_back_when_a_message_is_taken_back_stays_there_once() {
    let Outside { rig, id, file, .. } = &adopted(false, true);
    let hidden = file.with_extension("away");
    std::fs::rename(file, &hidden).unwrap();
    away(rig, id);
    send(rig, id, "And the hall", false);
    until("the prompt", || rig.prompts().first().cloned());
    rig.emit(id, json!({"event": "turn", "prompt": "And the hall", "agent": []}));
    until("the turn", || {
        (rig.hub.world().thread(id).unwrap().status == Status::Working).then_some(())
    });
    steers(rig, id);
    let (hub, own, back) = (Arc::downgrade(&rig.hub), id.clone(), file.clone());
    rig.shed.handle(Method::Send, move |_, _| {
        std::fs::rename(&hidden, &back).unwrap();
        hub.upgrade().unwrap().world().live(&own).unwrap().fold = None;
        Err(RpcError::new(ErrorCode::Internal, "no"))
    });
    let (thread, text) = (id.clone(), "And the stairs".to_owned());
    let command = ThreadCall::Send {
        thread,
        text,
        files: Vec::new(),
        now: true,
    };
    assert!(rig.hub.call(command, "").is_err());
    assert_eq!(rig.hub.world().live(id).unwrap().record.start, None);
    let whole = [&EARLIER[..], &["And the hall"]].concat();
    assert_eq!([says(rig, id), again(rig, id)], [whole.clone(), whole]);
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Made {
    Import,
    Fork,
    ForkOfFork,
    RewindThenFork,
    ForkThenRewind,
}

fn forked(rig: &Rig, id: &str) -> String {
    let (thread, item) = (id.to_owned(), None);
    match rig.call(ThreadCall::Fork { thread, item }) {
        Reply::Thread { thread } => thread.id,
        other => panic!("{other:?}"),
    }
}

fn made(all: &Outside, how: Made) -> (String, Vec<&'static str>) {
    let Outside { rig, id, .. } = all;
    let hall = ["And the hall", "Done"];
    if how == Made::Import {
        return (id.clone(), Vec::new());
    }
    away(rig, id);
    asks(rig, id, hall[0]);
    match how {
        Made::Import => unreachable!(),
        Made::Fork => (forked(rig, id), hall.to_vec()),
        Made::ForkOfFork => (forked(rig, &forked(rig, id)), hall.to_vec()),
        Made::RewindThenFork => {
            asks(rig, id, "Never mind");
            goes_back(rig, id, "Never mind");
            (forked(rig, id), hall.to_vec())
        }
        Made::ForkThenRewind => {
            let own = forked(rig, id);
            goes_back(rig, &own, hall[0]);
            (own, Vec::new())
        }
    }
}

#[test]
fn a_start_is_the_same_however_the_thread_was_made_and_whatever_its_file_is() {
    use Made::{Fork, ForkOfFork, ForkThenRewind, Import, RewindThenFork};
    let more = talk(&[("And the hall", "Done"), ("Never mind", "Done")]);
    for how in [Import, Fork, ForkOfFork, RewindThenFork, ForkThenRewind] {
        for noted in [true, false] {
            let all = adopted(false, noted);
            let (rig, file) = (&all.rig, &all.file);
            let whole = talk(&[START]);
            std::fs::remove_file(file).ok();
            let (id, own) = made(&all, how);
            let missing = "cannot be read right now";
            let shows = |then: &str, start: bool| {
                let said = texts(&rig.hub.world().detail(&id).unwrap());
                let (first, rest) = said.split_at(if start { EARLIER.len() } else { 1 });
                assert_eq!(first[0].contains(missing), !start, "{how:?} {noted} {then}: {said:?}");
                assert!(!start || first == EARLIER, "{how:?} {noted} {then}: {said:?}");
                assert_eq!(rest, own, "{how:?} {noted} {then}");
            };
            shows("gone", false);
            for (then, text) in [("empty", ""), ("shorter", &whole[..whole.len() / 2])] {
                std::fs::write(file, text).unwrap();
                shows(then, false);
            }
            std::fs::remove_file(file).unwrap();
            shows("gone again", false);
            std::fs::write(file, if noted { format!("{whole}{more}") } else { whole.clone() }).unwrap();
            shows("back", noted || how == Import);
            std::fs::write(file, &whole).unwrap();
            shows("whole", noted || how == Import);
            std::fs::remove_file(file).unwrap();
            shows("gone after all", noted || how == Import);
        }
    }
}

#[test]
fn a_conversation_that_was_empty_when_it_was_brought_in_has_no_noted_end() {
    for worked in [false, true] {
        let Outside { rig, id, file, .. } = &empty();
        away(rig, id);
        if worked {
            asks(rig, id, "And the hall");
        }
        std::fs::write(file, talk(&[START, ("And the hall", "Done")])).unwrap();
        if worked {
            away(rig, id);
            assert_eq!(says(rig, id)[1..], ["And the hall", "Done"]);
        } else {
            assert_eq!(says(rig, id), [&EARLIER[..], &["And the hall", "Done"]].concat());
        }
    }
}

#[test]
fn an_agent_that_takes_over_hears_the_start_that_came_back_meanwhile() {
    for takes_over in [false, true] {
        for opened in [false, true] {
            let all = adopted(false, true);
            let (rig, file) = (&all.rig, &all.file);
            std::fs::remove_file(file).unwrap();
            let (mut id, _) = made(&all, Made::Fork);
            if takes_over {
                id.clone_from(&all.id);
                let (agent, model) = ("codex-acp".to_owned(), None);
                rig.call(ThreadCall::SetAgent {
                    thread: id.clone(),
                    agent,
                    model,
                });
            }
            std::fs::write(file, talk(&[START])).unwrap();
            if opened {
                says(rig, &id);
            }
            let before = rig.prompts().len();
            send(rig, &id, "Water it", false);
            let sent = plain(&until("the prompt", || rig.prompts().get(before).cloned()));
            let order = [START.0, START.1, "And the hall", "Done", "Water it"].map(|t| sent.find(t).unwrap());
            assert!(order.is_sorted(), "{takes_over} {opened}: {sent}");
            assert_eq!(sent.matches("Water it").count(), 1, "{sent}");
        }
    }
}

#[test]
fn a_change_of_agent_before_the_first_prompt_does_not_hide_the_start_for_good() {
    for noted in [false, true] {
        let Outside { rig, id, file, .. } = &adopted(false, noted);
        std::fs::remove_file(file).ok();
        away(rig, id);
        let (thread, agent, model) = (id.clone(), "codex-acp".to_owned(), None);
        rig.call(ThreadCall::SetAgent { thread, agent, model });
        away(rig, id);
        std::fs::write(file, talk(&[START])).unwrap();
        assert_eq!(says(rig, id), [&EARLIER[..], &["Now with Codex"]].concat());
        assert_eq!(again(rig, id), [&EARLIER[..], &["Now with Codex"]].concat());
    }
}

#[test]
fn an_app_that_shows_the_thread_gets_the_start_as_soon_as_it_is_back() {
    for by_a_message in [true, false] {
        let Outside { rig, id, file, .. } = &adopted(false, true);
        let hidden = file.with_extension("away");
        std::fs::rename(file, &hidden).unwrap();
        away(rig, id);
        std::fs::rename(&hidden, file).unwrap();
        if by_a_message {
            send(rig, id, "And the hall", false);
        } else {
            let open = ThreadCall::Open { thread: id.clone() };
            rig.hub.call(open, "another").unwrap();
        }
        until("the start", || {
            texts(rig.session.store().details.get(id)?)
                .starts_with(&EARLIER.map(String::from))
                .then_some(())
        });
    }
}

#[test]
fn a_prompt_that_an_older_version_kept_is_not_taken_for_the_start() {
    let Outside { rig, id, file, .. } = &adopted(false, false);
    let data = kept(rig);
    let disk = rusqlite::Connection::open(data.join("shed-ui.sqlite")).unwrap();
    let was = "UPDATE threads SET json = json_set(json_remove(json, '$.start'), '$.transcript', ?1, '$.seq', 0)";
    assert_eq!(disk.execute(was, [file.display().to_string()]).unwrap(), 1);
    let said = json!({"id": 1, "at": 1, "type": "user", "text": "Mine"}).to_string();
    disk.execute("DELETE FROM items", []).unwrap();
    disk.execute("INSERT INTO items VALUES (?1, 1, ?2)", [id, &said])
        .unwrap();
    std::fs::write(file, talk(&[START])).unwrap();
    let (hub, ..) = serve(&rig.shed, &data);
    assert_eq!(texts(&hub.world().detail(id).unwrap()), ["Mine"]);
    assert_eq!(texts(&hub.world().detail(id).unwrap()), ["Mine"]);
}

#[test]
fn a_blank_mode_is_none_when_a_thread_starts_and_in_an_older_database() {
    let rig = rig();
    let start = StartThread {
        text: "Fix the login page".into(),
        agent: "claude-acp".into(),
        mode: Some(String::new()),
        ..StartThread::default()
    };
    let Reply::Thread { thread } = rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    handed(&rig, &thread.id, "Fix the login page");
    assert_eq!(rig.hub.world().live(&thread.id).unwrap().record.mode, None);
    let data = kept(&rig);
    let disk = rusqlite::Connection::open(data.join("shed-ui.sqlite")).unwrap();
    disk.execute("UPDATE threads SET json = json_set(json, '$.mode', '')", [])
        .unwrap();
    rig.shed.with(|w| {
        w.terminal(&format!("ui-{}", thread.id)).unwrap().session = None;
    });
    let (hub, ..) = serve(&rig.shed, &data);
    assert_eq!(hub.world().live(&thread.id).unwrap().record.mode, None);
}
