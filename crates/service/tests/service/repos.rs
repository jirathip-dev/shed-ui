use std::path::{Path, PathBuf};
use std::process::Command as Shell;

use crate::rig::{Rig, rig, until};
use shed_ui_core::place::within;
use shed_ui_core::{Body, Git, GitCall, Project, ProjectCall, Reply, Thread, ThreadCall};

fn repo(at: &Path) {
    std::fs::create_dir_all(at).unwrap();
    std::fs::write(at.join("a.txt"), "one\n").unwrap();
    let script = "git init -q -b main && git config user.email t@example.com && git config user.name t \
                  && git add a.txt && git commit -qm first";
    let made = Shell::new("sh").args(["-c", script]).current_dir(at).status().unwrap();
    assert!(made.success());
}

fn shop(rig: &Rig) -> (Project, PathBuf) {
    let at = rig.dir.path().canonicalize().unwrap().join("shop");
    repo(&at.join("api"));
    repo(&at.join("apps/web"));
    std::fs::write(at.join("notes.txt"), "shared\n").unwrap();
    let path = at.display().to_string();
    let Reply::Project { project } = rig.call(ProjectCall::Add { path }) else {
        panic!("no project")
    };
    (*project, at)
}

fn started(rig: &Rig, project: &Project) -> Thread {
    let thread = rig.start(project, true);
    until("the prompt", || rig.prompts().first().cloned());
    rig.detail(&thread.id).thread
}

fn git(rig: &Rig, call: GitCall) -> Git {
    match rig.call(call) {
        Reply::Git { git } => git,
        other => panic!("{other:?}"),
    }
}

fn names(git: &Git) -> Vec<(Option<&str>, u32, bool)> {
    git.repos
        .iter()
        .map(|r| (r.name.as_deref(), r.changed, r.missing))
        .collect()
}

#[test]
fn a_worktree_has_every_repository_and_each_is_committed_on_its_own() {
    let rig = rig();
    let (project, at) = shop(&rig);
    let thread = started(&rig, &project);
    let cwd = Path::new(&thread.cwd);
    assert_eq!(std::fs::read_link(cwd.join("notes.txt")).unwrap(), at.join("notes.txt"));
    std::fs::write(cwd.join("apps/web/a.txt"), "two\n").unwrap();
    let web = within(&thread.id, Some("apps/web"));
    let state = git(
        &rig,
        GitCall::Status {
            thread: thread.id.clone(),
        },
    );
    assert_eq!(state.at.as_deref(), Some("apps/web"));
    assert_eq!(names(&state), [(Some("api"), 0, false), (Some("apps/web"), 1, false)]);
    let after = git(
        &rig,
        GitCall::Commit {
            thread: web.clone(),
            message: "Two".into(),
        },
    );
    assert_eq!((after.files.len(), after.branch.as_str()), (0, state.branch.as_str()));
    assert_eq!(std::fs::read_to_string(at.join("apps/web/a.txt")).unwrap(), "one\n");
    rig.finish(&thread.id, "Fix the login page", "done");
    rig.call(ThreadCall::Delete {
        thread: thread.id,
        remove_worktree: true,
    });
    assert!(!cwd.exists());
    assert_eq!(std::fs::read_to_string(at.join("notes.txt")).unwrap(), "shared\n");
}

#[test]
fn a_turn_covers_every_repository_and_goes_back_in_all_of_them() {
    let rig = rig();
    let (project, at) = shop(&rig);
    let thread = rig.start(&project, false);
    until("the prompt", || rig.prompts().first().cloned());
    rig.finish(&thread.id, "Fix the login page", "done");
    for name in ["api", "apps/web"] {
        std::fs::write(at.join(name).join("a.txt"), "two\n").unwrap();
    }
    let said = |body: &Body| matches!(body, Body::User { .. });
    let item = rig.detail(&thread.id).items.iter().find(|i| said(&i.body)).unwrap().id;
    let id = || thread.id.clone();
    let Reply::Text { text } = rig.call(GitCall::TurnDiff { thread: id(), item }) else {
        panic!("no diff")
    };
    let files = shed_ui_core::diff::parse(&text);
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["api/a.txt", "apps/web/a.txt"]);
    rig.call(GitCall::Rewind {
        thread: id(),
        item,
        forget: false,
    });
    for name in ["api", "apps/web"] {
        assert_eq!(std::fs::read_to_string(at.join(name).join("a.txt")).unwrap(), "one\n");
    }
}

#[test]
fn a_repository_from_elsewhere_and_a_nested_one_follow_the_project_into_a_worktree() {
    let rig = rig();
    let dir = rig.dir.path().canonicalize().unwrap();
    let (main, other) = (dir.join("main"), dir.join("other"));
    repo(&main);
    repo(&main.join("nested"));
    repo(&other);
    let path = main.display().to_string();
    let Reply::Project { project } = rig.call(ProjectCall::Add { path }) else {
        panic!("no project")
    };
    rig.act(
        "project.folder",
        &[("id", &project.id), ("path", &other.display().to_string())],
    )
    .unwrap();
    let thread = started(&rig, &project);
    let prompt = rig.prompts().first().cloned().unwrap();
    assert!(prompt.contains("also has these repositories"), "{prompt}");
    let cwd = Path::new(&thread.cwd);
    std::fs::write(cwd.join("b.txt"), "b\n").unwrap();
    std::fs::write(cwd.join("nested/b.txt"), "b\n").unwrap();
    let state = git(
        &rig,
        GitCall::Status {
            thread: thread.id.clone(),
        },
    );
    assert_eq!(state.files.len(), 1);
    assert_eq!(
        names(&state),
        [(None, 1, false), (Some("nested"), 1, false), (Some("other"), 0, false)]
    );
    let after = git(
        &rig,
        GitCall::Commit {
            thread: thread.id.clone(),
            message: "B".into(),
        },
    );
    assert_eq!(after.files.len(), 0);
    let kept = Shell::new("git").args(["ls-files"]).current_dir(cwd).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&kept.stdout), "a.txt\nb.txt\n");
}

#[test]
fn a_new_worktree_has_only_the_files_the_project_wants() {
    let rig = rig();
    let project = rig.project(true);
    let repo = Path::new(&project.path);
    std::fs::write(repo.join("big.bin"), "big").unwrap();
    let made = Shell::new("sh")
        .args(["-c", "git add . && git commit -qm big"])
        .current_dir(repo)
        .status();
    assert!(made.unwrap().success());
    let shared = r#"{"files": {"modules": "skip", "parts": ["/*", "!/big.bin"]}}"#;
    std::fs::write(repo.join("shed-ui.json"), shared).unwrap();
    let page = rig.page(&format!("project/{}", project.id));
    assert!(format!("{page:?}").contains("/*, !/big.bin"), "{page:?}");
    let first = started(&rig, &project);
    assert!(!Path::new(&first.cwd).join("big.bin").exists());
    let own = [("id", project.id.as_str()), ("modules", "all"), ("parts", "")];
    rig.act("project.files", &own).unwrap();
    let second = rig.start(&project, true);
    until("the files", || {
        Path::new(&second.cwd).join("big.bin").exists().then_some(())
    });
}
