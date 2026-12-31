use crate::own::Agent;
use crate::rig::{Rig, WAIT, kept, opened, plain, rig, rows, serve, texts, until};
use crate::sites::{at_site, site};
use crate::turns::sent;
use rusqlite::Connection;
use serde_json::{Value, json};
use shed_client::proto::{Input, Method, unframe};
use shed_ui_core::call::PageCall;
use shed_ui_core::{Arg, Linked, Status, ThreadCall, Tie};
use std::path::{Path, PathBuf};

fn open(data: &Path) -> Connection {
    let disk = Connection::open(data.join("shed-ui.sqlite")).unwrap();
    disk.busy_timeout(WAIT).unwrap();
    disk
}

fn older(rig: &Rig, kept_there: &[(&str, &str)]) -> PathBuf {
    let data = kept(rig);
    let disk = open(&data);
    for entry in kept_there {
        disk.execute("REPLACE INTO kv (key, json) VALUES (?1, ?2)", *entry)
            .unwrap();
    }
    data
}

fn entry(data: &Path, key: &str) -> Option<String> {
    let found = "SELECT max(json) FROM kv WHERE key = ?1";
    open(data).query_row(found, [key], |r| r.get(0)).unwrap()
}

fn threads(data: &Path) -> Vec<String> {
    let disk = open(data);
    let mut all = disk.prepare("SELECT json FROM threads ORDER BY id").unwrap();
    let rows = all.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn holds(data: &Path, secret: &str) -> bool {
    let files = ["shed-ui.sqlite", "shed-ui.sqlite-wal"].map(|f| std::fs::read(data.join(f)).unwrap_or_default());
    let secret = secret.as_bytes();
    files.iter().any(|f| f.windows(secret.len()).any(|w| w == secret))
}

const TRACKER: &str =
    r#"[{"id": "t1", "kind": "linear", "web": "https://api.linear.app", "name": "acme", "token": "lin_s3cret"}]"#;
const MARK_FIRST: &str = "CREATE TRIGGER marked BEFORE DELETE ON kv WHEN OLD.key <> 'unswept' \
    AND NOT EXISTS (SELECT 1 FROM kv WHERE key = 'unswept') BEGIN SELECT RAISE(ABORT, 'no mark'); END";

#[test]
fn the_keys_of_trackers_are_deleted_and_their_issues_stay_as_links() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    let issue = |key: &str| Linked {
        link: format!("https://linear.app/acme/issue/{key}"),
        place: Some(format!("issue/p1/{key}")),
        kind: Tie::Issue,
        title: "Slow login".into(),
        state: Some("open".into()),
        ..Linked::default()
    };
    let links = vec![issue("ENG-12"), issue("7"), issue("7/")];
    rig.hub.edit(&id, |r| r.thread.linked = links).unwrap();
    let data = older(&rig, &[("trackers", TRACKER)]);
    open(&data).execute_batch(MARK_FIRST).unwrap();
    let (_hub, _url, session, _runtime) = serve(&rig.shed, &data);
    let linked = session.store().thread(&id).unwrap().linked.clone();
    let page = Linked {
        link: "https://linear.app/acme/issue/ENG-12".into(),
        title: "ENG-12 Slow login".into(),
        ..Linked::default()
    };
    assert_eq!(linked, [page, issue("7"), issue("7/")]);
    assert_eq!((entry(&data, "trackers"), entry(&data, "unswept")), (None, None));
    assert!(!holds(&data, "lin_s3cret"));
    let place = "tracker/t1".to_owned();
    let gone = session.call(PageCall::Show { place }).unwrap_err().to_string();
    assert!(gone.contains("There is no such page"), "{gone}");
    let save = rig.act("tracker.save", &[("kind", "linear"), ("token", "lin_1")]);
    assert!(
        save.unwrap_err()
            .to_string()
            .contains("The service does not know that action")
    );
}

const SHARED: &str = r#"[{"id": "s1", "thread": "THREAD", "hash": "h4sh", "token": "t0ken-of-the-link", "seat": "s34t",
    "born": 5, "letters": [{"id": "l1", "at": 5, "text": "Also the logout", "files": []}]}]"#;

#[test]
fn an_old_link_lets_nobody_in_and_what_a_guest_wrote_stays_where_it_was() {
    let rig = rig();
    let id = started(&rig);
    let data = older(&rig, &[("shares", &SHARED.replace("THREAD", &id))]);
    let was = open(&data).execute("UPDATE threads SET json = json_set(json, '$.thread.guest', 1)", []);
    assert_eq!(was.unwrap(), 1);
    let (hub, url, session, _runtime) = serve(&rig.shed, &data);
    let mut letters: Value = serde_json::from_str(&SHARED.replace("THREAD", &id)).unwrap();
    for (name, none) in [("token", Value::Null), ("hash", json!("")), ("seat", Value::Null)] {
        letters[0][name] = none;
    }
    let kept: Value = serde_json::from_str(&entry(&data, "shares").unwrap()).unwrap();
    assert_eq!(kept, letters);
    for secret in ["t0ken-of-the-link", "h4sh", "s34t"] {
        assert!(!holds(&data, secret), "{secret}");
    }
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    let detail = session.store().details[&id].clone();
    assert!(detail.approval.is_none() && detail.queued.is_empty());
    assert_eq!(texts(&detail), ["Fix the login page", "Done"]);
    let written = std::fs::read_to_string(hub.written(&id).unwrap().1).unwrap();
    assert!(!written.contains("logout"), "{written}");
    no_door(&url);
}

fn no_door(url: &str) {
    let web = reqwest::blocking::Client::builder().no_proxy().build().unwrap();
    let answer = |ask: reqwest::blocking::RequestBuilder| {
        let answer = ask.header("cookie", "seat=1").send().unwrap();
        (answer.status(), answer.text().unwrap())
    };
    let unknown = answer(web.get(format!("{url}/nothing/here")));
    assert_eq!(unknown.0, reqwest::StatusCode::NOT_FOUND);
    for path in ["s1", "page.js", "page.css", "s1/events", "s1/before/3", "s1/file/1/0"] {
        assert_eq!(answer(web.get(format!("{url}/guest/{path}"))), unknown, "{path}");
    }
    for path in ["s1/enter", "s1/say"] {
        let ask = web.post(format!("{url}/guest/{path}")).body("t0ken-of-the-link");
        assert_eq!(answer(ask), unknown, "{path}");
    }
}

fn tasks() -> String {
    let task = |id: &str, workflow: Value, prompt: &str| {
        let waiting = workflow.as_str().map(|_| "its time has come");
        json!({"id": id, "name": "Nightly", "project": null, "prompt": prompt, "workflow": workflow, "agent": null,
            "waiting": waiting,
            "access": "ask", "worktree": false, "when": {"when": "called"}, "on": true, "next": null,
            "hook": {"key": format!("key-of-{id}"), "merge": "{{body.pull}}", "window": 60},
            "ran": [{"at": 1, "thread": null, "run": "r0", "error": null}]})
    };
    let tasks = [
        task("t1", json!("w1"), "Left in the form"),
        task("t2", Value::Null, "Will it rain?"),
    ];
    json!(tasks).to_string()
}

const CALLS: &str = r#"{"deliveries": [{"id": "d1", "at": 1, "end": "waiting", "body": "{}", "prompt": "Gathered"}],
    "calls": [], "seen": {}, "waiting": {"4": {"due": 1, "prompt": "Gathered"}}}"#;

#[test]
fn a_task_that_started_a_workflow_is_off_and_sends_nothing_old_when_it_is_used_again() {
    let rig = rig();
    let data = older(&rig, &[("schedules", &tasks()), ("hook/t1", CALLS), ("hook/t2", CALLS)]);
    let (hub, _url, session, _runtime) = serve(&rig.shed, &data);
    let task = |id: &str| hub.schedules().into_iter().find(|t| t.id == id).unwrap();
    let (off, other) = (task("t1"), task("t2"));
    assert_eq!((off.on, off.next, off.prompt.as_str()), (false, None, ""));
    assert_eq!(off.waiting, None);
    assert!(other.on && other.prompt == "Will it rain?" && other.ran.len() == 1);
    let why = off.ran[0].error.clone().unwrap();
    assert!(off.ran.len() == 2 && why.contains("workflows were removed"), "{why}");
    let shown = |place: &str| format!("{:?}", hub.page(place).unwrap());
    assert!(shown("schedule/t1").contains("give it a prompt") && shown("schedule/t1/calls/d1").contains("Gathered"));
    let act = |act: &str, args: &[(&str, &str)]| {
        let arg = |(key, value): &(&str, &str)| Arg {
            key: (*key).into(),
            value: (*value).into(),
        };
        let (act, args) = (act.into(), args.iter().map(arg).collect());
        let done = session.call(PageCall::Act { act, args });
        done.map(drop).map_err(|e| e.to_string())
    };
    let form = [
        ("id", "t1"),
        ("name", "Nightly"),
        ("prompt", "Ship it"),
        ("when", "hook"),
        ("merge", "{{body.pull}}"),
    ];
    let before = entry(&data, "schedules");
    let from_before = [&form[..], &[("workflow", "w1")]].concat();
    let refused = act("schedule.save", &from_before).unwrap_err();
    assert!(refused.contains("no longer runs workflows"), "{refused}");
    let refused = act("schedule.toggle", &[("id", "t1")]).unwrap_err();
    assert!(refused.contains("give it a prompt"), "{refused}");
    assert_eq!(entry(&data, "schedules"), before);
    act("schedule.save", &form).unwrap();
    assert!(task("t1").on);
    hub.run_due(shed_ui_service::now());
    let ran = |id: &str| task(id).ran.iter().filter(|r| r.thread.is_some()).count();
    assert_eq!((ran("t1"), ran("t2")), (0, 1));
}

#[test]
fn a_waiting_step_of_a_workflow_goes_out_only_by_hand_and_a_message_like_it_as_usual() {
    let rig = rig();
    let id = started(&rig);
    let data = older(&rig, &[]);
    let step = json!({"text": "List them", "files": [], "once": "f1/list/0", "alone": true});
    let again = json!({"text": "Look there", "files": [], "by_hand": true, "alone": true});
    let own = json!({"text": "List them and count them", "files": [], "once": "d1 m1"});
    let record = json!({"due": true, "on": "f1/list/0", "spans": [], "held": [step, again, own]}).to_string();
    let patch = "UPDATE threads SET json = json_patch(json, ?2) WHERE id = ?1";
    assert_eq!(open(&data).execute(patch, [&id, &record]).unwrap(), 1);
    let (hub, _url, session, _runtime) = serve(&rig.shed, &data);
    until("the message", || {
        (sent(&rig, "List them and count them") == 1).then_some(())
    });
    let queued = || hub.world().live(&id).unwrap().record.queued();
    assert_eq!(queued(), ["List them", "Look there"]);
    let text = "List them and count them";
    rig.emit(&id, json!({"event": "turn", "prompt": text, "agent": []}));
    rig.emit(
        &id,
        json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
    );
    until("the end", || {
        (hub.world().thread(&id).unwrap().status == Status::Idle).then_some(())
    });
    hub.send_left();
    assert!(!hub.send_due(&id).unwrap());
    let hurry = ThreadCall::Hurry {
        thread: id.clone(),
        index: 0,
        key: None,
    };
    session.call(hurry).unwrap();
    until("the step", || {
        rig.prompts().iter().any(|p| plain(p) == "List them").then_some(())
    });
    assert_eq!(queued(), ["Look there"]);
}

#[test]
fn an_older_app_that_asks_for_workflows_gets_a_plain_answer() {
    let rig = rig();
    let id = started(&rig);
    let kept = [
        ("runs", r#"[{"id": "r1", "state": "running"}]"#),
        ("flows", "[{"),
        ("workflows", "[]"),
    ];
    let data = older(
        &rig,
        &[&kept[..], &[("flow-keys", r#"{"audit": "s3cret-end-of-an-address"}"#)]].concat(),
    );
    let (_hub, url, session, _runtime) = serve(&rig.shed, &data);
    for (name, was) in kept {
        assert_eq!(entry(&data, name).as_deref(), Some(was));
    }
    for place in ["workflows", "workflow/w1", "run/r1", "flow/audit", "flowrun/f1"] {
        let gone = session.call(PageCall::Show { place: place.into() });
        let gone = gone.unwrap_err().to_string();
        assert!(gone.contains("There is no such page"), "{place}: {gone}");
    }
    for act in ["workflow.run", "run.answer", "flow.on", "flow.run", "flow.answer"] {
        let gone = rig
            .act(act, &[("id", "w1"), ("name", "audit")])
            .unwrap_err()
            .to_string();
        assert!(gone.contains("The service does not know that action"), "{act}: {gone}");
    }
    let web = reqwest::blocking::Client::builder().no_proxy().build().unwrap();
    let hook = |key: &str| {
        let answer = web.post(format!("{url}/hook/{key}")).body("{}").send().unwrap();
        (answer.status(), answer.text().unwrap())
    };
    assert_eq!(hook("s3cret-end-of-an-address"), hook("nobody-knows-this"));
    let (good, said) = Agent::of(&rig, &id).call("workflow_result", &json!({"result": 1}));
    assert!(!good && !said.is_empty(), "{said}");
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    assert!(texts(&session.store().details[&id]).contains(&"Done".to_owned()));
}

#[test]
fn a_leftover_that_cannot_be_read_does_not_stop_the_start() {
    let rig = rig();
    let leftovers = [
        ("trackers", r#"[{"token": "lin_s3cret"#),
        ("shares", r#"[{"token": "t0ken-of-the-link"#),
        ("schedules", r#"[{"id": "t1", "workflow": "w1""#),
        ("hook/t1", "{"),
    ];
    let data = older(&rig, &leftovers);
    let (_hub, _url, _session, _runtime) = serve(&rig.shed, &data);
    for (name, secret) in [("trackers", "lin_s3cret"), ("shares", "t0ken-of-the-link")] {
        assert!(entry(&data, name).is_none() && !holds(&data, secret), "{name}");
    }
}

const SIGHT: &str = "DROP VIEW kv; ALTER TABLE kept RENAME TO kv";

fn blind(data: &Path, key: &str) {
    let view = format!(
        "ALTER TABLE kv RENAME TO kept;
        CREATE VIEW kv AS SELECT key, CASE WHEN key = '{key}' AND NOT EXISTS (SELECT 1 FROM kept WHERE key = 'unswept')
            THEN json('cannot read ' || key) ELSE json END AS json FROM kept;
        CREATE TRIGGER puts INSTEAD OF INSERT ON kv BEGIN REPLACE INTO kept (key, json) VALUES (NEW.key, NEW.json); END;
        CREATE TRIGGER takes INSTEAD OF DELETE ON kv BEGIN DELETE FROM kept WHERE key = OLD.key; END;"
    );
    open(data).execute_batch(&view).unwrap();
}

#[test]
fn a_read_that_fails_once_stops_the_start_and_loses_nothing() {
    let rig = rig();
    let id = started(&rig);
    let data = leftovers(&rig, &id);
    open(&data)
        .execute("DELETE FROM kv WHERE key = 'trackers'", [])
        .unwrap();
    let kept = || ["hook/t1", "schedules", "shares"].map(|name| entry(&data, name).unwrap());
    let before = kept();
    for (at, key) in ["hook/t1", "schedules", "shares"].into_iter().enumerate() {
        blind(&data, key);
        let why = opened(&rig.shed, &data, 1).map(drop).unwrap_err().to_string();
        open(&data).execute_batch(SIGHT).unwrap();
        assert!(why.contains("malformed JSON"), "{key}: {why}");
        assert_eq!(kept()[at], before[at], "{key}");
        assert!(at == 2 || kept() == before, "{key}");
    }
    let (hub, _url, _session, _runtime) = serve(&rig.shed, &data);
    let tasks = hub.schedules();
    assert!(!tasks[0].on && tasks[0].prompt.is_empty() && tasks[1].on);
    let [calls, _, shares] = kept();
    assert!(calls.contains(r#""waiting":{}"#) && shares.contains("Also the logout"));
    assert!(!holds(&data, "t0ken-of-the-link"));
}

#[test]
fn a_file_that_something_else_reads_is_swept_with_the_next_start() {
    let rig = rig();
    let data = older(&rig, &[("trackers", TRACKER)]);
    let reader = open(&data);
    let begin = "PRAGMA journal_mode = WAL; BEGIN; SELECT count(*) FROM kv;";
    reader.execute_batch(begin).unwrap();
    drop(opened(&rig.shed, &data, 1).unwrap());
    assert_eq!(entry(&data, "unswept").as_deref(), Some("true"));
    drop(reader);
    drop(opened(&rig.shed, &data, 1).unwrap());
    assert!(entry(&data, "unswept").is_none() && !holds(&data, "lin_s3cret"));
}

#[test]
fn an_answer_to_an_old_card_of_a_guest_answers_no_question_of_the_agent() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    let ask = json!({"event": "approval_request", "id": "7", "tool": "ls", "options": []});
    rig.emit(&id, ask);
    until("the question", || rig.detail(&id).approval);
    let answer = |approval: &str, choice: &str| {
        let (thread, approval, choice) = (id.clone(), approval.into(), choice.into());
        rig.session.call(ThreadCall::Answer {
            thread,
            approval,
            asking: None,
            choice,
        })
    };
    let given = || {
        let sent = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Send);
        let inputs = sent.flat_map(|(_, p)| unframe(p["text"].as_str().unwrap_or_default()).unwrap_or_default());
        inputs.filter(|i| matches!(i, Input::Approve { .. })).count()
    };
    let refused = answer("l1", "send").unwrap_err().to_string();
    assert!(refused.contains("That request is over"), "{refused}");
    assert_eq!(given(), 0);
    answer("7", "allow").unwrap();
    assert_eq!(given(), 1);
}

#[test]
fn a_key_that_was_deleted_just_before_the_service_stopped_is_swept_with_the_next_start() {
    let rig = rig();
    let data = older(&rig, &[("unswept", "true"), ("trackers", TRACKER)]);
    open(&data)
        .execute("DELETE FROM kv WHERE key = 'trackers'", [])
        .unwrap();
    assert!(holds(&data, "lin_s3cret"));
    let (_hub, _url, _session, _runtime) = serve(&rig.shed, &data);
    assert!(!holds(&data, "lin_s3cret") && entry(&data, "unswept").is_none());
}

#[test]
fn a_second_start_changes_no_thread_that_was_read_and_settled_in_between() {
    let rig = rig();
    let id = started(&rig);
    let data = leftovers(&rig, &id);
    let (hub, _url, session, runtime) = serve(&rig.shed, &data);
    session.call(ThreadCall::Open { thread: id.clone() }).unwrap();
    let thread = id.clone();
    session.call(ThreadCall::Settle { thread, settled: true }).unwrap();
    drop((hub, session, runtime));
    let kept = || ["shares", "schedules", "hook/t1"].map(|name| entry(&data, name));
    let before = (threads(&data), kept());
    let (hub, ..) = serve(&rig.shed, &data);
    let thread = hub.world().thread(&id).unwrap().clone();
    assert_eq!((thread.settled, thread.unread), (true, false));
    assert_eq!((threads(&data), kept()), before);
}

fn started(rig: &Rig) -> String {
    let id = rig.start(&rig.project(false), false).id;
    until("the first prompt", || {
        (sent(rig, "Fix the login page") > 0).then_some(())
    });
    rig.finish(&id, "Fix the login page", "Done");
    id
}

fn leftovers(rig: &Rig, id: &str) -> PathBuf {
    let linked = Linked {
        place: Some("issue/p1/ENG-12".into()),
        kind: Tie::Issue,
        ..Linked::default()
    };
    rig.hub.edit(id, |r| r.thread.linked.push(linked)).unwrap();
    let shares = SHARED.replace("THREAD", id);
    let leftovers = [
        ("trackers", TRACKER),
        ("shares", &shares),
        ("schedules", &tasks()),
        ("hook/t1", CALLS),
    ];
    older(rig, &leftovers)
}

const REPORTED: (&str, &str) = (
    "POST /api/v1/repos/team/app/issues",
    r#"{"number": 3, "html_url": "https://forge.example.com/team/app/issues/3"}"#,
);

#[test]
fn what_was_meant_for_a_tracker_does_nothing_on_the_projects_site() {
    let rig = rig();
    let (web, asked) = site(&rig, &[REPORTED]);
    let project = at_site(&rig, "gitea", &web);
    let id = rig.start(&project, false).id;
    let agent = Agent::of(&rig, &id);
    let gone = "no longer works with issue trackers";
    let link = "https://linear.app/acme/issue/ENG-12/slow-login";
    for (tool, given) in [
        ("issue_new", json!({"title": "New", "group": "ENG"})),
        ("issue_new", json!({"title": "New", "group": ""})),
        ("issue_comment", json!({"issue": "3", "text": "Hi", "customer": true})),
        ("issue_comment", json!({"issue": "3", "text": "Hi", "customer": false})),
        ("issue_comment", json!({"issue": "ENG-12", "text": "Hi"})),
        ("issue_edit", json!({"issue": "eng-12", "title": "Slower"})),
        ("issue_move", json!({"issue": link, "state": "close"})),
        ("issue_read", json!({"issue": "ENG-12"})),
        ("link_item", json!({"item": "ENG-12"})),
    ] {
        let (good, said) = agent.call(tool, &given);
        assert!(!good && said.contains(gone), "{tool} {given}: {said}");
    }
    let (own, group) = (project.id.as_str(), format!("{}//ENG", project.id));
    let comment = [("project", own), ("text", "Hi")];
    let acts: [(&str, &[(&str, &str)]); 3] = [
        ("issue.new", &[("project", &group), ("title", "New")]),
        ("issue.comment", &[("number", "3"), ("open", "false")]),
        ("issue.comment", &[("number", "ENG-12")]),
    ];
    for (act, args) in acts {
        let refused = rig.act(act, &[&comment[..], args].concat()).unwrap_err().to_string();
        assert!(refused.contains(gone), "{act}: {refused}");
    }
    assert_eq!(*asked.lock().unwrap(), [""; 0]);
}

#[test]
fn an_agent_uses_the_issues_of_its_projects_site() {
    let rig = rig();
    let issue = r#"{"number": 3, "title": "Slow", "state": "open", "body": "It takes a minute", "user": {"login": "sam"},
        "labels": [{"name": "Bug"}], "html_url": "https://forge.example.com/team/app/issues/3"}"#;
    let list = format!("[{issue}]").leak();
    let answers = vec![
        ("GET /api/v1/repos/team/app/issues?", &*list),
        (
            "GET /api/v1/repos/team/app/issues/3/comments",
            r#"[{"body": "Same here", "user": {"login": "kim"}}]"#,
        ),
        ("GET /api/v1/repos/team/app/issues/3", issue),
        ("POST /api/v1/repos/team/app/issues", issue),
        ("PATCH /api/v1/repos/team/app/issues/3", issue),
    ];
    let (web, asked) = site(&rig, answers.leak());
    let project = at_site(&rig, "gitea", &web);
    let id = rig.start(&project, false).id;
    let agent = Agent::of(&rig, &id);
    let good = |tool: &str, given: Value| {
        let (good, said) = agent.call(tool, &given);
        assert!(good, "{tool}: {said}");
        said
    };
    assert_eq!(good("issues", json!({})).trim(), "- #3 Slow [Bug]");
    let read = good("issue_read", json!({"issue": "#3"}));
    assert!(
        read.contains("#3 Slow") && read.contains("It takes a minute") && read.contains("Same here"),
        "{read}"
    );
    let made = good("issue_new", json!({"title": "New", "body": "Why"}));
    assert_eq!(made, "Opened #3: https://forge.example.com/team/app/issues/3");
    good("issue_comment", json!({"issue": "3", "text": "Fixed"}));
    good("issue_edit", json!({"issue": "3", "title": "Slower"}));
    good("issue_move", json!({"issue": "3", "state": "close"}));
    good("issue_move", json!({"issue": "3", "state": "reopen"}));
    for given in [
        json!({"issue": "3", "state": "Done"}),
        json!({"issue": "ENG-12", "state": "close"}),
    ] {
        assert!(!agent.call("issue_move", &given).0);
    }
    let asked = asked.lock().unwrap().join("\n");
    for part in [
        r#""title":"New""#,
        r#""body":"Fixed""#,
        r#""title":"Slower""#,
        r#""state":"closed""#,
        r#""state":"open""#,
    ] {
        assert!(asked.contains(part), "{part}: {asked}");
    }
    assert_eq!(rows(&rig.page("issues"))[0].title, "Slow");
}
