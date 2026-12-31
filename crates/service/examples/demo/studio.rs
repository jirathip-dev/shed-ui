use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command as Shell;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use shed_client::proto::RunParams;
use shed_ui_core::page::Block;
use shed_ui_core::{Arg, PageCall, ProjectCall, Reply, Stand, Status};
use shed_ui_service::{Hub, Reading};

use crate::scenes::{Act, CLAUDE, Outcome, Work, acts, started, wait};

const PROJECT: &str = "harbour";

static DOORS: Mutex<BTreeMap<String, (String, String)>> = Mutex::new(BTreeMap::new());

pub(crate) fn fills_up(hub: &Arc<Hub>, there: &Arc<Hub>) {
    let low = |there: &Hub| {
        there.feel(Reading {
            disk: Some(4_200_000_000),
            ..Reading::default()
        });
    };
    low(there);
    for computer in hub.snapshot().fleet.computers {
        hub.ask_how(&computer.id);
    }
    let there = Arc::downgrade(there);
    std::thread::spawn(move || {
        while let Some(there) = there.upgrade() {
            low(&there);
            drop(there);
            std::thread::sleep(Duration::from_millis(200));
        }
    });
}

/// Remember where the agent of a thread finds the tools of shed-ui.
pub fn learn(params: &RunParams) {
    let door = || {
        let all = serde_json::to_value(&params.tools).ok()?;
        let server = all.pointer("/servers/0")?;
        let url = server.get("url")?.as_str()?.to_owned();
        let pass = server.pointer("/headers/Authorization/plain")?.as_str()?.to_owned();
        Some((params.name.clone()?, (url, pass)))
    };
    if let Some((name, door)) = door() {
        DOORS.lock().unwrap_or_else(PoisonError::into_inner).insert(name, door);
    }
}

fn delegate(thread: &str, given: &Value) -> Outcome<()> {
    let doors = DOORS.lock().unwrap_or_else(PoisonError::into_inner);
    let door = doors.get(&format!("ui-{thread}")).cloned();
    drop(doors);
    let (url, pass) = door.ok_or("its agent has no tools")?;
    let ask = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "delegate", "arguments": given}});
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_mins(1));
    let answer = client
        .build()?
        .post(url)
        .header("Authorization", pass)
        .json(&ask)
        .send()?;
    let text = answer.text()?;
    let lines = text.lines().map(|l| l.strip_prefix("data: ").unwrap_or(l));
    let told = lines.filter_map(|l| serde_json::from_str::<Value>(l).ok()).next_back();
    let result = told.and_then(|t| t.get("result").cloned()).ok_or("no answer")?;
    if result.get("isError") == Some(&json!(true)) {
        return Err(result.to_string().into());
    }
    Ok(())
}

fn act(hub: &Arc<Hub>, act: &str, args: &[(&str, &str)]) -> Outcome<Reply> {
    let arg = |(key, value): &(&str, &str)| Arg {
        key: (*key).into(),
        value: (*value).into(),
    };
    let (act, args) = (act.into(), args.iter().map(arg).collect());
    Ok(hub.call(PageCall::Act { act, args }, "local")?)
}

fn copied(there: &Arc<Hub>, dir: &Path) -> Outcome<()> {
    let at = dir.join("studio").join(PROJECT);
    let mut from = Shell::new("git");
    from.args(["remote", "get-url", "origin"])
        .current_dir(dir.join(PROJECT));
    let from = String::from_utf8(from.output()?.stdout)?;
    let clone = ["clone", "-q", "--branch", "main", from.trim()];
    let made = Shell::new("git").args(clone).arg(&at).status()?;
    if !made.success() {
        return Err("git could not copy the project".into());
    }
    let path = at.display().to_string();
    there.call(ProjectCall::Add { path }, "local")?;
    Ok(())
}

fn linked(hub: &Arc<Hub>, there: &Arc<Hub>, port: u16) -> Outcome<()> {
    act(there, "outside.code", &[])?;
    let place = "outside".into();
    let Reply::Page { page } = there.call(PageCall::Show { place }, "local")? else {
        return Err("no page with the code".into());
    };
    let code = page.blocks.iter().find_map(|block| match block {
        Block::Row(row) => Some(row.title.clone()),
        _ => None,
    });
    let code = code.ok_or("no code to link with")?;
    let address = format!("http://127.0.0.1:{port}");
    act(
        hub,
        "computer.link",
        &[("address", &address), ("code", &code), ("level", "full")],
    )?;
    Ok(())
}

/// Give a thread agents on this computer and on a second one: one that works, one that asks and one that is done.
pub fn fill(hub: &Arc<Hub>, there: &Arc<Hub>, port: u16, dir: &Path) -> Outcome<()> {
    copied(there, dir)?;
    linked(hub, there, port)?;
    let known = hub.snapshot().projects;
    let project = known.into_iter().find(|p| p.name == PROJECT).map(|p| p.id);
    let look = || Act::Work(&[Work("read", "", None)]);
    let id = started(hub, project, "Print the albums", CLAUDE, look())?;
    wait(hub, &id, |t| t.status == Status::Working)?;
    let work = [
        (None, "Check the paper sizes", look()),
        (
            Some("Studio"),
            "Run the slow tests",
            Act::Work(&[Work("execute", "cargo test", None)]),
        ),
        (
            Some("Studio"),
            "Choose the paper",
            Act::Ask("Which paper should the albums be printed on?"),
        ),
        (
            Some("Studio"),
            "Colour profiles",
            Act::End("Both printers have one now"),
        ),
    ];
    for (n, (computer, title, act)) in work.into_iter().enumerate() {
        acts(|a| a.push_back(act));
        let given = json!({"computer": computer, "title": title, "prompt": title, "worktree": false, "wait": false});
        delegate(&id, &given)?;
        let place = if computer.is_some() { there } else { hub };
        let begun = |h: &Hub| {
            h.snapshot()
                .threads
                .iter()
                .any(|t| t.title == title && t.status != Status::Starting)
        };
        for _ in 0..400 {
            if begun(place) && acts(|a| a.is_empty()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        wait(hub, &id, |t| t.helpers.len() == n.min(3))?;
    }
    let stands = [Stand::NeedsYou, Stand::Done];
    wait(hub, &id, |t| {
        stands.iter().all(|s| t.helpers.iter().any(|h| h.stand == *s))
    })
}

/// Threads that somebody started on that computer itself.
pub fn own(there: &Arc<Hub>) -> Outcome<()> {
    let project = there.snapshot().projects.into_iter().find(|p| p.name == PROJECT);
    let project = project.map(|p| p.id);
    let ask = Act::Ask("May I delete the 12 pictures that are there twice?");
    let asks = started(there, project.clone(), "Clear out the picture folder", CLAUDE, ask)?;
    wait(there, &asks, |t| t.status == Status::Approval)?;
    let work = Act::Work(&[Work("edit", "", None)]);
    let works = started(there, project.clone(), "Sort the old photos", CLAUDE, work)?;
    wait(there, &works, |t| t.status == Status::Working)?;
    for n in 0.. {
        if acts(|a| a.is_empty()) {
            break;
        }
        if n == 400 {
            return Err("nobody took up the work on the old photos".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let done = started(there, project, "Count the albums", CLAUDE, Act::End("12 albums"))?;
    wait(there, &done, |t| t.status == Status::Idle && t.finished.is_some())
}
