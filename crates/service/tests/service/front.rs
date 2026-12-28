use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::home::Happening;
use shed_ui_core::{BoardCall, Event, Home, Reply, Stand, Status, ThreadCall};
use shed_ui_service::now;

use crate::late::{fate, handed, steer_id, steers};
use crate::over::B;
use crate::own::Agent;
use crate::queue::{send, working};
use crate::rig::{Rig, kept, rig, serve, until};
use crate::sites::on_github;

const HOUR: u64 = 60 * 60;

pub fn shown(rig: &Rig) -> Home {
    rig.session.store().snapshot.home.clone().unwrap()
}

pub fn home(rig: &Rig, what: &str, check: impl Fn(&Home) -> bool) -> Home {
    until(what, || Some(shown(rig)).filter(&check))
}

fn ids(list: &[Happening]) -> Vec<&str> {
    list.iter().filter_map(|e| e.thread.as_deref()).collect()
}

pub fn begin(rig: &Rig, id: &str) {
    handed(rig, id, "Fix the login page");
    rig.emit(
        id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
}

pub fn writing(rig: &Rig) -> (String, Agent) {
    let id = rig.start(&rig.project(false), false).id;
    begin(rig, &id);
    let agent = Agent::of(rig, &id);
    (id, agent)
}

#[test]
fn home_follows_the_threads_by_itself() {
    let rig = rig();
    assert_eq!(shown(&rig).headline.text, "All good");
    let id = rig.start(&rig.project(false), false).id;
    begin(&rig, &id);
    let works = home(&rig, "the work", |h| h.now.iter().any(|e| e.stand == Stand::Working));
    assert_eq!((ids(&works.now), works.count.now), (vec![id.as_str()], 1));
    assert_eq!(
        (works.now[0].project.as_str(), works.now[0].word.as_str()),
        ("repo", "Working")
    );
    rig.emit(
        &id,
        json!({"event": "approval_request", "id": "7", "tool": "Run ls", "options": []}),
    );
    let asks = home(&rig, "the question", |h| h.count.asking == 1);
    assert_eq!(
        (asks.headline.text.as_str(), asks.now.len()),
        ("One thread needs you", 0)
    );
    assert_eq!(
        (asks.wrong[0].word.as_str(), asks.wrong[0].line.as_str()),
        ("Needs you", "Run ls")
    );
    rig.emit(&id, json!({"event": "approved", "id": "7", "option": "allow-once"}));
    rig.emit(
        &id,
        json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
    );
    let done = home(&rig, "the end", |h| h.count.done == 1);
    assert_eq!(
        (ids(&done.done), done.headline.text.as_str()),
        (vec![id.as_str()], "All good")
    );
    rig.hub.send(&id, "Again", Vec::new()).unwrap();
    handed(&rig, &id, "Again");
    rig.emit(&id, json!({"event": "turn", "prompt": "Again", "agent": []}));
    rig.emit(&id, json!({"event": "exited", "code": 1}));
    let failed = home(&rig, "the failure", |h| h.count.failed == 1);
    assert_eq!(
        (failed.headline.text.as_str(), failed.count.done),
        ("One thing went wrong", 0)
    );
    rig.call(ThreadCall::Settle {
        thread: id,
        settled: true,
    });
    home(&rig, "it is put away", |h| h.wrong.is_empty());
}

#[test]
fn a_thread_that_was_stopped_is_not_done() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    begin(&rig, &id);
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "cancelled"}));
    until("the stop", || {
        let store = rig.session.store();
        store.thread(&id).filter(|t| t.status == Status::Idle).map(drop)
    });
    home(&rig, "nothing runs", |h| h.now.is_empty() && h.done.is_empty());
    let turn = |text: &str, reason: &str| {
        rig.hub.send(&id, text, Vec::new()).unwrap();
        handed(&rig, &id, text);
        rig.emit(&id, json!({"event": "turn", "prompt": text, "agent": []}));
        rig.emit(&id, json!({"event": "reply", "text": "So", "stop_reason": reason}));
    };
    turn("Again", "end_turn");
    home(&rig, "the end", |h| h.count.done == 1);
    turn("Once more", "cancelled");
    home(&rig, "nothing is done any more", |h| {
        h.now.is_empty() && h.done.is_empty()
    });
}

#[test]
fn an_agent_writes_plain_words_on_home_with_its_name() {
    let rig = rig();
    let (id, agent) = writing(&rig);
    let entry = json!({"went": "wrong", "title": "Release **1.4**\n", "word": "Tests fail", "project": "orchard",
        "line": "\u{202e}see", "link": "https://example.com/run/4"});
    let words = json!({"headline": "One thing is\nbeing fixed", "line": "616 of 700", "entry": entry});
    let (fine, said) = agent.call("home_write", &words);
    assert!(fine, "{said}");
    let seen = home(&rig, "the words", |h| h.headline.by.is_some());
    let headline = &seen.headline;
    assert_eq!(headline.text, "One thing is being fixed");
    assert_eq!(
        (headline.by.as_deref(), headline.thread.as_ref()),
        (Some("Fix the login page"), Some(&id))
    );
    assert!(headline.at.is_some_and(|at| at <= now()));
    assert_eq!(seen.now[0].line, "616 of 700");
    let wrong = &seen.wrong[0];
    assert_eq!(
        (wrong.title.as_str(), wrong.line.as_str(), wrong.word.as_str()),
        ("Release **1.4**", "see", "Tests fail")
    );
    assert!(agent.call("home", &json!({})).1.contains("being fixed"));
    for (bad, why) in [
        (json!({}), "Give a headline"),
        (json!({"headline": " \n"}), "Give headline"),
        (json!({"entry": {"went": "well", "title": "x"}}), "wrong or done"),
        (
            json!({"entry": {"went": "done", "title": "x", "link": "file:///etc"}}),
            "https://",
        ),
        (
            json!({"entry": {"id": "none", "went": "done", "title": "x"}}),
            "is gone",
        ),
        (json!({"line": "x", "thread": "nowhere"}), "gone"),
    ] {
        let (fine, said) = agent.call("home_write", &bad);
        assert!(!fine && said.contains(why), "{said}");
    }
}

#[test]
fn what_an_agent_wrote_ends_gives_way_to_a_newer_failure_and_can_be_taken_back() {
    let rig = rig();
    let (id, agent) = writing(&rig);
    let entry = json!({"went": "wrong", "title": "Release"});
    let words = json!({"headline": "One is being fixed", "line": "616 of 700", "entry": entry});
    assert!(agent.call("home_write", &words).0);
    let known = home(&rig, "the entry", |h| h.count.failed == 1).wrong[0].id.clone();
    let later = |hours| rig.hub.world().home(now() + hours * HOUR).unwrap();
    assert_eq!((later(11).headline.by.is_some(), later(13).headline.by), (true, None));
    assert_eq!((later(23).count.failed, later(25).count.failed), (1, 0));
    assert_eq!(later(25).headline.text, "All good");

    let other = rig.start(&rig.project(false), false).id;
    begin(&rig, &other);
    rig.emit(&other, json!({"event": "exited", "code": 1}));
    let newer = home(&rig, "the newer failure", |h| h.count.failed == 2);
    assert_eq!(
        (newer.headline.text.as_str(), newer.headline.by),
        ("Two things went wrong", None)
    );

    let back = json!({"entry": known, "thread": id});
    assert!(agent.call("home_take_back", &back).0);
    let left = home(&rig, "the entry is gone", |h| h.count.failed == 1);
    assert_eq!(
        (ids(&left.wrong), left.now[0].line.as_str()),
        (vec![other.as_str()], "")
    );
    assert!(!agent.call("home_take_back", &back).0);
}

#[test]
fn what_is_written_survives_a_restart_and_the_person_can_remove_it() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    begin(&rig, &id);
    let agent = Agent::of(&rig, &id);
    let card = json!({"title": "Launch", "parts": [{"part": "fact", "name": "Testers", "value": "38"}]});
    assert!(agent.call("widget_save", &card).0);
    let words = json!({"headline": "Calm", "entry": {"went": "done", "title": "Released"}});
    assert!(agent.call("home_write", &words).0);
    let before = home(&rig, "all of it", |h| h.headline.by.is_some() && h.cards.len() == 1);
    let data = kept(&rig);
    let disk = rusqlite::Connection::open(data.join("shed-ui.sqlite")).unwrap();
    let (hub, _url, session, _runtime) = serve(&rig.shed, &data);
    assert_eq!(session.store().snapshot.home.as_ref(), Some(&before));
    let kept_cards: String = disk
        .query_row("SELECT json FROM kv WHERE key = 'boards'", [], |r| r.get(0))
        .unwrap();
    assert!(kept_cards.contains("Launch"));
    drop(hub);
    let id = before.done[0].actions[0].args[0].value.clone();
    rig.act(&before.done[0].actions[0].act, &[("id", &id)]).unwrap();
    rig.act(&before.headline.actions[0].act, &[]).unwrap();
    let card = &before.cards[0].actions[0];
    rig.act(&card.act, &[("id", &card.args[0].value)]).unwrap();
    let bare = home(&rig, "nothing written", |h| {
        h.headline.by.is_none() && h.cards.is_empty()
    });
    assert_eq!(bare.count.done, 0);
}

#[test]
fn a_pull_request_that_is_merged_today_is_done() {
    let rig = rig();
    let project = on_github(&rig);
    let id = rig.start(&project, true).id;
    rig.finish(&id, "Fix the login page", "Done");
    home(&rig, "the end", |h| h.count.done == 1);
    let link = "https://github.com/o/r/pull/7";
    rig.hub
        .edit(&id, |r| {
            (r.thread.pull_request, r.thread.pull_state) = (Some(link.into()), Some("open".into()));
            r.thread.finished = Some(5);
        })
        .unwrap();
    home(&rig, "yesterday's work", |h| h.done.is_empty());
    rig.gh(&format!(
        "case \"$2\" in view) echo '{{\"url\": \"{link}\", \"state\": \"MERGED\"}}';; esac"
    ));
    rig.hub.look_at_pulls();
    let merged = home(&rig, "the merge", |h| h.count.done == 1);
    let entry = &merged.done[0];
    assert_eq!((entry.word.as_str(), entry.line.as_str()), ("Merged", "#7"));
    assert_eq!(entry.place, Some(format!("pull/{}/7", project.id)));
}

#[test]
fn home_reads_no_conversation_however_many_threads_there_are() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    rig.finish(&id, "Fix the login page", "Done");
    home(&rig, "the end", |h| h.count.done == 1);
    let data = kept(&rig);
    let disk = rusqlite::Connection::open(data.join("shed-ui.sqlite")).unwrap();
    disk.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000)
         INSERT INTO threads (id, json)
         SELECT 'many' || i, json_set(json, '$.thread.id', 'many' || i, '$.thread.session', 's' || i) FROM n, threads;
         INSERT INTO kv (key, json) VALUES ('boards', '[{\"board\": \"b1\", \"title\": \"Older\", \"thread\": \"gone\",
             \"written\": 5, \"parts\": [{\"part\": \"text\", \"text\": \"Hi\"}]}]');",
    )
    .unwrap();
    drop(disk);
    let (hub, _url, session, _runtime) = serve(&rig.shed, &data);
    let all = session.store().snapshot.home.clone().unwrap();
    assert_eq!((all.count.done, all.done.len()), (3_001, 50));
    let Reply::Boards { boards } = session.call(BoardCall::List).unwrap() else {
        panic!()
    };
    assert_eq!((all.cards[0].board.title.as_str(), boards.len()), ("Older", 1));
    let mut events = hub.listen();
    hub.show_home(now());
    hub.show_home(now());
    let mut told = 0;
    while let Ok((_, event)) = events.try_recv() {
        told += u32::from(matches!(event, Event::Home { .. }));
    }
    assert!(told <= 1, "{told}");
    assert!(hub.world().threads.values().all(|l| l.fold.is_none()));
}

#[test]
fn a_message_that_waits_for_the_person_needs_them() {
    let rig = rig();
    let id = working(&rig);
    steers(&rig, &id);
    rig.shed.answer(Method::Send, json!({}));
    send(&rig, &id, B, true);
    send(&rig, &id, "second", false);
    let steer = steer_id(&rig, B);
    fate(&rig, &id, &steer, "failed");
    let mut events = rig.hub.listen();
    rig.emit(
        &id,
        json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
    );
    handed(&rig, &id, "second");
    rig.emit(&id, json!({"event": "turn", "prompt": "second", "agent": []}));
    until("the second turn", || {
        (rig.hub.world().thread(&id).unwrap().status == Status::Working).then_some(())
    });
    while let Ok((_, event)) = events.try_recv() {
        if let Event::Thread { thread } = event {
            assert_eq!(thread.unsent, None, "the next message goes by itself");
        }
    }
    rig.emit(
        &id,
        json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
    );
    let waits = home(&rig, "the message", |h| h.count.asking == 1);
    assert_eq!(
        (waits.headline.text.as_str(), waits.count.done),
        ("One thread needs you", 0)
    );
    assert_eq!(waits.wrong[0].line, "A message waits for you");
    let row = || rig.session.store().thread(&id).unwrap().stand().0;
    assert_eq!(row(), Stand::NeedsYou);
    rig.call(ThreadCall::Unqueue {
        thread: id.clone(),
        index: 0,
        key: None,
    });
    let calm = home(&rig, "it is taken back", |h| h.count.asking == 0);
    assert_eq!((calm.headline.text.as_str(), calm.count.done), ("All good", 1));
    until("the row", || (row() == Stand::Done).then_some(()));
}

#[test]
fn an_error_of_the_agent_is_the_reason_of_its_thread() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    begin(&rig, &id);
    rig.emit(
        &id,
        json!({"event": "state", "state": "error", "note": "The key is not valid"}),
    );
    let failed = home(&rig, "the error", |h| h.count.failed == 1);
    assert_eq!(failed.wrong[0].line, "The key is not valid");
}

#[test]
fn an_agent_that_exits_between_turns_says_that_and_not_what_an_older_turn_said() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    begin(&rig, &id);
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "cancelled"}));
    home(&rig, "the stop", |h| h.now.is_empty());
    rig.hub.send(&id, "Again", Vec::new()).unwrap();
    handed(&rig, &id, "Again");
    rig.emit(&id, json!({"event": "turn", "prompt": "Again", "agent": []}));
    rig.emit(
        &id,
        json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
    );
    home(&rig, "the end", |h| h.count.done == 1);
    rig.emit(&id, json!({"event": "exited", "code": 3}));
    let failed = home(&rig, "the exit", |h| h.count.failed == 1);
    assert_eq!(failed.wrong[0].line, "The agent exited with status 3");
}
