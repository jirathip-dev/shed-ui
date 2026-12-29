use std::path::{Path, PathBuf};
use std::process::Command as Shell;

use crate::rig::{Rig, plain, rig, until};
use shed_ui_core::place::within;
use shed_ui_core::{Body, Git, GitCall, Project, ProjectCall, Reply, Thread, ThreadCall};

pub fn repo(at: &Path) {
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
    until("the prompt", || rig.told(&thread.id).pop());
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
    let paths = || {
        let Reply::Text { text } = rig.call(GitCall::TurnDiff { thread: id(), item }) else {
            panic!("no diff")
        };
        let files = shed_ui_core::diff::parse(&text).into_iter();
        files.map(|f| f.path).collect::<Vec<_>>()
    };
    assert_eq!(paths(), ["api/a.txt", "apps/web/a.txt"]);
    for name in ["api", "apps/web"] {
        let at = at.join(name);
        std::fs::write(at.join("a.txt"), "one\n").unwrap();
        std::fs::rename(at.join("a.txt"), at.join("b.txt")).unwrap();
    }
    assert_eq!(paths(), ["api/b.txt", "apps/web/b.txt"]);
    rig.call(GitCall::Rewind {
        thread: id(),
        item,
        forget: false,
    });
    for name in ["api", "apps/web"] {
        assert_eq!(std::fs::read_to_string(at.join(name).join("a.txt")).unwrap(), "one\n");
    }
}

fn asks(rig: &Rig, id: &str) -> Vec<u64> {
    let said = |i: &&shed_ui_core::Item| matches!(i.body, Body::User { .. });
    rig.detail(id).items.iter().filter(said).map(|i| i.id).collect()
}

fn again(rig: &Rig, id: &str, text: &str) {
    rig.call(ThreadCall::Send {
        thread: id.to_owned(),
        text: text.into(),
        files: Vec::new(),
        now: false,
    });
    until("the next prompt", || {
        rig.prompts().into_iter().find(|p| p.contains(text))
    });
    rig.finish(id, text, "done");
}

#[test]
fn a_repository_that_came_later_stays_as_it_is_when_the_others_go_back() {
    let rig = rig();
    let (project, at) = shop(&rig);
    let id = rig.start(&project, false).id;
    until("the prompt", || rig.prompts().first().cloned());
    rig.finish(&id, "Fix the login page", "done");
    repo(&at.join("new"));
    let write = |text: &str| {
        for name in ["api", "apps/web", "new"] {
            std::fs::write(at.join(name).join("a.txt"), text).unwrap();
        }
    };
    let read = |name: &str| std::fs::read_to_string(at.join(name).join("a.txt")).unwrap();
    write("two\n");
    again(&rig, &id, "Now the menu");
    write("three\n");
    let item = asks(&rig, &id)[0];
    let thread = || id.clone();
    rig.call(GitCall::Rewind {
        thread: thread(),
        item,
        forget: true,
    });
    assert_eq!(
        (read("api"), read("apps/web"), read("new")),
        ("one\n".into(), "one\n".into(), "three\n".into())
    );
    let said = crate::rig::texts(&rig.detail(&id));
    assert_eq!(
        said,
        ["new: left as it is, since no copy of its files from then was kept"]
    );
}

#[test]
fn nothing_goes_back_when_one_repository_cannot() {
    let rig = rig();
    let (project, at) = shop(&rig);
    let id = rig.start(&project, false).id;
    until("the prompt", || rig.prompts().first().cloned());
    rig.finish(&id, "Fix the login page", "done");
    std::fs::write(at.join("api/a.txt"), "two\n").unwrap();
    again(&rig, &id, "Now the menu");
    std::fs::write(at.join("api/a.txt"), "three\n").unwrap();
    let item = asks(&rig, &id)[1];
    let sh = |script: &str| {
        let done = Shell::new("sh")
            .args(["-c", script])
            .current_dir(at.join("apps/web"))
            .status();
        assert!(done.unwrap().success());
    };
    let back = || {
        let call = GitCall::Rewind {
            thread: id.clone(),
            item,
            forget: true,
        };
        rig.session.call(call).unwrap_err().to_string()
    };
    let same = || {
        assert_eq!(std::fs::read_to_string(at.join("api/a.txt")).unwrap(), "three\n");
        assert_eq!(asks(&rig, &id).len(), 2);
    };
    let copy = format!("refs/shed-ui/{id}/{item}");
    sh(&format!("git update-ref {copy} $(git hash-object -w a.txt)"));
    assert_ne!(back(), "");
    same();
    sh(&format!("git update-ref -d {copy}"));
    let no = back();
    assert!(
        no.contains("apps/web has no copy of its files for that message"),
        "{no}"
    );
    same();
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

#[test]
fn nothing_goes_back_while_a_repository_of_the_project_cannot_be_reached() {
    let rig = rig();
    let project = rig.project(true);
    let other = rig.dir.path().canonicalize().unwrap().join("other");
    repo(&other);
    let folder = [("id", project.id.as_str()), ("path", other.to_str().unwrap())];
    rig.act("project.folder", &folder).unwrap();
    let id = rig.start(&project, false).id;
    let sent = until("the prompt", || rig.prompts().first().cloned());
    rig.finish(&id, &plain(&sent), "done");
    let files = [Path::new(&project.path).join("a.txt"), other.join("a.txt")];
    for file in &files {
        std::fs::write(file, "two\n").unwrap();
    }
    let read = || files.clone().map(|f| std::fs::read_to_string(f).unwrap());
    let back = || {
        rig.session.call(GitCall::Rewind {
            thread: id.clone(),
            item: asks(&rig, &id)[0],
            forget: true,
        })
    };
    let away = other.with_file_name("away");
    std::fs::rename(&other, &away).unwrap();
    let no = back().unwrap_err().to_string();
    assert!(no.contains("cannot be reached"), "{no}");
    std::fs::create_dir(&other).unwrap();
    let no = back().unwrap_err().to_string();
    assert!(
        no.contains("cannot be reached"),
        "an empty folder where a disk was: {no}"
    );
    std::fs::remove_dir(&other).unwrap();
    std::fs::rename(&away, &other).unwrap();
    assert_eq!((read(), asks(&rig, &id).len()), (["two\n", "two\n"].map(Into::into), 1));
    back().unwrap();
    assert_eq!(read(), ["one\n", "one\n"]);
}

#[test]
fn a_second_pull_request_of_a_thread_is_followed_too() {
    let rig = rig();
    let (project, at) = shop(&rig);
    for name in ["api", "apps/web"] {
        let share = "git init -q --bare \"$1\" && git remote add origin https://github.com/o/r.git \
                     && git config \"url.$1.pushInsteadOf\" https://github.com/o/r.git";
        let bare = rig.dir.path().join(format!("{}.git", name.replace('/', "-")));
        let made = Shell::new("sh")
            .args(["-c", share, "sh"])
            .arg(bare)
            .current_dir(at.join(name))
            .status();
        assert!(made.unwrap().success());
    }
    rig.gh("[ \"$1 $2\" = 'pr create' ] && echo \"https://github.com/o/$(basename \"$PWD\")/pull/1\"");
    let id = started(&rig, &project).id;
    for name in ["api", "apps/web"] {
        rig.call(GitCall::PullRequest {
            thread: within(&id, Some(name)),
            title: "Fix login".into(),
            body: String::new(),
        });
    }
    let thread = rig.hub.world().thread(&id).unwrap().clone();
    assert_eq!(thread.pull_request.as_deref(), Some("https://github.com/o/api/pull/1"));
    let linked: Vec<(&str, bool)> = thread.linked.iter().map(|l| (l.link.as_str(), l.open())).collect();
    assert_eq!(linked, [("https://github.com/o/web/pull/1", true)]);
    let place = Some(format!("pull/{}~api/1", project.id));
    assert_eq!(thread.pulls()[0].place, place);
    let worked: Vec<&str> = thread.repos.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(worked, ["web", "api"]);
}

#[test]
fn a_pull_request_in_a_second_repository_leads_to_its_own_page() {
    let rig = rig();
    crate::sites::use_claude(&rig);
    let (project, at) = shop(&rig);
    for (name, repo) in [("api", "api"), ("apps/web", "web")] {
        let share = format!("git remote add origin https://github.com/o/{repo}.git && git branch fix-login");
        let made = Shell::new("sh")
            .args(["-c", &share])
            .current_dir(at.join(name))
            .status();
        assert!(made.unwrap().success());
    }
    let link = "https://github.com/o/web/pull/7";
    let pull = crate::sites::PULL.replace("https://github.com/o/r/pull/7", link);
    rig.gh(&format!(
        "case \"$2\" in view) echo '{pull}';; checkout) git checkout -q fix-login;; esac"
    ));
    let web = within(&project.id, Some("apps/web"));
    let place = Some(format!("pull/{web}/7"));
    let ask = [("project", web.as_str()), ("number", "7"), ("text", "Go")];
    let id = rig.act("pull.thread", &ask).unwrap().thread.unwrap();
    let own = |id: &str| rig.hub.world().thread(id).unwrap().pulls()[0].place.clone();
    assert_eq!(own(&id), place);
    let other = started(&rig, &project).id;
    let agent = crate::own::Agent::of(&rig, &other);
    let given = serde_json::json!({"watch": true, "link": "https://github.com/o/api/pull/3"});
    assert!(agent.call("watch_pull_request", &given).0);
    assert_eq!(own(&other), Some(format!("pull/{}~api/3", project.id)));
}
