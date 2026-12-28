use serde_json::json;
use shed_ui_core::call::StartThread;
use shed_ui_core::{Access, Reply, ThreadCall};

use crate::computers::link;
use crate::front::{begin, home, shown, writing};
use crate::late::handed;
use crate::outside::{call, enter};
use crate::own::Agent;
use crate::rig::{Rig, kept, rig, serve, until};

fn runs_in(rig: &Rig, id: &str, mode: &str) {
    rig.shed.with(|w| {
        let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
        session.mode = Some(mode.into());
    });
    rig.emit(id, json!({"event": "mode", "mode": mode}));
    until("the mode", || {
        let now = rig.hub.world().live(id).unwrap().mode.clone();
        (now.as_deref() == Some(mode)).then_some(())
    });
}

#[test]
fn an_app_writes_only_when_it_may_and_changes_only_its_own() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    begin(&rig, &id);
    let agent = Agent::of(&rig, &id);
    assert!(agent.call("home_write", &json!({"headline": "Calm", "line": "Half"})).0);
    let card = json!({"title": "Own", "parts": [{"part": "text", "text": "Hi"}]});

    let (read, ask) = (enter(&rig, "read"), enter(&rig, "ask"));
    let entry = json!({"entry": {"went": "done", "title": "Deployed", "link": "https://example.com"}});
    let told = call(&rig, &read, "home", &json!({})).unwrap();
    assert_eq!(told["headline"]["text"], "Calm");
    for (tool, given) in [
        ("home_write", &entry),
        ("widget_save", &card),
        ("home_take_back", &json!({"headline": true})),
    ] {
        assert!(
            call(&rig, &read, tool, given).unwrap_err().contains("may not use it"),
            "{tool}"
        );
    }
    call(&rig, &ask, "home_write", &entry).unwrap();
    let seen = home(&rig, "the entry of the app", |h| h.count.done == 1);
    assert_eq!(seen.done[0].by.as_deref(), Some("Terminal <b>"));
    let theirs = |given: serde_json::Value| call(&rig, &ask, "home_take_back", &given).unwrap_err();
    assert!(theirs(json!({"headline": true})).contains("Somebody else"));
    assert!(theirs(json!({"thread": id})).contains("Somebody else"));

    let thread = id.clone();
    rig.hub.edit(&thread, |r| r.thread.access = Access::Full).unwrap();
    let line = json!({"thread": thread, "line": "x"});
    assert!(
        call(&rig, &ask, "home_write", &line)
            .unwrap_err()
            .contains("without asking")
    );
    assert_eq!(shown(&rig).headline.text, "Calm");
}

#[test]
fn an_app_makes_cards_that_only_open_pages_and_leaves_those_of_others_alone() {
    let rig = rig();
    let (_, agent) = writing(&rig);
    let card = json!({"title": "Own", "parts": [{"part": "text", "text": "Hi"}]});
    assert!(agent.call("widget_save", &card).0);
    let own_card = home(&rig, "the card", |h| h.cards.len() == 1).cards[0].board.id.clone();
    let ask = enter(&rig, "ask");
    let mut over = card.clone();
    over["id"] = json!(own_card);
    assert!(
        call(&rig, &ask, "widget_save", &over)
            .unwrap_err()
            .contains("Somebody else")
    );
    assert!(
        call(&rig, &ask, "widget_remove", &json!({"id": own_card}))
            .unwrap_err()
            .contains("Somebody else")
    );
    let says = json!({"title": "x", "parts": [{"part": "button", "name": "Go", "push": {"say": "rm"}}]});
    assert!(
        call(&rig, &ask, "widget_save", &says)
            .unwrap_err()
            .contains("only open a web page")
    );
    let made = call(&rig, &ask, "widget_save", &card).unwrap()["id"].clone();
    let both = home(&rig, "both cards", |h| h.cards.len() == 2);
    let about = |c: &shed_ui_core::home::Card| (c.board.id == made).then(|| c.about.clone());
    assert_eq!(both.cards.iter().find_map(about).as_deref(), Some("Terminal <b>"));
    assert!(agent.call("widget_remove", &json!({"id": made})).0);
}

#[test]
fn a_thread_that_may_only_read_cannot_write_there_and_a_careful_link_changes_only_its_own() {
    let (here, there) = (rig(), rig());
    let own = there.start(&there.project(false), false).id;
    begin(&there, &own);
    let first = Agent::of(&there, &own);
    assert!(first.call("home_write", &json!({"line": "Mine"})).0);
    let far = link(&here, &there, "ask");
    let begun = [
        ("computer", far.as_str()),
        ("text", "Look"),
        ("project", ""),
        ("worktree", ""),
    ];
    let place = here.act("far.start", &begun).unwrap().place.unwrap();
    let guest = Agent::of(&there, place.rsplit('/').next().unwrap());
    let (fine, said) = guest.call("home_write", &json!({"thread": own, "line": "Theirs"}));
    assert!(!fine && said.contains("only changes threads"), "{said}");
    assert!(guest.call("home_write", &json!({"headline": "From afar"})).0);
    let calm = guest.call("home_write", &json!({"line": "Fine"}));
    assert!(calm.0, "{}", calm.1);

    there.hub.world().live(&own).unwrap().mode = Some("plan".into());
    let card = json!({"title": "x", "parts": [{"part": "text", "text": "Hi"}]});
    for (tool, given) in [("home_write", &json!({"headline": "No"})), ("widget_save", &card)] {
        let (fine, said) = first.call(tool, given);
        assert!(!fine && said.contains("may only read"), "{tool}: {said}");
    }
    assert!(first.call("home", &json!({})).1.contains("From afar"));
}

#[test]
fn the_mode_in_force_says_whether_a_thread_only_reads() {
    let rig = rig();
    let (id, agent) = writing(&rig);
    let may = || agent.call("home_write", &json!({"line": "Half"})).0;
    assert!(may());
    runs_in(&rig, &id, "plan");
    assert!(!may());
    runs_in(&rig, &id, "read-only");
    assert!(!may());
    rig.hub.world().live(&id).unwrap().modes.clear();
    assert!(!may(), "a list without a mode called default says nothing");
    rig.emit(&id, json!({"event": "reply", "text": "So", "stop_reason": "end_turn"}));
    home(&rig, "the end", |h| h.count.done == 1);
    rig.shed.with(|w| {
        let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
        session.modes = serde_json::from_value(json!([["read-only", "Read", ""], ["auto", "Auto", ""]])).unwrap();
        session.mode = Some("auto".into());
    });
    rig.hub.send(&id, "Again", Vec::new()).unwrap();
    handed(&rig, &id, "Again");
    assert_eq!(rig.hub.world().live(&id).unwrap().mode.as_deref(), Some("read-only"));
    assert!(may(), "the service chose this mode, in which the agent asks first");
    rig.hub.edit(&id, |r| r.thread.access = Access::Full).unwrap();
    assert!(!may());
    rig.hub
        .edit(&id, |r| {
            (r.thread.access, r.mode) = (Access::Ask, Some("read-only".into()));
        })
        .unwrap();
    assert!(!may());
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
    assert!(hub.world().writer_of(&thread.id).is_err());
}

#[test]
fn a_mode_is_forgotten_when_shed_goes_and_comes_back_only_from_shed() {
    let rig = rig();
    let (id, _) = writing(&rig);
    let hears = |on| until("the connection", || (rig.hub.world().hears == on).then_some(()));
    let name = format!("ui-{id}");
    let session = rig.shed.with(|w| w.terminal(&name).unwrap().session.clone()).unwrap();
    let again = |mode: Option<&str>| {
        rig.shed.with(|w| {
            let mut known = session.clone();
            known.mode = mode.map(str::to_owned);
            w.terminal(&name).unwrap().session = mode.map(|_| known);
            w.close_streams();
        });
        hears(false);
        assert!(rig.hub.world().writer_of(&id).is_err(), "nobody hears from shed");
        hears(true);
        rig.hub.world().writer_of(&id).is_ok()
    };
    assert!(rig.hub.world().writer_of(&id).is_ok());
    assert!(!again(Some("plan")));
    assert!(again(Some("default")));
    assert!(!again(None), "its terminal has no session any more");
    assert!(again(Some("default")));
}

#[test]
fn after_a_restart_the_mode_shed_names_counts_then_the_saved_one_and_else_nobody_writes() {
    let rig = rig();
    let (id, _) = writing(&rig);
    let may = |named: Option<&str>, saved: Option<&str>| {
        rig.hub.edit(&id, |r| r.mode = saved.map(str::to_owned)).unwrap();
        rig.shed.with(|w| {
            let session = w.terminal(&format!("ui-{id}")).unwrap().session.as_mut().unwrap();
            session.mode = named.map(str::to_owned);
            session.modes.clear();
        });
        std::fs::remove_dir_all(rig.dir.path().join("again")).ok();
        let (hub, ..) = serve(&rig.shed, &kept(&rig));
        hub.world().writer_of(&id).is_ok()
    };
    for (named, saved, writes) in [
        (None, None, false),
        (None, Some("plan"), false),
        (None, Some("read-only"), false),
        (None, Some("default"), true),
        (None, Some(""), false),
        (None, Some(" "), false),
        (Some(""), None, false),
        (Some("plan"), None, false),
        (Some("plan"), Some("default"), false),
        (Some("default"), None, true),
        (Some("default"), Some("plan"), true),
    ] {
        assert_eq!(may(named, saved), writes, "shed names {named:?}, saved is {saved:?}");
    }
    rig.shed
        .with(|w| w.terminal(&format!("ui-{id}")).unwrap().session = None);
    std::fs::remove_dir_all(rig.dir.path().join("again")).ok();
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    hub.world().live(&id).unwrap().record.mode = None;
    assert!(hub.world().writer_of(&id).is_err(), "its agent is not there");
}

#[test]
fn an_agent_that_starts_anew_or_is_gone_has_no_known_mode() {
    let rig = rig();
    let (id, _) = writing(&rig);
    let may = || rig.hub.world().writer_of(&id).is_ok();
    let hears = |event: serde_json::Value, knows: bool| {
        rig.emit(&id, event);
        until("the mode", || (may() == knows).then_some(()));
    };
    assert!(may());
    hears(json!({"event": "phase", "phase": "spawned", "at_ms": 1}), false);
    let session =
        |mode: &str| json!({"event": "session", "id": "s1", "models": [], "modes": [], "commands": [], "mode": mode});
    hears(session("auto"), true);
    hears(session("plan"), false);
    hears(session("auto"), true);
    hears(
        json!({"event": "session", "id": "s1", "models": [], "modes": [], "commands": []}),
        false,
    );
    hears(json!({"event": "mode", "mode": "auto"}), true);
    hears(json!({"event": "exited", "code": 0}), false);
}

#[test]
fn a_line_is_taken_back_only_while_its_thread_is_in_reach() {
    let rig = rig();
    let (id, agent) = writing(&rig);
    let other = rig.start(&rig.project(false), false).id;
    begin(&rig, &other);
    let ask = enter(&rig, "ask");
    let line = json!({"thread": other, "line": "Half"});
    let back = json!({"thread": other});
    assert!(agent.call("home_write", &line).0 && agent.call("home_take_back", &back).0);
    call(&rig, &ask, "home_write", &line).unwrap();
    rig.hub.edit(&other, |r| r.thread.access = Access::Full).unwrap();
    assert!(
        call(&rig, &ask, "home_take_back", &back)
            .unwrap_err()
            .contains("without asking")
    );
    rig.hub.edit(&other, |r| r.thread.access = Access::Ask).unwrap();
    call(&rig, &ask, "home_take_back", &back).unwrap();
    assert!(agent.call("home_write", &line).0);
    rig.hub.edit(&other, |r| r.thread.access = Access::Full).unwrap();
    let (fine, said) = agent.call("home_take_back", &back);
    assert!(!fine && said.contains("only the person"), "{said}");
    assert!(agent.call("home_write", &json!({"line": "Own"})).0);
    assert!(agent.call("home_take_back", &json!({"thread": id})).0);
}

#[test]
fn a_thread_that_asks_first_changes_nothing_of_one_that_acts_freely() {
    let rig = rig();
    let (_, asks) = writing(&rig);
    let full = rig.start(&rig.project(false), false).id;
    begin(&rig, &full);
    rig.hub.edit(&full, |r| r.thread.access = Access::Full).unwrap();
    let free = Agent::of(&rig, &full);
    let card = json!({"title": "Own", "parts": [{"part": "button", "name": "Go", "push": {"say": "Next"}}]});
    assert!(free.call("widget_save", &card).0);
    let entry = json!({"went": "done", "title": "Released"});
    let words = json!({"headline": "Mine", "line": "616 passed", "entry": entry});
    assert!(free.call("home_write", &words).0);
    let seen = home(&rig, "the words", |h| h.count.done == 1 && h.cards.len() == 1);
    let mut over = card.clone();
    over["id"] = json!(seen.cards[0].board.id);
    let known = seen.done[0].id.clone();
    let mut again = entry.clone();
    again["id"] = json!(known.trim_start_matches("own/"));
    for (tool, given) in [
        ("home_write", json!({"thread": full, "line": "Theirs"})),
        ("home_write", json!({"headline": "Theirs"})),
        ("home_write", json!({"entry": again})),
        ("home_take_back", json!({"headline": true})),
        ("home_take_back", json!({"thread": full})),
        ("home_take_back", json!({"entry": known})),
        ("widget_save", over.clone()),
        ("widget_remove", json!({"id": over["id"]})),
    ] {
        let (fine, said) = asks.call(tool, &given);
        let told = said.contains("Somebody else") || said.contains("only the person");
        assert!(!fine && told, "{tool} {given}: {said}");
    }
    assert_eq!(shown(&rig), seen);
    assert!(asks.call("home_write", &json!({"line": "Own"})).0);
    let ask = enter(&rig, "ask");
    let app = call(&rig, &ask, "home_write", &json!({"headline": "Theirs"}));
    assert!(app.unwrap_err().contains("Somebody else"));
    assert!(free.call("home_write", &json!({"headline": "Newer"})).0);
}
