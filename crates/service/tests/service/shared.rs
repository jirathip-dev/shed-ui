use std::path::Path;

use serde_json::json;
use shed_ui_core::shared::Shared;
use shed_ui_core::{Project, Status, TerminalCall, Thread, ThreadCall};

use crate::rig::{Rig, rig, texts, until};

fn write(project: &Project, file: &serde_json::Value) {
    std::fs::write(Path::new(&project.path).join("shed-ui.json"), file.to_string()).unwrap();
}

fn now(rig: &Rig) -> Project {
    rig.hub.snapshot().projects.remove(0)
}

fn trust(rig: &Rig) {
    let page = rig.page(&format!("project/{}", now(rig).id));
    let commands = now(rig).shared.as_ref().map(Shared::commands).unwrap();
    assert!(serde_json::to_string(&page).unwrap().contains("Allow these commands"));
    let act = |commands: &str| rig.act("project.trust", &[("id", &now(rig).id), ("commands", commands)]);
    assert!(act("others").is_err());
    act(&commands).unwrap();
}

fn settle(rig: &Rig, thread: &Thread, settled: bool) {
    let thread = thread.id.clone();
    rig.call(ThreadCall::Settle { thread, settled });
    rig.hub.mind_settled();
}

fn asked_first(rig: &Rig, thread: &Thread) {
    until("the start", || rig.prompts().first().cloned());
    rig.finish(&thread.id, "Fix the login page", "Done");
}

#[test]
fn commands_that_come_with_a_repository_run_only_when_they_are_allowed() {
    let rig = rig();
    let project = rig.project(true);
    write(
        &project,
        &json!({"setup": "echo ready > made.txt", "scripts": [{"name": "Dev", "command": "make dev"}]}),
    );
    let first = rig.start(&project, true);
    asked_first(&rig, &first);
    assert!(!Path::new(&first.cwd).join("made.txt").exists());
    let told = |id: &str| {
        texts(&rig.detail(id))
            .iter()
            .any(|t| t.contains("Allow it under Settings"))
    };
    until("the note", || told(&first.id).then_some(()));
    let run = || {
        let (thread, name) = (first.id.clone(), "Dev".to_owned());
        rig.session.call(TerminalCall::Run { thread, name })
    };
    assert!(run().is_err());
    trust(&rig);
    run().unwrap();
    assert!(rig.prompts().iter().any(|p| p == "make dev"));
    let second = rig.start(&project, true);
    until("the preparation", || {
        rig.prompts().get(2)?;
        Path::new(&second.cwd).join("made.txt").exists().then_some(())
    });
}

#[test]
fn a_thread_that_settles_runs_and_stops_the_scripts_that_say_so() {
    let rig = rig();
    let project = rig.project(true);
    let script = |name: &str, command: &str, more: (&str, &str)| {
        let own = [("id", project.id.as_str()), ("name", name), ("command", command), more];
        rig.act("project.script", &own)
    };
    script("Dev", "make dev", ("until_settle", "true")).unwrap();
    script(
        "Clean",
        "echo x >> cleaned.txt; echo oh no; exit 2",
        ("on_settle", "true"),
    )
    .unwrap();
    assert!(script("Bad", "x", ("page", "file:///etc")).is_err());
    let thread = rig.start(&project, true);
    asked_first(&rig, &thread);
    let (id, name) = (thread.id.clone(), "Dev".to_owned());
    rig.call(TerminalCall::Run { thread: id, name });
    rig.call(TerminalCall::Open {
        thread: thread.id.clone(),
    });
    let shells = || rig.hub.world().threads[&thread.id].shells.len();
    assert_eq!(shells(), 2);
    settle(&rig, &thread, true);
    rig.hub.mind_settled();
    assert_eq!(shells(), 1);
    let done = || std::fs::read_to_string(Path::new(&thread.cwd).join("cleaned.txt")).unwrap();
    assert_eq!(done(), "x\n");
    until("the failure", || {
        let said = texts(&rig.detail(&thread.id));
        said.iter()
            .any(|t| t.contains("Clean failed") && t.contains("oh no"))
            .then_some(())
    });
    settle(&rig, &thread, false);
    settle(&rig, &thread, true);
    assert_eq!(done(), "x\nx\n");
}

#[test]
fn a_projects_own_command_makes_and_removes_its_worktrees_elsewhere() {
    let rig = rig();
    let project = rig.project(true);
    let home = rig.dir.path().join("trees");
    let inside = [("path", project.path.as_str())];
    assert!(rig.act("threads.home", &inside).is_err());
    rig.act("threads.home", &[("path", &home.display().to_string())])
        .unwrap();
    let create = "git worktree add -b \"$SHED_UI_BRANCH\" \"$SHED_UI_WORKTREE\" ${SHED_UI_BASE:-HEAD} && \
        echo more > \"$SHED_UI_WORKTREE.log\"";
    let file = |create: &str| json!({"layout": {"create": create, "remove": "rm \"$SHED_UI_WORKTREE.log\""}});
    write(&project, &file(create));
    let failed = |why: &str| {
        let thread = rig.start(&project, true);
        until("a failure", || {
            let now = rig.detail(&thread.id).thread;
            (now.status == Status::Failed && now.error?.contains(why)).then_some(())
        });
        assert!(!Path::new(&thread.cwd).exists());
    };
    failed("Allow it under Settings");
    trust(&rig);
    let thread = rig.start(&project, true);
    asked_first(&rig, &thread);
    let log = format!("{}.log", thread.cwd);
    assert!(Path::new(&thread.cwd).starts_with(home.canonicalize().unwrap()) && Path::new(&log).exists());
    rig.call(ThreadCall::Delete {
        thread: thread.id.clone(),
        remove_worktree: true,
    });
    assert!(!Path::new(&thread.cwd).exists() && !Path::new(&log).exists());
    write(&project, &file("echo hello"));
    trust(&rig);
    failed("It made no worktree");
}
