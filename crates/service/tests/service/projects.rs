use crate::rig::{rig, until};
use shed_client::proto::Method;
use shed_ui_core::{FilesCall, Status, TerminalCall};
use std::path::Path;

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
