use crate::rig::{rig, until};
use shed_client::proto::Method;
use shed_ui_core::{Block, FilesCall, ProjectCall, Reply, Status, TerminalCall};
use std::path::Path;

#[test]
fn a_file_of_a_project_is_saved_before_it_has_a_thread() {
    let rig = rig();
    let project = rig.project(true);
    rig.call(FilesCall::Save {
        thread: project.id,
        path: "a.txt".into(),
        was: "one\n".into(),
        text: "two\n".into(),
    });
    let saved = std::fs::read_to_string(Path::new(&project.path).join("a.txt"));
    assert_eq!(saved.unwrap(), "two\n");
}

#[test]
fn a_project_prepares_its_worktrees_offers_scripts_and_a_file_is_only_saved_over_what_was_read() {
    let rig = rig();
    let project = rig.project(true);
    let id = project.id.as_str();
    rig.act("project.setup", &[("id", id), ("setup", "echo ready > made.txt")])
        .unwrap();
    rig.act(
        "project.script",
        &[("id", id), ("name", "Test"), ("command", "make test")],
    )
    .unwrap();
    let thread = rig.start(&project, true);
    until("the prompt", || rig.prompts().first().cloned());
    assert_eq!(
        std::fs::read_to_string(Path::new(&thread.cwd).join("made.txt")).unwrap(),
        "ready\n"
    );
    rig.call(TerminalCall::Run {
        thread: thread.id.clone(),
        name: "Test".into(),
    });
    assert!(rig.prompts().iter().any(|p| p == "make test"));
    let save = |was: &str| FilesCall::Save {
        thread: thread.id.clone(),
        path: "a.txt".into(),
        was: was.into(),
        text: "two\n".into(),
    };
    assert!(rig.session.call(save("old\n")).is_err());
    rig.call(save("one\n"));
    assert_eq!(
        std::fs::read_to_string(Path::new(&thread.cwd).join("a.txt")).unwrap(),
        "two\n"
    );
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let raw = |path: &str| runtime.block_on(rig.session.file(&thread.id, path));
    assert_eq!(raw("a.txt").unwrap(), b"two\n");
    assert!(raw("../../../etc/hosts").is_err() && raw("/etc/hosts").is_err());
    rig.act("project.setup", &[("id", id), ("setup", "echo no luck; exit 3")])
        .unwrap();
    let failed = rig.start(&project, true).id;
    let why = until("failed", || {
        rig.detail(&failed)
            .thread
            .error
            .filter(|_| rig.detail(&failed).thread.status == Status::Failed)
    });
    assert!(why.contains("no luck"), "{why}");
}

#[test]
fn a_file_elsewhere_is_read_once_a_message_names_it_and_never_saved() {
    let rig = rig();
    let thread = rig.start(&rig.project(false), false).id;
    let other = tempfile::tempdir().unwrap();
    let path = |name: &str| other.path().join(name).display().to_string();
    let (named, unnamed) = (path("named.txt"), path("unnamed.txt"));
    std::fs::write(&named, "found").unwrap();
    std::fs::write(&unnamed, "hidden").unwrap();
    let read = |path: &str| {
        rig.session.call(FilesCall::Read {
            thread: thread.clone(),
            path: path.into(),
        })
    };
    assert!(read(&named).is_err());
    let prompt = until("the prompt", || rig.prompts().first().cloned());
    rig.finish(&thread, &prompt, &format!("I wrote {named} for you"));
    assert_eq!(read(&named).unwrap(), Reply::Text { text: "found".into() });
    let raw = |path: &str| rig.runtime.block_on(rig.session.file(&thread, path));
    assert_eq!(raw(&named).unwrap(), b"found");
    assert!(read(&unnamed).is_err() && raw(&unnamed).is_err());
    let save = FilesCall::Save {
        thread: thread.clone(),
        path: named.clone(),
        was: "found".into(),
        text: "changed".into(),
    };
    assert!(rig.session.call(save).is_err());
    assert_eq!(std::fs::read_to_string(&named).unwrap(), "found");
}

#[test]
fn a_projects_values_reach_its_agents_and_are_never_shown() {
    let rig = rig();
    let project = rig.project(false);
    let set = |name: &str| rig.act("project.set", &[("id", &project.id), ("name", name), ("value", "hush")]);
    assert!(set("1 BAD").is_err());
    set("API_KEY").unwrap();
    let page = rig.page(&format!("project/{}", project.id));
    let shown = serde_json::to_string(&page).unwrap();
    assert!(shown.contains("API_KEY") && !shown.contains("hush"));
    rig.start(&project, false);
    until("the prompt", || rig.prompts().first().cloned());
    let asked = rig.shed.seen().into_iter().find(|(m, _)| *m == Method::Run).unwrap().1;
    assert_eq!(asked["env"]["API_KEY"], "hush");
}

#[test]
fn projects_are_pinned_moved_and_archived_on_their_page() {
    let rig = rig();
    for name in ["one", "two", "three"] {
        let path = rig.dir.path().join(name);
        std::fs::create_dir_all(&path).unwrap();
        rig.call(ProjectCall::Add {
            path: path.display().to_string(),
        });
    }
    let press = |project: &str, button: &str| {
        let page = rig.page("projects");
        let mut rows = page.blocks.iter().filter_map(|b| match b {
            Block::Row(row) if row.title == project => Some(row),
            _ => None,
        });
        let action = rows.next().unwrap().actions.iter().find(|a| a.name == button);
        let action = action.unwrap_or_else(|| panic!("{project} has no {button}"));
        let args: Vec<_> = action.args.iter().map(|a| (a.key.as_str(), a.value.as_str())).collect();
        rig.act(&action.act, &args).unwrap();
    };
    let order = || {
        let shown = rig.hub.snapshot();
        shown.choices().map(|p| p.name.clone()).collect::<Vec<_>>()
    };
    for (project, button, want) in [
        ("three", "Pin", vec!["three", "one", "two"]),
        ("one", "Move down", vec!["three", "two", "one"]),
        ("one", "Pin", vec!["three", "one", "two"]),
        ("one", "Move up", vec!["one", "three", "two"]),
        ("three", "Archive", vec!["one", "two"]),
        ("three", "Bring back", vec!["one", "three", "two"]),
        ("one", "Unpin", vec!["three", "one", "two"]),
    ] {
        press(project, button);
        assert_eq!(order(), want, "{button} {project}");
    }
    let client = || rig.session.store().snapshot.choices().map(|p| p.name.clone()).collect();
    until("the app", || {
        let names: Vec<String> = client();
        (names == ["three", "one", "two"]).then_some(())
    });
}
