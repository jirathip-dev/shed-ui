use std::path::{Path, PathBuf};

use crate::rig::{Rig, rig, rows, texts, until};
use serde_json::{Value, json};
use shed_ui_core::{Body, Thread, ThreadCall};

fn keep(rig: &Rig, file: &str, lines: &[Value]) -> PathBuf {
    let at = rig.dir.path().join("home").join(file);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    std::fs::write(&at, format!("not json\n{}\n", lines.join("\n"))).unwrap();
    at
}

fn claude(rig: &Rig, id: &str, cwd: &Path, talk: &[(&str, &str)]) -> PathBuf {
    let line = |(n, (role, text)): (usize, &(&str, &str))| {
        json!({"type": role, "sessionId": id, "cwd": cwd, "timestamp": format!("2026-01-02T03:04:{n:02}Z"),
            "message": {"role": role, "content": text}})
    };
    let lines: Vec<Value> = talk.iter().enumerate().map(line).collect();
    keep(rig, &format!(".claude/projects/any/{id}.jsonl"), &lines)
}

fn codex(rig: &Rig, id: &str, cwd: &Path) {
    let said = |role: &str, kind: &str, text: &str| {
        json!({"type": "response_item", "payload": {"type": "message", "role": role,
            "content": [{"type": kind, "text": text}]}})
    };
    let lines = [
        json!({"type": "session_meta", "payload": {"id": id, "cwd": cwd, "source": "cli"}}),
        said("user", "input_text", "<environment_context>x</environment_context>"),
        said("user", "input_text", "Add a cart"),
        said("assistant", "output_text", "Added"),
    ];
    keep(rig, &format!(".codex/sessions/2026/01/02/{id}.jsonl"), &lines);
}

fn threads(rig: &Rig) -> Vec<Thread> {
    rig.hub.snapshot().threads
}

const TALK: [(&str, &str); 2] = [("user", "Fix the login page"), ("assistant", "Fixed")];

#[test]
fn conversations_from_elsewhere_become_threads_once() {
    let rig = rig();
    let project = rig.project(true);
    let repo = Path::new(&project.path);
    claude(&rig, "one", repo, &TALK);
    claude(&rig, "gone", &repo.join("gone"), &TALK);
    claude(&rig, "mute", repo, &TALK[..1]);
    codex(&rig, "two", repo);
    let page = rig.page("projects/earlier");
    assert_eq!(rows(&page).len(), 1);
    assert!(rows(&page)[0].side.starts_with("4 conversations"), "{page:?}");
    let told = rig.act("project.takeover", &[]).unwrap().text.unwrap();
    assert!(told.starts_with("Took over 3 conversations"), "{told}");
    let all = threads(&rig);
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|t| t.settled && t.project.as_ref() == Some(&project.id)));
    assert!(all.iter().all(|t| Path::new(&t.cwd).is_dir()));
    assert_eq!(rows(&rig.page("projects/earlier")).len(), 0);
    assert!(rig.act("project.takeover", &[]).is_err());
}

#[test]
fn a_taken_thread_goes_on_with_what_was_said() {
    let rig = rig();
    let project = rig.project(true);
    codex(&rig, "two", Path::new(&project.path));
    claude(&rig, "one", Path::new(&project.path), &TALK);
    rig.act("project.takeover", &[]).unwrap();
    let thread = threads(&rig).into_iter().find(|t| t.agent == "claude-acp").unwrap();
    assert_eq!(
        (thread.title.as_str(), thread.created),
        ("Fix the login page", 1_767_323_040)
    );
    let id = thread.id.clone();
    rig.call(ThreadCall::Open { thread: id.clone() });
    assert_eq!(texts(&rig.detail(&id)), ["Fix the login page", "Fixed"]);
    let last = rig.detail(&id).items.into_iter().next_back().unwrap().body;
    assert!(matches!(last, Body::TurnEnd { secs: 1, .. }), "{last:?}");
    rig.call(ThreadCall::Send {
        thread: id,
        text: "And the logout".into(),
        files: Vec::new(),
        now: false,
    });
    let sent = until("the prompt", || rig.prompts().pop());
    assert!(
        sent.contains("Me: Fix the login page") && sent.contains("And the logout"),
        "{sent}"
    );
}

#[test]
fn only_real_folders_are_offered() {
    let rig = rig();
    let home = rig.dir.path().join("home");
    let (notes, downloads) = (home.join("notes"), home.join("Downloads"));
    for folder in [&notes, &downloads] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let places = [
        &home,
        &downloads,
        &std::env::temp_dir(),
        &rig.hub.scratch().join("a"),
        &notes,
    ];
    for (n, cwd) in places.into_iter().enumerate() {
        claude(&rig, &format!("s{n}"), cwd, &TALK);
    }
    let old = claude(&rig, "old", &notes, &TALK);
    let long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_hours(24);
    std::fs::File::options()
        .write(true)
        .open(old)
        .and_then(|f| f.set_modified(long_ago))
        .unwrap();
    let page = rig.page("projects/earlier");
    assert_eq!(rows(&page).len(), 1, "{page:?}");
    assert_eq!(rows(&page)[0].title, "notes");
    assert!(page.actions.is_empty() && rig.act("project.takeover", &[]).is_err());
    let path = notes.canonicalize().unwrap().display().to_string();
    rig.act("project.takeover", &[("path", &path)]).unwrap();
    let thread = threads(&rig).pop().unwrap();
    assert_eq!(rig.hub.snapshot().projects[0].id, thread.project.unwrap());
}
