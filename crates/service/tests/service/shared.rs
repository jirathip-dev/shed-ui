use std::path::Path;

use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::call::StartThread;
use shed_ui_core::shared::Shared;
use shed_ui_core::{FilesCall, Project, ProjectCall, Reply, Status, TerminalCall, Thread, ThreadCall};

use crate::rig::{Rig, plain, rig, texts, until};

fn write(project: &Project, file: &serde_json::Value) {
    std::fs::write(Path::new(&project.path).join("shed-ui.json"), file.to_string()).unwrap();
}

fn now(rig: &Rig) -> Project {
    rig.hub.snapshot().projects.remove(0)
}

pub fn trust(rig: &Rig) {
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
    let there = home.join("there");
    std::fs::create_dir_all(&there).unwrap();
    std::fs::write(there.join("mine.txt"), "unsaved").unwrap();
    let taken = Thread {
        cwd: there.display().to_string(),
        ..thread
    };
    let refused = rig.hub.give_worktree(&taken, &now(&rig), None, None).unwrap_err().0;
    assert!(refused.contains("something at"), "{refused}");
    assert_eq!(std::fs::read_to_string(there.join("mine.txt")).unwrap(), "unsaved");
}

#[test]
fn what_a_failed_command_left_behind_stays_and_is_never_worked_in() {
    let rig = rig();
    let project = rig.project(true);
    let create = "mkdir -p \"$SHED_UI_WORKTREE\" && echo mine > \"$SHED_UI_WORKTREE/mine.txt\" && exit 1";
    write(&project, &json!({"layout": {"create": create}}));
    trust(&rig);
    let thread = rig.start(&project, true);
    let failed = |why: &str| {
        until(why, || {
            let now = rig.detail(&thread.id).thread;
            (now.status == Status::Failed && now.error?.contains(why)).then_some(())
        });
    };
    failed("so it stays at");
    rig.call(ThreadCall::Send {
        thread: thread.id.clone(),
        text: "Go on".into(),
        files: Vec::new(),
        now: false,
    });
    failed("was not made");
    let save = FilesCall::Save {
        thread: thread.id.clone(),
        path: "mine.txt".into(),
        was: "mine\n".into(),
        text: "theirs\n".into(),
    };
    let no = rig.session.call(save).unwrap_err().to_string();
    assert!(no.contains("was not made"), "{no}");
    let beside = StartThread {
        project: thread.project.clone(),
        text: "Look here too".into(),
        agent: "claude-acp".into(),
        beside: Some(thread.id.clone()),
        ..StartThread::default()
    };
    let no = rig.session.call(ThreadCall::Start(beside)).unwrap_err().to_string();
    assert!(no.contains("is not there"), "{no}");
    assert_eq!(rig.hub.snapshot().threads.len(), 1);
    let left = std::fs::read_to_string(Path::new(&thread.cwd).join("mine.txt"));
    assert_eq!((left.unwrap().as_str(), rig.prompts().len()), ("mine\n", 0));
}

fn moves_on(stage: &serde_json::Value, why: &str, elsewhere: bool) {
    let rig = rig();
    write(&rig.project(true), stage);
    trust(&rig);
    let thread = rig.start(&now(&rig), true);
    until("the failure", || {
        let now = rig.detail(&thread.id).thread;
        (now.status == Status::Failed && now.error?.contains(why)).then_some(())
    });
    let other = rig.dir.path().join("other");
    std::fs::create_dir(&other).unwrap();
    let path = other.display().to_string();
    let Reply::Project { project } = rig.call(ProjectCall::Add { path }) else {
        panic!()
    };
    let setup = [("id", project.id.as_str()), ("setup", "echo x >> wrong.txt")];
    rig.act("project.setup", &setup).unwrap();
    let moved = rig.call(ThreadCall::Relocate {
        thread: thread.id.clone(),
        project: elsewhere.then(|| project.id.clone()),
    });
    let Reply::Thread { thread: moved } = moved else {
        panic!()
    };
    assert_ne!(moved.cwd, thread.cwd);
    assert_eq!(rig.detail(&thread.id).queued, ["Fix the login page"]);
    let thread_id = thread.id.clone();
    rig.call(ThreadCall::Resume { thread: thread_id });
    let sent = until("the prompt", || {
        let now = rig.hub.world().thread(&thread.id).unwrap().clone();
        assert_ne!(now.status, Status::Failed, "{:?}", now.error);
        rig.prompts().first().cloned()
    });
    rig.finish(&thread.id, &plain(&sent), "Done");
    let seen = rig.shed.seen();
    let runs: Vec<_> = seen.iter().filter(|(m, _)| *m == Method::Run).collect();
    assert_eq!((runs.len(), rig.prompts().len()), (1, 1));
    assert_eq!(runs[0].1["cwd"], moved.cwd.as_str());
    assert!(!Path::new(&moved.cwd).join("wrong.txt").exists());
}

#[test]
fn a_thread_whose_worktree_failed_goes_on_in_another_place() {
    let unmade = json!({"layout": {"create": "exit 1"}});
    let unready = json!({"setup": "exit 1"});
    for elsewhere in [true, false] {
        moves_on(&unmade, "", elsewhere);
        moves_on(&unready, "preparation failed", elsewhere);
    }
}

#[test]
fn a_thread_goes_on_after_its_worktree_could_not_be_removed_and_its_branch_changed() {
    let rig = rig();
    let project = rig.project(true);
    let create = "git worktree add -q -b \"$SHED_UI_BRANCH\" \"$SHED_UI_WORKTREE\"";
    write(
        &project,
        &json!({"layout": {"create": create, "remove": "echo no >&2; exit 1"}}),
    );
    trust(&rig);
    let thread = rig.start(&project, true);
    let id = thread.id.clone();
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.finish(&id, "Fix the login page", "Done");
    let removed = rig.session.call(ThreadCall::Delete {
        thread: id.clone(),
        remove_worktree: true,
    });
    assert!(removed.is_err());
    crate::leaving::sh(Path::new(&thread.cwd), "git checkout -q -b other");
    rig.call(ThreadCall::Open { thread: id.clone() });
    let branch = rig.hub.world().thread(&id).unwrap().branch.clone();
    assert_eq!(branch.as_deref(), Some("other"));
    crate::back::goes_on(&rig, &id);
}
