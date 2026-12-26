use std::path::Path;

use crate::rig::{Rig, allow, plain, rig, texts, until};
use shed_client::proto::Method;
use shed_ui_core::call::{Picked, StartThread};
use shed_ui_core::{ProjectCall, Reply, Status, Thread, ThreadCall};

fn start(project: Option<String>) -> StartThread {
    StartThread {
        project,
        text: "Compare two libraries".into(),
        agent: "claude-acp".into(),
        ..StartThread::default()
    }
}

fn begun(rig: &Rig, start: StartThread) -> Thread {
    let Reply::Thread { thread } = rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    let id = thread.id.clone();
    rig.call(ThreadCall::Open { thread: id });
    *thread
}

fn now(rig: &Rig, id: &str) -> Thread {
    rig.hub.snapshot().threads.into_iter().find(|t| t.id == id).unwrap()
}

fn relocate(rig: &Rig, id: &str, project: Option<&String>) -> Result<Reply, shed_ui_client::Error> {
    rig.session.call(ThreadCall::Relocate {
        thread: id.into(),
        project: project.cloned(),
    })
}

fn runs(rig: &Rig) -> Vec<serde_json::Value> {
    let seen = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Run);
    seen.map(|(_, p)| p).collect()
}

fn told(rig: &Rig, id: &str) -> Vec<String> {
    let name = format!("ui-{id}");
    let seen = rig.shed.seen().into_iter();
    let own = seen.filter(|(m, p)| *m == Method::Send && p["name"] == name.as_str());
    own.map(|(_, p)| plain(p["text"].as_str().unwrap())).collect()
}

#[test]
fn a_thread_without_a_project_has_its_own_folder_which_can_become_one() {
    let rig = rig();
    let thread = begun(&rig, start(None));
    rig.finish(&thread.id, "Compare two libraries", "Done");
    let at = Path::new(&thread.cwd);
    assert!(at.is_dir() && at.starts_with(rig.hub.scratch()), "{}", thread.cwd);
    assert!(thread.cwd.contains("-compare-two-libraries-"));
    assert_eq!((thread.project, thread.branch), (None, None));
    let page = rig.page("scratch");
    assert_eq!(crate::rig::rows(&page).len(), 1);
    let path = thread.cwd.clone();
    let Reply::Project { project } = rig.call(ProjectCall::Add { path }) else {
        panic!()
    };
    assert_eq!(now(&rig, &thread.id).project, Some(project.id));
    assert!(rig.act("storage.scratch", &[("path", &thread.cwd)]).is_err());
    let other = begun(&rig, start(None));
    rig.finish(&other.id, "Compare two libraries", "Done");
    rig.call(ThreadCall::Delete {
        thread: other.id,
        remove_worktree: false,
    });
    assert!(Path::new(&other.cwd).is_dir());
    assert!(rig.act("storage.scratch", &[("path", "/tmp")]).is_err());
    rig.act("storage.scratch", &[("path", &other.cwd)]).unwrap();
    assert!(!Path::new(&other.cwd).exists() && at.is_dir());
}

#[test]
fn a_moved_thread_goes_on_in_its_new_place_and_knows_what_was_said() {
    let rig = rig();
    let project = rig.project(true);
    let thread = begun(&rig, start(None));
    assert!(relocate(&rig, &thread.id, Some(&project.id)).is_err());
    rig.finish(&thread.id, "Compare two libraries", "The second is smaller");
    relocate(&rig, &thread.id, Some(&project.id)).unwrap();
    let moved = now(&rig, &thread.id);
    assert_eq!((&moved.project, &moved.cwd), (&Some(project.id.clone()), &project.path));
    assert_eq!((moved.branch.as_deref(), moved.session), (Some("main"), None));
    rig.call(ThreadCall::Send {
        thread: thread.id.clone(),
        text: "Use it".into(),
        files: Vec::new(),
        now: false,
    });
    let sent = until("the prompt", || {
        rig.prompts().into_iter().find(|p| p.contains("Use it"))
    });
    assert!(sent.contains("The second is smaller"), "{sent}");
    let last = runs(&rig).pop().unwrap();
    assert_eq!(last["cwd"].as_str(), Some(project.path.as_str()));
    assert!(last["resume"].is_null());
    rig.finish(&thread.id, "Use it", "Done");
    relocate(&rig, &thread.id, None).unwrap();
    let alone = now(&rig, &thread.id);
    assert!(alone.project.is_none() && Path::new(&alone.cwd).starts_with(rig.hub.scratch()));
    assert!(
        texts(&rig.detail(&thread.id))
            .iter()
            .any(|t| t.starts_with("Moved to repo"))
    );
}

#[test]
fn a_thread_whose_folder_is_gone_says_so() {
    let rig = rig();
    let thread = begun(&rig, start(None));
    rig.finish(&thread.id, "Compare two libraries", "Done");
    std::fs::remove_dir_all(&thread.cwd).unwrap();
    rig.call(ThreadCall::Send {
        thread: thread.id.clone(),
        text: "Go on".into(),
        files: Vec::new(),
        now: false,
    });
    let why = until("the reason", || {
        let store = rig.session.store();
        let thread = store.thread(&thread.id)?;
        (thread.status == Status::Failed).then(|| thread.error.clone())?
    });
    assert!(why.contains("is gone"), "{why}");
}

#[test]
fn one_prompt_starts_a_worktree_for_each_model() {
    let rig = rig();
    let project = rig.project(true);
    let also = ["m1", "m2"].map(|model| Picked {
        agent: "claude-acp".into(),
        model: Some(model.into()),
    });
    let several = |project| StartThread {
        also: also.to_vec(),
        ..start(project)
    };
    assert!(rig.session.call(ThreadCall::Start(several(None))).is_err());
    rig.call(ThreadCall::Start(several(Some(project.id))));
    let mut threads = rig.hub.snapshot().threads;
    threads.sort_by(|a, b| a.model.cmp(&b.model));
    let models: Vec<Option<&str>> = threads.iter().map(|t| t.model.as_deref()).collect();
    assert_eq!(models, [None, Some("m1"), Some("m2")]);
    let places: std::collections::BTreeSet<&String> = threads.iter().map(|t| &t.cwd).collect();
    assert!(places.len() == 3 && threads.iter().all(|t| t.worktree));
}

#[test]
fn a_repeated_start_with_several_models_makes_only_what_is_missing() {
    let rig = rig();
    let project = rig.project(true);
    let picked = |model: &str| Picked {
        agent: "claude-acp".into(),
        model: Some(model.into()),
    };
    let several = || -> shed_ui_core::Command {
        ThreadCall::Start(StartThread {
            also: vec![picked("m1"), picked("m2")],
            ..start(Some(project.id.clone()))
        })
        .into()
    };
    let disk = rig.refuse("INSERT ON threads WHEN (SELECT count(*) FROM threads WHERE id != NEW.id) = 1");
    assert!(rig.hub.call_once(several(), "phone", "1").is_err());
    allow(&disk);
    let first = rig.hub.snapshot().threads;
    assert_eq!(first.len(), 1);
    rig.hub.call_once(several(), "phone", "1").unwrap();
    rig.hub.world().db.remove("heard once").unwrap();
    rig.hub.call_once(several(), "phone", "1").unwrap();
    let again = rig.hub.snapshot().threads;
    let models: std::collections::BTreeSet<Option<&str>> = again.iter().map(|t| t.model.as_deref()).collect();
    assert_eq!((again.len(), models.len()), (3, 3));
    assert!(again.iter().any(|t| t.id == first[0].id));
    until("a prompt for each", || {
        let all = rig.hub.snapshot().threads;
        let broke = all.iter().find_map(|t| t.error.as_ref());
        assert_eq!(broke, None);
        (rig.prompts().len() == 3).then_some(())
    });
    for thread in &again {
        rig.call(ThreadCall::Open {
            thread: thread.id.clone(),
        });
        rig.finish(&thread.id, "Compare two libraries", "Done");
        assert_eq!(told(&rig, &thread.id), ["Compare two libraries"]);
    }
    assert_eq!(rig.prompts().len(), 3);
}

#[test]
fn a_project_whose_folder_moved_takes_its_threads_and_worktrees_along() {
    let rig = rig();
    let project = rig.project(true);
    let threads = [false, true].map(|worktree| rig.start(&project, worktree).id);
    let new = rig.dir.path().join("elsewhere");
    let go = |path: &Path| {
        let path = path.display().to_string();
        rig.act("project.move", &[("id", &project.id), ("path", &path)])
    };
    assert!(go(&rig.dir.path().join("data")).is_err());
    for id in &threads {
        rig.finish(id, "Fix the login page", "Fixed");
    }
    assert!(go(&new).is_err());
    std::fs::rename(&project.path, &new).unwrap();
    go(&new).unwrap();
    let new = new.canonicalize().unwrap().display().to_string();
    let [plain, tree] = threads.map(|id| now(&rig, &id));
    assert_eq!((&plain.cwd, plain.branch.as_deref()), (&new, Some("main")));
    assert!(plain.session.is_none() && tree.cwd != new);
    let head = std::process::Command::new("git")
        .args(["status", "--short"])
        .current_dir(&tree.cwd)
        .output();
    assert!(head.unwrap().status.success());
}
