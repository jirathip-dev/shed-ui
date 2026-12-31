use crate::late::is;
use crate::queue::cancelled;
use crate::rig::{Rig, kept, rig, rows, serve, until};
use reqwest::blocking::{Client, Response};
use reqwest::redirect::Policy;
use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::Status;
use std::process::{Command as Shell, Output};

const PROOF: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const LETTER: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const BACK: &str = "http://localhost:4321/back";

pub fn web() -> Client {
    Client::builder().redirect(Policy::none()).no_proxy().build().unwrap()
}

fn read(answer: Response) -> Value {
    serde_json::from_str(&answer.text().unwrap()).unwrap()
}

fn form(pairs: &[(&str, &str)]) -> String {
    let mut url = reqwest::Url::parse("http://localhost").unwrap();
    url.query_pairs_mut().extend_pairs(pairs);
    url.query().unwrap().to_owned()
}

fn known(rig: &Rig) -> String {
    let app = json!({"client_name": "Terminal <b>", "redirect_uris": ["http://localhost:1/back"]});
    let answer = web().post(format!("{}/outside/register", rig.url)).json(&app).send();
    read(answer.unwrap())["client_id"].as_str().unwrap().to_owned()
}

fn agree(rig: &Rig, client: &str, level: &str, code: &str) -> Response {
    let said = form(&[
        ("response_type", "code"),
        ("client_id", client),
        ("redirect_uri", BACK),
        ("state", "s&1"),
        ("code_challenge", LETTER),
        ("code_challenge_method", "S256"),
        ("level", level),
        ("pairing", code),
    ]);
    web()
        .post(format!("{}/outside/enter", rig.url))
        .body(said)
        .send()
        .unwrap()
}

fn ticket(rig: &Rig, client: &str, code: &str, proof: &str) -> Value {
    let said = form(&[
        ("grant_type", "authorization_code"),
        ("client_id", client),
        ("redirect_uri", BACK),
        ("code", code),
        ("code_verifier", proof),
    ]);
    read(
        web()
            .post(format!("{}/outside/token", rig.url))
            .body(said)
            .send()
            .unwrap(),
    )
}

fn code(rig: &Rig) -> String {
    rig.act("outside.code", &[]).unwrap();
    rows(&rig.page("outside"))[0].title.clone()
}

fn granted(answer: &Response) -> String {
    let to = answer.headers()["location"].to_str().unwrap();
    assert!(to.starts_with(BACK) && to.ends_with("&state=s%261"), "{to}");
    let url = reqwest::Url::parse(to).unwrap();
    url.query_pairs().find(|(k, _)| k == "code").unwrap().1.into_owned()
}

pub fn enter(rig: &Rig, level: &str) -> String {
    let client = known(rig);
    let code = granted(&agree(rig, &client, level, &code(rig)));
    let told = ticket(rig, &client, &code, PROOF);
    told["access_token"].as_str().unwrap().to_owned()
}

fn say(rig: &Rig, token: &str, method: &str, params: &Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let answer = web()
        .post(format!("{}/mcp", rig.url))
        .bearer_auth(token)
        .json(&body)
        .send();
    let text = answer.unwrap().text().unwrap();
    let mut lines = text.lines().map(|l| l.strip_prefix("data: ").unwrap_or(l));
    let told: Value = lines.find_map(|l| serde_json::from_str(l).ok()).unwrap();
    told["result"].clone()
}

pub fn call(rig: &Rig, token: &str, name: &str, given: &Value) -> Result<Value, String> {
    let told = say(rig, token, "tools/call", &json!({"name": name, "arguments": given}));
    if told["isError"] == true {
        return Err(told["content"][0]["text"].as_str().unwrap().to_owned());
    }
    Ok(told["structuredContent"].clone())
}

#[test]
fn an_app_gets_in_with_a_code_once_and_only_with_its_own_proof() {
    let rig = rig();
    let shut = web().post(format!("{}/mcp", rig.url)).json(&json!({})).send().unwrap();
    assert_eq!(shut.status(), 401);
    let way = shut.headers()["www-authenticate"].to_str().unwrap().to_owned();
    let at = way.split('"').nth(1).unwrap();
    let from = read(web().get(at).send().unwrap())["authorization_servers"][0].clone();
    assert_eq!(from, rig.url.as_str());
    let client = known(&rig);
    let wrong = agree(&rig, &client, "full", "AAAAAAAA");
    assert_eq!(wrong.status(), 403);
    let shown = wrong.text().unwrap();
    assert!(
        shown.contains("Terminal &lt;b&gt;") && !shown.contains("AAAAAAAA"),
        "{shown}"
    );
    let good = code(&rig);
    assert_eq!(agree(&rig, "7b7d.00", "full", &good).status(), 400);
    let grant = granted(&agree(&rig, &client, "read", &good));
    assert_eq!(agree(&rig, &client, "full", &good).status(), 403);
    assert_eq!(ticket(&rig, &client, &grant, "stolen")["error"], "invalid_grant");
    assert_eq!(ticket(&rig, &client, &grant, PROOF)["error"], "invalid_grant");
    let token = enter(&rig, "read");
    let page = rig.page("outside");
    let row = rows(&page)
        .into_iter()
        .find(|r| r.title.starts_with("Terminal"))
        .unwrap();
    let id = row.actions[0].args[0].value.clone();
    let device = web()
        .get(format!("{}/api/v1/snapshot", rig.url))
        .bearer_auth(&token)
        .send();
    assert_eq!(device.unwrap().status(), 401);
    rig.act("outside.remove", &[("id", id.as_str())]).unwrap();
    let after = web()
        .post(format!("{}/mcp", rig.url))
        .bearer_auth(&token)
        .json(&json!({}))
        .send();
    assert_eq!(after.unwrap().status(), 401);
}

#[test]
fn an_app_does_only_what_it_was_let_in_for() {
    let rig = rig();
    let project = rig.project(false);
    let names = |token: &str| {
        let all = say(&rig, token, "tools/list", &json!({}))["tools"].clone();
        all.as_array().unwrap().len()
    };
    let (read, ask) = (enter(&rig, "read"), enter(&rig, "ask"));
    assert_eq!((names(&read), names(&ask)), (3, 8));
    let start = json!({"prompt": "Fix it", "project": project.name});
    assert!(
        call(&rig, &read, "thread_start", &start)
            .unwrap_err()
            .contains("may not use it")
    );
    let mut full = start.clone();
    full["access"] = json!("full");
    assert!(call(&rig, &ask, "thread_start", &full).is_err());
    let mine = call(&rig, &ask, "thread_start", &start).unwrap()["thread"].clone();
    let seen = call(&rig, &read, "thread_read", &json!({"thread": mine})).unwrap();
    assert_eq!(
        (&seen["full_access"], &seen["messages"][0]["text"]),
        (&json!(false), &json!("Fix it"))
    );
    let local = std::fs::read_to_string(rig.dir.path().join("data/token")).unwrap();
    let free = call(&rig, &local, "thread_start", &full).unwrap()["thread"].clone();
    let more = json!({"thread": free, "text": "Go on"});
    assert!(
        call(&rig, &ask, "thread_send", &more)
            .unwrap_err()
            .contains("without asking")
    );
    call(&rig, &local, "thread_send", &more).unwrap();

    let change = |token: &str, given: Value| call(&rig, token, "thread_change", &given);
    let both = json!({"threads": [mine, free], "group": "Launch", "settled": false});
    assert!(change(&ask, both.clone()).unwrap_err().contains("without asking"));
    assert!(change(&read, json!({"thread": mine, "title": "x"})).is_err());
    assert!(change(&ask, json!({"title": "x"})).unwrap_err().contains("Give thread"));
    change(&local, both).unwrap();
    change(&ask, json!({"thread": mine, "title": "Lamps"})).unwrap();
    let rename = json!({"rename_group": "Launch", "group": "Release"});
    assert!(change(&ask, rename.clone()).is_err());
    change(&local, rename).unwrap();
    let all = rig.hub.snapshot().threads;
    assert!(all.len() == 2 && all.iter().all(|t| t.group.as_deref() == Some("Release")));
    assert!(
        all.iter()
            .any(|t| t.title == "Lamps" && Some(t.id.as_str()) == mine.as_str())
    );
}

#[test]
fn a_stop_that_names_no_real_turn_is_refused() {
    let rig = rig();
    let project = rig.project(false);
    let full = enter(&rig, "full");
    let start = json!({"prompt": "Fix it", "project": project.name});
    let begun = call(&rig, &full, "thread_start", &start).unwrap();
    let (id, turn) = (begun["thread"].as_str().unwrap(), begun["turn"].as_u64().unwrap());
    until("the agent", || (!rig.prompts().is_empty()).then_some(()));
    rig.emit(id, json!({"event": "turn", "prompt": "Fix it", "agent": []}));
    is(&rig, id, Status::Working);
    let (again, ..) = serve(&rig.shed, &kept(&rig));
    assert_eq!(again.world().live(id).unwrap().record.began, turn);

    let stop = |turn: Value| call(&rig, &full, "thread_stop", &json!({"thread": id, "turn": turn}));
    let odd = [
        json!(0),
        json!(-1),
        json!(1.5),
        json!("x"),
        json!(turn.to_string()),
        Value::Null,
    ];
    for odd in odd {
        let no = stop(odd.clone()).unwrap_err();
        assert!(no.contains("has to be the number that thread_start gave"), "{odd} {no}");
    }
    assert!(stop(json!(turn + 1)).unwrap_err().contains("That turn is over"));
    assert!(!cancelled(&rig));
    assert_eq!(rig.hub.world().live(id).unwrap().record.asked, []);
    stop(json!(turn)).unwrap();
    assert!(cancelled(&rig));
}

fn terminal(rig: &Rig, words: &[&str]) -> Output {
    let (_, port) = rig.url.rsplit_once(':').unwrap();
    let data = rig.dir.path().join("data");
    let mut run = Shell::new(env!("CARGO_BIN_EXE_shed-ui-service"));
    run.args(words).args(["--port", port, "--data"]).arg(data);
    run.output().unwrap()
}

#[test]
fn a_terminal_starts_a_thread_and_waits_for_its_answer() {
    let rig = rig();
    let project = rig.project(false);
    let out = |o: &Output| String::from_utf8_lossy(&o.stdout).trim().to_owned();
    let id = out(&terminal(&rig, &["thread", "start", &project.path, "Count the lamps"]));
    until("the agent", || (!rig.prompts().is_empty()).then_some(()));
    let done = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| terminal(&rig, &["thread", "wait", &id]));
        rig.turn(&id, "Count the lamps", "Four lamps");
        waiting.join().unwrap()
    });
    assert_eq!((out(&done).as_str(), done.status.code()), ("Four lamps", Some(0)));
    let shown = terminal(&rig, &["thread", "show", &id, "--json"]);
    let shown: Value = serde_json::from_str(&out(&shown)).unwrap();
    assert_eq!(
        (&shown["status"], &shown["messages"][1]["from"]),
        (&json!("done"), &json!("agent"))
    );
    let lost = terminal(&rig, &["thread", "send", "nowhere", "Hello"]);
    assert_eq!(lost.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&lost.stderr).contains("thread"));
}

#[test]
fn a_terminal_that_waits_for_a_stopped_thread_does_not_end_as_if_it_had_worked() {
    let rig = rig();
    let project = rig.project(false);
    let ends = |id: &str| {
        let done = terminal(&rig, &["thread", "wait", id]);
        let said = String::from_utf8_lossy(&done.stderr).trim().to_owned();
        (done.status.code(), said)
    };
    let id = rig.start(&project, false).id;
    until("the agent", || (rig.prompts().len() == 1).then_some(()));
    let turn = json!({"event": "turn", "prompt": "Fix the login page", "agent": []});
    rig.emit(&id, turn);
    is(&rig, &id, Status::Working);
    rig.emit(&id, json!({"event": "text", "text": "I look at the form"}));
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "cancelled"}));
    is(&rig, &id, Status::Idle);
    assert_eq!(ends(&id), (Some(3), "stopped".into()));

    rig.shed.hold(Method::Run, None);
    let early = rig.start(&project, false).id;
    rig.hub.stop(&early).unwrap();
    rig.shed.release(Method::Run, None);
    is(&rig, &early, Status::Failed);
    assert_eq!(ends(&early), (Some(3), "stopped".into()));

    rig.hub
        .edit(&id, |r| {
            (r.thread.status, r.thread.error) = (Status::Failed, Some("The disk is full".into()));
        })
        .unwrap();
    assert_eq!(ends(&id), (Some(1), String::new()));
}
