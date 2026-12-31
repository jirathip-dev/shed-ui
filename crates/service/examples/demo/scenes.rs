use std::collections::VecDeque;
use std::error::Error;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::json;
use shed_client::fake::Shared;
use shed_ui_core::call::StartThread;
use shed_ui_core::{
    Arg, Body, Card, GitCall, PageCall, ProjectCall, Reply, ShelfCall, Slab, Status, Thread, ThreadCall, Tone,
};
use shed_ui_service::{Hub, now};

use crate::{call, end, repository, say};

pub type Outcome<T> = Result<T, Box<dyn Error>>;

pub const CLAUDE: &str = "claude-acp";
const CODEX: &str = "codex-acp";
const PATIENCE: Duration = Duration::from_secs(20);
const LATER: u64 = 1_000;

/// What the pretend agent does with the next prompt.
pub enum Act {
    End(&'static str),
    Fail,
    Ask(&'static str),
    Work(&'static [Work]),
}

/// A tool call, and how many seconds it takes when it ends.
pub struct Work(pub &'static str, pub &'static str, pub Option<u64>);

struct Scene {
    project: &'static str,
    title: &'static str,
    agents: &'static [&'static str],
    act: Act,
    pulls: &'static [u32],
}

static ACTS: Mutex<VecDeque<Act>> = Mutex::new(VecDeque::new());

pub fn acts<T>(change: impl FnOnce(&mut VecDeque<Act>) -> T) -> T {
    change(&mut ACTS.lock().unwrap_or_else(PoisonError::into_inner))
}

fn work(shed: &Shared, name: &str, steps: &[Work]) {
    for (i, Work(kind, command, secs)) in steps.iter().enumerate() {
        let step = |status: &str| {
            let files: &[&str] = if *kind == "edit" && !command.is_empty() {
                &[command]
            } else {
                &[]
            };
            json!({"event": "tool_call", "id": format!("{}-{i}", call("w")), "title": command, "kind": kind,
                "status": status, "locations": files, "raw_input": {"command": command}})
        };
        say(shed, name, step("in_progress"), secs.unwrap_or_default() * 1_000);
        if secs.is_some() {
            say(shed, name, step("completed"), 0);
        }
    }
}

/// Play what was planned for this prompt. The answer says whether something was.
pub fn play(shed: &Shared, name: &str) -> bool {
    let Some(act) = acts(VecDeque::pop_front) else {
        return false;
    };
    match act {
        Act::End(text) => {
            say(shed, name, json!({"event": "text", "text": text}), 0);
            end(shed, name, text, "end_turn");
        }
        Act::Fail => say(shed, name, json!({"event": "exited", "code": 1}), 0),
        Act::Ask(tool) => {
            let options = json!([{"id": "yes", "name": "Allow once", "kind": "allow_once"},
                {"id": "no", "name": "Decline", "kind": "reject_once"}]);
            let ask = json!({"event": "approval_request", "id": "1", "tool": tool, "options": options});
            say(shed, name, ask, 0);
        }
        Act::Work(steps) => work(shed, name, steps),
    }
    true
}

const fn scene(
    project: &'static str,
    title: &'static str,
    agents: &'static [&'static str],
    act: Act,
    pulls: &'static [u32],
) -> Scene {
    Scene {
        project,
        title,
        agents,
        act,
        pulls,
    }
}

fn at_work() -> Vec<Scene> {
    vec![
        scene(
            "meadow",
            "Dark mode for charts",
            &[CLAUDE, CODEX, CLAUDE],
            Act::Work(&[
                Work("edit", "../orchard/src/main.rs", Some(0)),
                Work("edit", "src/main.rs", Some(12)),
                Work("execute", "cargo test", None),
            ]),
            &[212, 208, 201],
        ),
        scene(
            "harbour",
            "Shared photo albums",
            &[CLAUDE],
            Act::End("616 tests passed"),
            &[90],
        ),
        scene("orchard", "Faster search", &[CODEX], Act::End("Released"), &[88]),
        scene(
            "lantern",
            "Sort by date",
            &[CLAUDE],
            Act::Work(&[Work("fetch", "", None)]),
            &[],
        ),
        scene(
            "harbour",
            "Album page",
            &[CLAUDE, CODEX],
            Act::Work(&[Work("read", "", None)]),
            &[],
        ),
        scene(
            "recipe-import-service",
            "Read recipes from photos and from handwritten notes",
            &[CODEX, CLAUDE, CODEX],
            Act::Work(&[
                Work("edit", "../atlas/src/main.rs", Some(0)),
                Work("edit", "../harbour/src/main.rs", Some(0)),
                Work("edit", "src/main.rs", Some(0)),
                Work("edit", "", None),
            ]),
            &[401, 402],
        ),
    ]
}

fn scenes() -> Vec<Scene> {
    let mut all = at_work();
    all.extend([
        scene(
            "lantern",
            "Retry failed uploads",
            &[CLAUDE],
            Act::Work(&[Work("edit", "", None)]),
            &[],
        ),
        scene("atlas", "Shorter build", &[CODEX], Act::End("Twice as fast"), &[]),
        scene("orchard", "Import old recipes", &[CLAUDE], Act::Fail, &[]),
        scene(
            "atlas",
            "New sign-in page",
            &[CODEX, CLAUDE],
            Act::Ask("Keep the old password reset link next to the new sign-in?"),
            &[301, 302, 303, 304, 305, 306],
        ),
    ]);
    all
}

pub fn wait(hub: &Hub, id: &str, ready: impl Fn(&Thread) -> bool) -> Outcome<()> {
    let from = Instant::now();
    while from.elapsed() < PATIENCE {
        if hub.snapshot().threads.iter().any(|t| t.id == id && ready(t)) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    Err(format!("the thread {id} did not get there").into())
}

pub fn started(hub: &Arc<Hub>, project: Option<String>, title: &str, agent: &str, act: Act) -> Outcome<String> {
    acts(|a| a.push_back(act));
    let start = StartThread {
        project,
        text: title.to_owned(),
        agent: agent.to_owned(),
        ..StartThread::default()
    };
    let Reply::Thread { thread } = hub.call(ThreadCall::Start(start), "local")? else {
        return Err("no thread".into());
    };
    Ok(thread.id)
}

pub fn pages(hub: &Arc<Hub>, count: usize) -> Outcome<()> {
    let start = StartThread {
        text: "Page 0".into(),
        agent: "claude-acp".into(),
        ..StartThread::default()
    };
    let Reply::Thread { thread } = hub.call(ThreadCall::Start(start), "local")? else {
        return Err("no thread".into());
    };
    for n in 1..count {
        wait(hub, &thread.id, |t| {
            matches!(t.status, Status::Idle) && t.finished.is_some()
        })?;
        let (text, id) = (format!("Page {n}"), thread.id.clone());
        hub.call(
            ThreadCall::Send {
                thread: id,
                text,
                files: Vec::new(),
                now: false,
            },
            "local",
        )?;
        wait(hub, &thread.id, |t| matches!(t.status, Status::Working))?;
    }
    Ok(())
}

const fn shows(act: &Act, thread: &Thread) -> bool {
    match act {
        Act::End(_) => matches!(thread.status, Status::Idle) && thread.finished.is_some(),
        Act::Fail => matches!(thread.status, Status::Failed),
        Act::Ask(_) => matches!(thread.status, Status::Approval),
        Act::Work(_) => matches!(thread.status, Status::Working),
    }
}

const fn like(act: &Act) -> Act {
    match act {
        Act::End(text) => Act::End(text),
        Act::Fail => Act::Fail,
        Act::Ask(tool) => Act::Ask(tool),
        Act::Work(steps) => Act::Work(steps),
    }
}

fn run(hub: &Arc<Hub>, project: &str, scene: &Scene) -> Outcome<String> {
    let last = scene.agents.len().saturating_sub(1);
    let mut id = String::new();
    for (i, agent) in scene.agents.iter().enumerate() {
        let act = if i == last {
            like(&scene.act)
        } else {
            Act::End("Done so far")
        };
        let goal = like(&act);
        if i == 0 {
            id = started(hub, Some(project.to_owned()), scene.title, agent, act)?;
        } else {
            let (thread, agent, model) = (id.clone(), (*agent).to_owned(), None);
            hub.call(ThreadCall::SetAgent { thread, agent, model }, "local")?;
            acts(|a| a.push_back(act));
            let send = ThreadCall::Send {
                thread: id.clone(),
                text: "Go on with it".into(),
                files: Vec::new(),
                now: false,
            };
            hub.call(send, "local")?;
        }
        if acts(|a| a.is_empty()) || !matches!(goal, Act::End(_)) {
            wait(hub, &id, |t| shows(&goal, t))?;
        }
        let from = Instant::now();
        while !acts(|a| a.is_empty()) && from.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_millis(30));
        }
        wait(hub, &id, |t| shows(&goal, t))?;
    }
    for number in scene.pulls {
        let (thread, item) = (id.clone(), format!("!{number}"));
        hub.call(GitCall::Link { thread, item }, "local")?;
    }
    Ok(id)
}

fn sort(hub: &Arc<Hub>, ids: &[(&str, String)]) -> Outcome<()> {
    let of = |title: &str| ids.iter().find(|(t, _)| *t == title).map(|(_, id)| id.clone());
    let groups: [(&str, &[&str]); 2] = [
        (
            "Autumn launch",
            &[
                "New sign-in page",
                "Album page",
                "Read recipes from photos and from handwritten notes",
            ],
        ),
        ("Tidy up", &["Sort by date", "Retry failed uploads"]),
    ];
    for (name, titles) in groups {
        let threads = titles.iter().filter_map(|title| of(title)).collect();
        let group = Some(name.to_owned());
        hub.call(ShelfCall::Join { threads, group }, "local")?;
    }
    let thread = of("Shorter build").ok_or("no quiet thread")?;
    hub.call(ThreadCall::Seen { thread }, "local")?;
    Ok(())
}

fn review(hub: &Arc<Hub>, project: &str) -> Outcome<()> {
    acts(|a| a.push_back(Act::Work(&[Work("read", "", None)])));
    let args = [("project", project), ("number", "49"), ("text", "Review it")];
    let args = args.map(|(name, value)| Arg {
        key: name.into(),
        value: value.into(),
    });
    let call = PageCall::Act {
        act: "pull.thread".into(),
        args: args.to_vec(),
    };
    let Reply::Outcome { outcome } = hub.call(call, "local")? else {
        return Err("no thread to review in".into());
    };
    let id = outcome.thread.ok_or("no thread to review in")?;
    wait(hub, &id, |t| t.status == Status::Working)?;
    let title = "Faster first load".into();
    hub.call(ThreadCall::Rename { thread: id, title }, "local")?;
    Ok(())
}

fn appoint(hub: &Arc<Hub>, control: &str) -> Outcome<()> {
    let orders = "Watch the threads for me. Tell me only what I have to decide.";
    for (act, key, value) in [
        ("control.hear", "every", "60"),
        ("control.rules", "rules", orders),
        ("control.set", "thread", control),
    ] {
        let arg = Arg {
            key: key.into(),
            value: value.into(),
        };
        let (act, args) = (act.into(), vec![arg]);
        hub.call(PageCall::Act { act, args }, "local")?;
    }
    Ok(())
}

fn write(hub: &Arc<Hub>, ids: &[(&str, String)]) -> Outcome<()> {
    let of = |title: &str| ids.iter().find(|(t, _)| *t == title).map(|(_, id)| id.clone());
    let control = started(hub, None, "Control", CLAUDE, Act::End("Import old recipes failed"))?;
    wait(hub, &control, |t| t.finished.is_some())?;
    hub.call(
        ThreadCall::Seen {
            thread: control.clone(),
        },
        "local",
    )?;
    appoint(hub, &control)?;
    let album = of("Album page").ok_or("no thread for the card")?;
    let card = Card {
        id: "album-launch".into(),
        title: "Album launch".into(),
        thread: album.clone(),
        written: now(),
        parts: vec![Slab::Gauge {
            name: "Beta testers".into(),
            percent: 76,
            about: "38 of 50".into(),
            tone: Tone::Plain,
        }],
    };
    hub.world().say(&album, &|e| hub.emit(e), Body::Card(card))?;
    let search = of("Faster search").ok_or("no thread to settle")?;
    hub.call(ThreadCall::Seen { thread: search.clone() }, "local")?;
    let (thread, settled) = (search, true);
    hub.call(ThreadCall::Settle { thread, settled }, "local")?;
    Ok(())
}

/// Fill the demo with threads in every state, two groups, their pull requests and an old card.
pub fn fill(hub: &Arc<Hub>, dir: &Path) -> Outcome<()> {
    let mut projects: Vec<(&str, String)> = Vec::new();
    for name in [
        "atlas",
        "harbour",
        "lantern",
        "meadow",
        "orchard",
        "recipe-import-service",
    ] {
        let path = repository(dir, name)?.display().to_string();
        hub.call(ProjectCall::Add { path: path.clone() }, "local")?;
        let known = hub.snapshot().projects;
        let id = known
            .iter()
            .find(|p| p.name == name)
            .ok_or("no such project")?
            .id
            .clone();
        projects.push((name, id));
    }
    let of = |name: &str| projects.iter().find(|(n, _)| *n == name).map(|(_, id)| id.as_str());
    let mut ids = Vec::new();
    for scene in scenes() {
        let project = of(scene.project).ok_or("no such project")?;
        ids.push((scene.title, run(hub, project, &scene)?));
    }
    review(hub, of("atlas").ok_or("no such project")?)?;
    for number in [208, 201, 90, 88] {
        std::fs::write(dir.join(format!("merged-{number}")), "")?;
    }
    hub.look_at_linked();
    write(hub, &ids)?;
    sort(hub, &ids)?;
    let tests = ids.iter().find(|(title, _)| *title == "Dark mode for charts");
    let (_, tests) = tests.ok_or("no thread that tests")?;
    hub.mind_deeds(now() + LATER);
    std::thread::sleep(Duration::from_secs(12));
    hub.mind_deeds(now() + LATER);
    wait(hub, tests, |t| t.stand().0.word() == "Testing")
}
