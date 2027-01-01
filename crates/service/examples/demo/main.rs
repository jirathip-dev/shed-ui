#![expect(clippy::print_stdout, reason = "the address and the code are for whoever ran it")]

mod scenes;
mod studio;

use std::collections::BTreeSet;
use std::error::Error;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command as Shell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use shed_client::fake::{Server, Shared};
use shed_client::proto::{ErrorCode, Input, Method, RpcError, RunParams};
use shed_ui_core::{DeviceCall, ProjectCall, Reply};
use shed_ui_service::{Config, Hub, router};

const REPLY: &str = "The greeting now says **Hello, shed**.\n\n| File | Change | Why |\n|---|---|---|\n| `src/main.rs` | \
                     greeting and a farewell | Whoever starts the program sees at once that it works, and a farewell says \
                     that it has ended and nothing is left to do |\n| The tests | none yet | Nothing checks the words so far, \
                     so a later change of the greeting would go unseen until somebody reads it |\n\n\
                     ```rust\nfn main() {\n    println!(\"Hello, shed\"); // new\n}\n```\n\n\
                     - It builds\n- Nothing is committed yet";

const GH: &str = r#"#!/bin/sh
who='"author": {"login": "sam"}, "updatedAt": "2026-01-01T09:00:00Z", "createdAt": "2026-01-01T09:00:00Z"'
number=7
branch=main
[ "$1 $2" = "pr view" ] || [ "$1 $2" = "pr checkout" ] && number="${3##*/}"
case "$number" in
49) title="Faster first load" branch=first-load ;;
88) title="Faster search" ;;
90) title="Shared photo albums" ;;
201) title="Theme switch" ;;
208) title="Chart colours" ;;
212) title="Dark mode for charts" ;;
30?) title="Sign-in page, part $((number - 300))" ;;
40?) title="Recipes from photos, part $((number - 400))" ;;
*) number=7 title="Greet by name" ;;
esac
state=OPEN
[ -e "$(dirname "$0")/merged-$number" ] && state=MERGED
pull='{"number": '$number', "title": "'$title'", "state": "'$state'", "isDraft": false, "url": "https://github.com/example/hello/pull/'$number'",
"headRefName": "'$branch'", "baseRefName": "main", "reviewDecision": "REVIEW_REQUIRED", "mergeable": "MERGEABLE",
"statusCheckRollup": [{"name": "build", "conclusion": "SUCCESS", "detailsUrl": "https://example.com"}, {"name": "test", "status": "IN_PROGRESS"}],
"additions": 3, "deletions": 1, "changedFiles": 1, "body": "Says **who** it greets.\\n\\n<details><summary>Notes</summary>One more line</details>",
"comments": [{"author": {"login": "kim"}, "body": "Looks good", "createdAt": "2026-01-01T10:00:00Z"}], "reviews": [], "commits": [],
"labels": [{"name": "greeting"}], "reviewRequests": [], "assignees": [], '$who'}'
issue='{"number": 3, "title": "Say goodbye too", "state": "OPEN", "url": "https://github.com/example/hello/issues/3",
"body": "The program should part on good terms.", "labels": [{"name": "idea"}], "assignees": [], "comments": [], '$who'}'
case "$1 $2" in
"pr list") echo "[$pull]" ;;
"pr view") echo "$pull" ;;
"pr diff") printf 'diff --git a/src/main.rs b/src/main.rs\n--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1,3 +1,3 @@\n fn main() {\n-    println!("Hello");\n+    println!("Hello, you");\n }\n' ;;
"pr checkout") git checkout -qb "$branch" ;;
"pr create") echo https://github.com/example/hello/pull/8 ;;
"issue list") echo "[$issue]" ;;
"issue view") echo "$issue" ;;
"api user") echo sam ;;
"--version ") echo "gh version 2.0.0" ;;
esac
"#;

static TURN: AtomicU32 = AtomicU32::new(0);
static BUSY: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn busy<T>(change: impl FnOnce(&mut BTreeSet<String>) -> T) -> T {
    change(&mut BUSY.lock().unwrap_or_else(PoisonError::into_inner))
}

fn end(shed: &Shared, name: &str, text: &str, reason: &str) {
    if busy(|b| b.remove(name)) {
        say(
            shed,
            name,
            json!({"event": "reply", "text": text, "stop_reason": reason}),
            0,
        );
    }
}

fn call(name: &str) -> String {
    format!("{name}-{}", TURN.load(Ordering::Relaxed))
}

fn say(shed: &Shared, name: &str, event: Value, pause: u64) {
    if let Ok(kind) = serde_json::from_value(event) {
        shed.with(|w| w.emit(name, kind));
    }
    std::thread::sleep(Duration::from_millis(pause));
}

fn begin(shed: &Shared, name: &str, prompt: &str, cwd: &Path) {
    if !busy(|b| b.insert(name.to_owned())) {
        say(
            shed,
            name,
            json!({"event": "text", "text": "\n\nRight, I'll take that along."}),
            0,
        );
        return;
    }
    TURN.fetch_add(1, Ordering::Relaxed);
    let file = cwd.join("src/main.rs");
    let read = json!({"event": "tool_call", "id": call("r1"), "title": "Read src/main.rs", "kind": "read",
        "status": "completed", "locations": [file]});
    let plan = json!({"event": "plan", "entries": [{"content": "Read the greeting", "status": "completed"},
        {"content": "Change it", "status": "in_progress"}]});
    let ask = json!({"event": "approval_request", "id": "1", "tool": "cargo run", "options": [
        {"id": "yes", "name": "Allow once", "kind": "allow_once"},
        {"id": "always", "name": "Always allow", "kind": "allow_always"},
        {"id": "no", "name": "Decline", "kind": "reject_once"}],
        "call": {"rawInput": {"command": "cargo run --quiet"}}});
    say(shed, name, json!({"event": "turn", "prompt": prompt, "agent": []}), 300);
    if scenes::play(shed, name) {
        return;
    }
    if prompt.starts_with("Page ") {
        let text = format!(
            "{prompt} is read. It is one of many, so this thread is longer than what the app lays out at first."
        );
        say(shed, name, json!({"event": "text", "text": text}), 300);
        return end(shed, name, &text, "end_turn");
    }
    if prompt.contains("side question") {
        let text = "It is in `src/main.rs`, and **only** there. No test covers it.";
        say(shed, name, json!({"event": "text", "text": text}), 300);
        return end(shed, name, text, "end_turn");
    }
    say(
        shed,
        name,
        json!({"event": "text", "text": "I'll look at the greeting first."}),
        300,
    );
    say(shed, name, read, 300);
    say(shed, name, plan, 300);
    say(shed, name, ask, 0);
}

fn hear(shed: &Shared, name: &str, prompt: &str, cwd: &Path, sent: &Value) {
    if let Some(id) = sent.get("id").filter(|id| id.is_string()) {
        let outcome = if busy(|b| b.contains(name)) {
            "joined"
        } else {
            "new_turn"
        };
        let steer = json!({"event": "steer", "prompt": prompt, "id": id, "outcome": outcome});
        say(shed, name, steer, 0);
    }
    begin(shed, name, prompt, cwd);
}

fn finish(shed: &Shared, name: &str, option: &str, cwd: &Path) {
    say(shed, name, json!({"event": "approved", "option": option}), 200);
    if option == "no" {
        let text = "Then I'll leave it as it is.";
        say(shed, name, json!({"event": "text", "text": text}), 100);
        return end(shed, name, text, "end_turn");
    }
    let file = cwd.join("src/main.rs");
    let (before, after) = (
        "    println!(\"Hello\");",
        "    println!(\"Hello, shed\");\n    println!(\"Goodbye\");",
    );
    if let Ok(text) = std::fs::read_to_string(&file) {
        std::fs::write(&file, text.replace(before, after)).ok();
    }
    let top = call("a1");
    let helper = json!({"event": "tool_call", "id": top, "title": "Check the wording", "kind": "think",
        "status": "completed"});
    let inner = json!({"event": "tool_call", "id": call("a2"), "title": "Read README.md", "kind": "read", "status": "completed",
        "parent_call": top, "locations": [cwd.join("README.md")]});
    say(shed, name, helper, 100);
    say(shed, name, inner, 100);
    let edit = json!({"event": "tool_call", "id": call("e1"), "title": "Edit src/main.rs", "kind": "edit",
        "status": "completed", "locations": [file],
        "raw_input": {"file_path": file, "old_string": before, "new_string": after}});
    say(shed, name, edit, 300);
    for piece in REPLY.split_inclusive(' ') {
        say(shed, name, json!({"event": "text", "text": piece}), 25);
    }
    end(shed, name, REPLY, "end_turn");
}

fn quiet(shed: &Server) {
    shed.answer(Method::ToolsCheck, json!({"servers": [], "missing": []}));
    for method in [Method::AccountLs, Method::Doctor, Method::SecretLs, Method::MachineLs] {
        shed.answer(method, json!([]));
    }
    for method in [Method::Mode, Method::Model, Method::Resize] {
        shed.answer(method, json!({}));
    }
    shed.answer(Method::Set, json!("live"));
    let today = jiff::Zoned::now().date().to_string();
    shed.answer(
        Method::AccountUsage,
        json!([{"day": today, "provider": "claude", "account": "default", "agent": "claude-acp",
        "tokens": {"input": 1200, "cache_read": 0, "cache_write": 0, "output": 800}, "cost": {"amount": 0.5, "currency": "USD"}}]),
    );
    shed.handle(Method::Upload, |_, p| {
        let sent = p.get("data").and_then(Value::as_array).map_or(0, Vec::len);
        let before = p.get("offset").and_then(Value::as_u64).unwrap_or_default();
        Ok(json!({"handle": "0-file", "size": before + u64::try_from(sent).unwrap_or_default()}))
    });
    shed.handle(Method::State, |w, p| {
        let name = p.get("name").and_then(Value::as_str).unwrap_or_default();
        Ok(json!(w.terminal(name)?.clone()))
    });
}

fn agents(shed: &Server, full: bool) {
    let mut agents = vec![json!({"id": "claude-acp", "name": "Claude Agent", "source": "built-in",
        "provider": {"id": "claude-acp", "agent": "claude", "efforts": ["low", "medium", "high"]},
        "installed": {"id": "claude-acp", "version": "1.0.0", "distribution": "binary", "cmd": ["claude"], "name": "Claude Agent"}})];
    if full {
        agents.push(json!({"id": "codex-acp", "name": "Codex", "source": "built-in", "provider": null,
            "installed": {"id": "codex-acp", "version": "1.0.0", "distribution": "binary", "cmd": ["codex"], "name": "Codex"}}));
    }
    shed.answer(Method::Agents, json!(agents));
}

fn script(shed: &Server, full: bool) {
    agents(shed, full);
    shed.answer(
        Method::ModelsLs,
        json!([{"agent": "claude-acp", "account": "default", "seen": 0,
        "models": [["haiku", "Haiku"], ["opus", "Opus"]]}]),
    );
    shed.answer(Method::SessionsLs, json!([]));
    quiet(shed);
    shed.handle(Method::Run, |w, p| {
        let params: RunParams = serde_json::from_value(p).unwrap_or_default();
        let (agent, policy) = (params.acp.is_some(), params.policy);
        studio::learn(&params);
        let name = w.run(params)?.name;
        if agent {
            w.write(&name, "ACP session ready\n");
            let session = json!({"id": "s1", "models": [["haiku", "Haiku"], ["opus", "Opus"]], "mode": "default", "policy": policy,
                "capabilities": {"steer": true},
                "modes": [["default", "Manual", ""], ["plan", "Plan", ""]],
                "commands": [["review", "Review the changes", ""], ["compact", "Shorten the conversation", ""]]});
            let known = serde_json::from_value(session.clone());
            w.terminal(&name)?.session = Some(known.map_err(|e| RpcError::new(ErrorCode::SpawnFailed, e.to_string()))?);
            let mut event = session;
            if let Some(map) = event.as_object_mut() {
                map.insert("event".into(), json!("session"));
            }
            if let Ok(kind) = serde_json::from_value(event) {
                w.emit(&name, kind);
            }
        } else {
            w.write(&name, "demo % ");
        }
        Ok(json!(w.terminal(&name)?.clone()))
    });
    let shared = shed.shared();
    shed.handle(Method::Send, move |w, p| {
        let text = |key: &str| p.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
        let (name, sent) = (text("name"), text("text"));
        let cwd = w.terminal(&name)?.cwd.clone();
        let Some(framed) = sent.strip_prefix('\u{1e}') else {
            w.write(&name, &sent);
            return Ok(json!({}));
        };
        let shared = shared.clone();
        match serde_json::from_str(framed) {
            Ok(Input::Prompt(prompt)) => drop(std::thread::spawn(move || hear(&shared, &name, &prompt, &cwd, &p))),
            Ok(Input::Approve { option, .. }) => {
                drop(std::thread::spawn(move || finish(&shared, &name, &option, &cwd)));
            }
            Ok(Input::Cancel) => drop(std::thread::spawn(move || end(&shared, &name, "", "cancelled"))),
            _ => {}
        }
        Ok(json!({}))
    });
    shed.handle(Method::Keys, |w, p| {
        let name = p.get("name").and_then(Value::as_str).unwrap_or_default();
        w.write(name, "\ndemo % ");
        Ok(json!({}))
    });
}

fn repository(dir: &Path, name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let repo = dir.join(name);
    std::fs::create_dir_all(repo.join("src"))?;
    std::fs::write(repo.join("README.md"), "# Hello\n")?;
    std::fs::write(repo.join("src/main.rs"), "fn main() {\n    println!(\"Hello\");\n}\n")?;
    let setup = format!(
        "git init -qb main && git config user.name demo && git config user.email demo@localhost && git add . && \
         git commit -qm start && git init -q --bare ../github.com/{name}.git && \
         git remote add origin \"$PWD/../github.com/{name}.git\" && git push -qu origin main"
    );
    let made = Shell::new("sh").args(["-c", &setup]).current_dir(&repo).status()?;
    if !made.success() {
        return Err("git could not make the demo repository".into());
    }
    Ok(repo)
}

struct Computer {
    shed: Server,
    hub: Arc<Hub>,
    port: u16,
}

async fn computer(at: &Path, name: Option<&str>, wanted: u16, full: bool) -> Result<Computer, Box<dyn Error>> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", wanted)).await?;
    let port = listener.local_addr()?.port();
    let gh = at.join("gh");
    std::fs::write(&gh, GH)?;
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755))?;
    let shed = Server::start()?;
    script(&shed, full);
    let hub = Hub::open(Config {
        name: name.map(str::to_owned),
        home: at.join("home"),
        data: at.join("data"),
        shed: shed.socket().to_owned(),
        gh,
        op: "op".into(),
        ssh: "ssh".into(),
        browser: None,
        bench: std::env::var_os("DEMO_BENCH").map(Into::into),
        port: Some(port),
        relay: None,
    })?;
    Arc::clone(&hub).follow();
    Arc::clone(&hub).keep();
    let app = router(Arc::clone(&hub));
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok(Computer { shed, hub, port })
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let full = std::env::args().nth(2).is_some_and(|word| word == "full");
    let warns = std::env::args().nth(3).is_some_and(|word| word == "warn");
    let port: u16 = std::env::args().nth(1).map_or(Ok(7797), |p| p.parse())?;
    let dir = tempfile::tempdir()?;
    let repo = repository(dir.path(), "hello")?;
    let own = computer(dir.path(), full.then_some("Mini"), port, full).await?;
    let hub = &own.hub;
    let path = repo.display().to_string();
    hub.call(ProjectCall::Add { path }, "local")?;
    let Reply::Code { code, .. } = hub.call(DeviceCall::PairingCode, "local")? else {
        return Err("no pairing code".into());
    };
    let mut others = Vec::new();
    if full {
        let at = dir.path().join("studio");
        std::fs::create_dir(&at)?;
        let studio = computer(&at, Some("Studio"), 0, true).await?;
        let (here, there) = (Arc::clone(hub), (Arc::clone(&studio.hub), studio.port));
        let at = dir.path().to_owned();
        let filled = tokio::task::spawn_blocking(move || {
            let done = scenes::fill(&here, &at).and_then(|()| studio::fill(&here, &there.0, there.1, &at));
            let done = done.and_then(|()| studio::own(&there.0));
            if done.is_ok() && warns {
                studio::fills_up(&here, &there.0);
            }
            done.map_err(|e| e.to_string())
        });
        filled.await??;
        others.push(studio);
    } else {
        let hub = Arc::clone(hub);
        tokio::task::spawn_blocking(move || {
            if let Err(trouble) = scenes::pages(&hub, 45) {
                println!("no long thread: {trouble}");
            }
        });
    }
    println!(
        "address http://127.0.0.1:{port}\ncode {code}\ndata {}",
        dir.path().join("data").display()
    );
    tokio::signal::ctrl_c().await?;
    drop((own.shed, others));
    Ok(())
}
