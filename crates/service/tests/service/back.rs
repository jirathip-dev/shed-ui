use std::path::{Path, PathBuf};

use shed_ui_core::call::StartThread;
use shed_ui_core::{GitCall, Project, ProjectCall, Reply, Row, Status, Thread, ThreadCall};
use shed_ui_service::now;

use crate::late::is;
use crate::leaving::sh;
use crate::queue::send;
use crate::rig::{Rig, rig, rows, until};
use crate::turns::sent;

const DAY: u64 = 86_400;
pub const FIRST: &str = "git init -q -b main && git config user.email t@example.com && git config user.name t \
    && echo one > a.txt && git add a.txt && git commit -qm first";

fn rules(rig: &Rig) {
    let rules = [
        ("settle_days", "0"),
        ("archive_days", "0"),
        ("clean_days", "3"),
        ("clean", "true"),
    ];
    rig.act("threads.rules", &rules).unwrap();
}

pub fn worked(rig: &Rig, project: &Project) -> Thread {
    let id = rig.start(project, true).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.finish(&id, "Fix the login page", "Done");
    rules(rig);
    rig.hub.world().thread(&id).unwrap().clone()
}

pub fn folders(rig: &Rig, own: bool) -> (Project, PathBuf) {
    let dir = rig.dir.path().canonicalize().unwrap();
    let (shop, other) = (dir.join("shop"), dir.join("other"));
    for at in [shop.join("api"), shop.join("apps/web"), other.clone()] {
        std::fs::create_dir_all(&at).unwrap();
        sh(&at, FIRST);
    }
    std::fs::write(shop.join("notes.txt"), "shared\n").unwrap();
    if own {
        sh(
            &shop,
            &format!("{FIRST} && printf 'api\\napps\\nnotes.txt\\n' > .git/info/exclude"),
        );
    }
    let path = shop.display().to_string();
    let Reply::Project { project } = rig.call(ProjectCall::Add { path }) else {
        panic!("no project")
    };
    let folder = other.display().to_string();
    rig.act("project.folder", &[("id", &project.id), ("path", &folder)])
        .unwrap();
    (*project, shop)
}

pub fn put_away(rig: &Rig, thread: &Thread) {
    rig.call(ThreadCall::Archive {
        thread: thread.id.clone(),
        archived: true,
    });
}

pub fn refused(rig: &Rig, thread: &Thread, why: &str) {
    send(rig, &thread.id, "Go on", false);
    is(rig, &thread.id, Status::Failed);
    let error = rig
        .hub
        .world()
        .thread(&thread.id)
        .unwrap()
        .error
        .clone()
        .unwrap_or_default();
    assert!(error.contains(why), "{error}");
    assert_eq!(sent(rig, "Go on"), 0);
}

pub fn cleaned(rig: &Rig, thread: &Thread) {
    let settled = true;
    rig.call(ThreadCall::Settle {
        thread: thread.id.clone(),
        settled,
    });
    rig.hub.clear_trees(now() + 4 * DAY);
}

pub fn goes_on(rig: &Rig, id: &str) {
    send(rig, id, "Go on", false);
    until("the next prompt", || (sent(rig, "Go on") == 1).then_some(()));
}

pub fn on(at: &Path) -> String {
    sh(at, "git symbolic-ref --short HEAD").trim().to_owned()
}

#[test]
fn a_thread_that_was_only_looked_at_still_gets_its_worktree_back() {
    let rig = rig();
    let thread = worked(&rig, &rig.project(true));
    let (id, tree) = (thread.id.clone(), Path::new(&thread.cwd));
    sh(tree, "echo two > a.txt && git commit -qam two");
    cleaned(&rig, &thread);
    assert!(!tree.exists());
    let branch = || rig.hub.world().thread(&id).unwrap().branch.clone();
    rig.hub.edit(&id, |r| r.thread.unread = true).unwrap();
    rig.call(ThreadCall::Open { thread: id.clone() });
    assert!(!rig.hub.world().thread(&id).unwrap().unread);
    assert_eq!(branch(), thread.branch);
    rig.call(GitCall::Status { thread: id.clone() });
    assert_eq!(branch(), thread.branch);
    goes_on(&rig, &id);
    assert_eq!(Some(on(tree)), thread.branch);
    assert_eq!(std::fs::read_to_string(tree.join("a.txt")).unwrap(), "two\n");
}

fn look(rig: &Rig, id: &str) -> Option<String> {
    rig.call(ThreadCall::Open { thread: id.into() });
    let seen = rig.hub.world().thread(id).unwrap().branch.clone();
    rig.call(GitCall::Status { thread: id.into() });
    assert_eq!(rig.hub.world().thread(id).unwrap().branch, seen);
    seen
}

fn aside(rig: &Rig, thread: &Thread) -> String {
    let start = StartThread {
        text: "Which label?".into(),
        beside: Some(thread.id.clone()),
        ..StartThread::default()
    };
    let Reply::Thread { thread: aside } = rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    until("its prompt", || (sent(rig, "Which label?") == 1).then_some(()));
    rig.finish(&aside.id, "Which label?", "Done");
    aside.id
}

#[test]
fn a_look_at_a_worktree_that_git_still_makes_leaves_its_branch_alone() {
    let rig = rig();
    let project = rig.project(true);
    let thread = worked(&rig, &project);
    let (id, tree) = (thread.id.clone(), Path::new(&thread.cwd));
    let beside = aside(&rig, &thread);
    put_away(&rig, &thread);
    let dir = rig.dir.path().canonicalize().unwrap();
    let hook = Path::new(&project.path).join(".git/hooks/post-checkout");
    sh(&dir, "mkfifo gate");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let waits = format!("#!/bin/sh\ntouch '{0}/begun'\nread x < '{0}/gate'\n", dir.display());
    std::fs::write(&hook, waits).unwrap();
    sh(&dir, &format!("chmod +x '{}'", hook.display()));
    send(&rig, &id, "One more thing", false);
    until("the checkout", || dir.join("begun").exists().then_some(()));
    let head = PathBuf::from(sh(tree, "git rev-parse --git-path HEAD").trim());
    let (named, commit) = (std::fs::read(&head).unwrap(), sh(tree, "git rev-parse HEAD"));
    std::fs::write(&head, &commit).unwrap();
    let seen = [look(&rig, &id), look(&rig, &beside)];
    std::fs::write(&head, named).unwrap();
    std::fs::remove_file(&hook).unwrap();
    std::fs::write(dir.join("gate"), "go\n").unwrap();
    assert_eq!(seen, [thread.branch.clone(), thread.branch.clone()]);
    until("the next prompt", || (sent(&rig, "One more thing") == 1).then_some(()));
    std::fs::write(&head, &commit).unwrap();
    let short = Some(sh(tree, "git rev-parse --short HEAD").trim().to_owned());
    assert_eq!([look(&rig, &id), look(&rig, &beside)], [short.clone(), short]);
}

fn cannot_go(rig: &Rig, thread: &Thread) {
    let page = rig.page("worktrees");
    let given = |row: &Row, key: &str| {
        let mut all = row.actions[0].args.iter();
        all.find(|a| a.key == key).unwrap().value.clone()
    };
    let row = rows(&page)
        .into_iter()
        .find(|r| given(r, "path") == thread.cwd)
        .unwrap();
    let args = [("path", thread.cwd.as_str()), ("told", &given(row, "told"))];
    assert!(rig.act("threads.tree", &args).is_err());
}

#[test]
fn a_worktree_that_could_not_be_removed_still_tells_its_branch() {
    for only_here in [false, true] {
        let rig = rig();
        let thread = worked(&rig, &rig.project(true));
        let (id, tree) = (thread.id.clone(), Path::new(&thread.cwd));
        let beside = aside(&rig, &thread);
        if only_here {
            std::fs::write(tree.join("b.txt"), "mine\n").unwrap();
        }
        sh(tree, "git worktree lock .");
        cannot_go(&rig, &thread);
        assert!(tree.join("a.txt").exists() && tree.join("b.txt").exists() == only_here);
        sh(tree, "git worktree unlock . && git checkout -q -b other");
        let other = Some("other".to_owned());
        assert_eq!([look(&rig, &beside), look(&rig, &id)], [other.clone(), other]);
        send(&rig, &id, "One more thing", false);
        until("its prompt", || (sent(&rig, "One more thing") == 1).then_some(()));
        assert_eq!(on(tree), "other");
    }
}

#[test]
fn a_worktree_that_was_removed_by_half_is_made_whole_again() {
    for only_here in [false, true] {
        let rig = rig();
        let (project, _) = folders(&rig, false);
        let thread = worked(&rig, &project);
        let (tree, branch) = (Path::new(&thread.cwd), thread.branch.clone().unwrap());
        let (api, web) = (tree.join("api"), tree.join("apps/web"));
        if only_here {
            std::fs::write(web.join("b.txt"), "mine\n").unwrap();
        }
        sh(&web, "git worktree lock .");
        cannot_go(&rig, &thread);
        assert!(web.join("a.txt").exists() && api.exists() != only_here);
        goes_on(&rig, &thread.id);
        assert_eq!((on(&api), web.join("b.txt").exists()), (branch, only_here));
    }
}

#[test]
fn every_repository_of_a_worktree_comes_back_on_its_own_branch() {
    for (own, archived) in [(true, false), (false, true), (true, true)] {
        let rig = rig();
        let (project, _) = folders(&rig, own);
        let thread = worked(&rig, &project);
        let tree = PathBuf::from(&thread.cwd);
        let beside = PathBuf::from(format!("{}+/other", thread.cwd));
        let all = [tree.join("api"), tree.join("apps/web"), beside];
        for at in &all {
            sh(at, "echo two > a.txt && git commit -qam two");
        }
        sh(&all[0], "git checkout -q -b side");
        if archived {
            put_away(&rig, &thread);
        } else {
            cleaned(&rig, &thread);
        }
        assert!(!tree.exists() && !all[2].exists());
        goes_on(&rig, &thread.id);
        let branch = thread.branch.clone().unwrap();
        assert_eq!(all.each_ref().map(|at| on(at)), ["side", &branch, &branch]);
        for at in &all {
            assert_eq!(std::fs::read_to_string(at.join("a.txt")).unwrap(), "two\n");
        }
        assert_eq!(tree.join(".git").exists(), own);
        assert_eq!(tree.join("notes.txt").exists(), !own);
    }
}

#[test]
fn a_worktree_that_was_cleaned_by_an_older_version_comes_back_as_far_as_git_knows() {
    let rig = rig();
    let (project, _) = folders(&rig, true);
    let thread = worked(&rig, &project);
    let tree = Path::new(&thread.cwd);
    cleaned(&rig, &thread);
    rig.hub.edit(&thread.id, |r| r.trees.clear()).unwrap();
    goes_on(&rig, &thread.id);
    assert_eq!(Some(on(tree)), thread.branch);
    assert_eq!(Some(on(&tree.join("api"))), thread.branch);
}

#[test]
fn a_rule_leaves_a_worktree_alone_that_could_not_come_back() {
    for own in [false, true] {
        let rig = rig();
        let (project, shop) = folders(&rig, own);
        let thread = worked(&rig, &project);
        let tree = Path::new(&thread.cwd);
        let stays = |rig: &Rig| {
            cleaned(rig, &thread);
            put_away(rig, &thread);
            assert!(tree.join("api/.git").exists() && tree.join("apps/web/.git").exists());
            assert!(rig.hub.world().live(&thread.id).unwrap().record.trees.is_empty());
        };
        sh(&tree.join("api"), "git checkout -q --detach");
        stays(&rig);
        sh(&tree.join("api"), "git checkout -q -b side");
        sh(&shop.join("api"), "git worktree add -q -f ../../twice side");
        stays(&rig);
        sh(&shop.join("api"), "git worktree remove ../../twice");
        let parts = |parts| {
            rig.act(
                "project.files",
                &[("id", &project.id), ("modules", "all"), ("parts", parts)],
            )
        };
        parts("--stdin").unwrap();
        stays(&rig);
        parts("").unwrap();
        put_away(&rig, &thread);
        assert!(!tree.exists());
    }
}

#[test]
fn a_worktree_comes_back_whole_or_not_at_all() {
    let rig = rig();
    let (project, shop) = folders(&rig, false);
    let thread = worked(&rig, &project);
    let (tree, branch) = (Path::new(&thread.cwd), thread.branch.clone().unwrap());
    put_away(&rig, &thread);
    let web = shop.join("apps/web");
    sh(&web, &format!("git worktree add -q ../../../busy {branch}"));
    refused(&rig, &thread, "in use elsewhere");
    assert!(!tree.exists() && web.join("a.txt").exists() && shop.join("notes.txt").exists());
    sh(&web, "git worktree remove ../../../busy");
    send(&rig, &thread.id, "Once more", false);
    until("the next prompt", || (sent(&rig, "Once more") == 1).then_some(()));
    assert_eq!(
        [on(&tree.join("api")), on(&tree.join("apps/web"))],
        [branch.clone(), branch]
    );
}

#[test]
fn a_worktree_comes_back_although_a_submodule_cannot() {
    let rig = rig();
    let project = rig.project(true);
    let lib = rig.dir.path().join("lib").display().to_string();
    let add = format!(
        "git clone -q . '{lib}' && git -c protocol.file.allow=always submodule add -q '{lib}' lib \
         && git commit -qam lib"
    );
    sh(Path::new(&project.path), &add);
    let thread = worked(&rig, &project);
    rig.act("threads.tree", &[("path", &thread.cwd)]).unwrap();
    assert!(!Path::new(&thread.cwd).exists());
    goes_on(&rig, &thread.id);
    assert_eq!(Some(on(Path::new(&thread.cwd))), thread.branch);
}

#[test]
fn a_clean_up_that_stops_half_way_puts_back_what_it_took() {
    let rig = rig();
    let (project, _) = folders(&rig, false);
    let thread = worked(&rig, &project);
    let (tree, branch) = (Path::new(&thread.cwd), thread.branch.clone().unwrap());
    let both = || [on(&tree.join("api")), on(&tree.join("apps/web"))];
    sh(&tree.join("apps/web"), "git worktree lock .");
    put_away(&rig, &thread);
    assert_eq!(both(), [branch.clone(), branch.clone()]);
    sh(&tree.join("apps/web"), "git worktree unlock .");
    put_away(&rig, &thread);
    assert!(!tree.exists());
    goes_on(&rig, &thread.id);
    assert_eq!(both(), [branch.clone(), branch]);
}

#[test]
fn a_worktree_that_is_only_partly_there_is_filled_and_nothing_in_it_changes() {
    let rig = rig();
    let (project, shop) = folders(&rig, false);
    let thread = worked(&rig, &project);
    let (tree, web) = (Path::new(&thread.cwd), shop.join("apps/web"));
    sh(
        &tree.join("apps/web"),
        "git checkout -q --detach && git worktree lock .",
    );
    let path = [("path", thread.cwd.as_str())];
    assert!(rig.act("threads.tree", &path).is_err());
    assert_eq!(Some(on(&tree.join("api"))), thread.branch);
    sh(
        &tree.join("apps/web"),
        "git worktree unlock . && git checkout -q -b side",
    );
    put_away(&rig, &thread);
    assert!(!tree.exists());
    let trees = || rig.hub.world().live(&thread.id).unwrap().record.trees.clone();
    let held = trees();
    goes_on(&rig, &thread.id);
    rig.finish(&thread.id, "Go on", "Done");
    assert!(held.len() == 3 && trees().is_empty());
    sh(
        &shop.join("apps/web"),
        "git worktree remove \"$(git worktree list | sed -n 's/ .*//;2p')\"",
    );
    rig.hub.edit(&thread.id, |r| r.trees = held).unwrap();
    std::fs::write(tree.join("api/a.txt"), "not saved\n").unwrap();
    sh(&web, "git checkout -q side");
    send(&rig, &thread.id, "And more", false);
    is(&rig, &thread.id, Status::Failed);
    let error = rig
        .hub
        .world()
        .thread(&thread.id)
        .unwrap()
        .error
        .clone()
        .unwrap_or_default();
    assert!(
        error.contains("not whole") && error.contains("in use elsewhere"),
        "{error}"
    );
    sh(&web, "git checkout -q main");
    send(&rig, &thread.id, "Once more", false);
    until("the next prompt", || (sent(&rig, "Once more") == 1).then_some(()));
    assert_eq!(on(&tree.join("apps/web")), "side");
    assert_eq!(std::fs::read_to_string(tree.join("api/a.txt")).unwrap(), "not saved\n");
}

#[test]
fn a_rule_removes_no_edits_in_a_repository_that_the_project_leaves_out_by_now() {
    let rig = rig();
    let (project, _) = folders(&rig, true);
    let thread = worked(&rig, &project);
    let file = Path::new(&thread.cwd).join("api/a.txt");
    std::fs::write(&file, "not saved\n").unwrap();
    rig.act("project.ignore", &[("id", &project.id), ("name", "api")])
        .unwrap();
    cleaned(&rig, &thread);
    put_away(&rig, &thread);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "not saved\n");
}

#[test]
fn a_link_leads_no_worktree_elsewhere() {
    let rig = rig();
    let (project, _) = folders(&rig, true);
    let thread = worked(&rig, &project);
    let (tree, beside) = (Path::new(&thread.cwd), PathBuf::from(format!("{}+", thread.cwd)));
    let away = rig.dir.path().join("away");
    std::fs::rename(&beside, &away).unwrap();
    std::os::unix::fs::symlink(&away, &beside).unwrap();
    put_away(&rig, &thread);
    assert!(tree.join("a.txt").exists() && away.join("other/a.txt").exists());
    std::fs::remove_file(&beside).unwrap();
    std::fs::rename(&away, &beside).unwrap();
    put_away(&rig, &thread);
    assert!(!tree.exists() && !beside.exists());
    std::fs::create_dir(&away).unwrap();
    std::os::unix::fs::symlink(&away, &beside).unwrap();
    refused(&rig, &thread, "something else in its place");
    assert!(!tree.exists() && std::fs::read_dir(&away).unwrap().next().is_none());
}

#[test]
fn another_repository_of_the_same_name_does_not_take_its_place() {
    let rig = rig();
    let (project, _) = folders(&rig, true);
    let thread = worked(&rig, &project);
    let (tree, old) = (
        Path::new(&thread.cwd),
        rig.dir.path().canonicalize().unwrap().join("other"),
    );
    put_away(&rig, &thread);
    let new = rig.dir.path().canonicalize().unwrap().join("two/other");
    std::fs::create_dir_all(&new).unwrap();
    let branch = thread.branch.clone().unwrap();
    sh(&new, &FIRST.replace("one", "else").replace("first", "another"));
    sh(&new, &format!("git branch {branch}"));
    let act = |verb: &str, path: &Path| {
        let path = path.display().to_string();
        rig.act(&format!("project.{verb}"), &[("id", &project.id), ("path", &path)])
            .unwrap();
    };
    act("unfolder", &old);
    act("folder", &new);
    refused(&rig, &thread, "another repository now");
    assert!(!tree.exists());
    act("unfolder", &new);
    let moved = new.with_file_name("kept").join("other");
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::rename(&old, &moved).unwrap();
    act("folder", &moved);
    send(&rig, &thread.id, "Once more", false);
    until("the next prompt", || (sent(&rig, "Once more") == 1).then_some(()));
}

#[test]
fn a_repository_that_is_not_the_projects_own_comes_back_with_the_projects_files() {
    let rig = rig();
    let (project, shop) = folders(&rig, false);
    let thread = worked(&rig, &project);
    let api = shop.join("api");
    sh(
        &api,
        "echo b > b.txt && git add b.txt && git commit -qm b && git branch pull",
    );
    let files = [("id", project.id.as_str()), ("modules", "skip"), ("parts", "/b.txt")];
    rig.act("project.files", &files).unwrap();
    put_away(&rig, &thread);
    let repo = Some(api.display().to_string());
    rig.hub
        .edit(&thread.id, |r| {
            r.trees.clear();
            (r.repo, r.thread.branch) = (repo, Some("pull".into()));
        })
        .unwrap();
    goes_on(&rig, &thread.id);
    let has = ["a.txt", "b.txt"].map(|f| Path::new(&thread.cwd).join(f).exists());
    assert_eq!(has, [false, true]);
}

#[test]
fn a_rule_waits_for_a_side_chat_in_the_same_folder() {
    let rig = rig();
    let thread = worked(&rig, &rig.project(true));
    let start = StartThread {
        text: "Which label?".into(),
        beside: Some(thread.id.clone()),
        ..StartThread::default()
    };
    let Reply::Thread { thread: aside } = rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    until("its prompt", || (sent(&rig, "Which label?") == 1).then_some(()));
    cleaned(&rig, &thread);
    assert!(Path::new(&thread.cwd).exists());
    rig.finish(&aside.id, "Which label?", "Done");
    rig.hub.clear_trees(now() + 4 * DAY);
    assert!(!Path::new(&thread.cwd).exists());
}

#[test]
fn a_folder_with_work_that_no_branch_has_is_never_removed() {
    let rig = rig();
    let (project, _) = folders(&rig, true);
    let thread = worked(&rig, &project);
    let (id, tree) = (thread.id.clone(), PathBuf::from(&thread.cwd));
    let beside = PathBuf::from(format!("{}+/other", thread.cwd));
    let all = [tree.clone(), tree.join("api"), tree.join("apps/web"), beside];
    let delete = || ThreadCall::Delete {
        thread: id.clone(),
        remove_worktree: true,
    };
    for at in &all {
        for (work, undo) in [
            ("echo edited > a.txt", "git checkout -q a.txt"),
            ("echo new > new.txt", "rm new.txt"),
            ("echo new > new.txt && git add new.txt", "git rm -q -f new.txt"),
            ("rm a.txt", "git checkout -q a.txt"),
            (
                "echo x > a.txt && git commit -qam x && git checkout -q --detach && git branch -q -D @{-1}",
                "true",
            ),
        ] {
            let only_commit = undo == "true";
            let branch = on(at);
            sh(at, work);
            cleaned(&rig, &thread);
            put_away(&rig, &thread);
            let refused = rig.session.call(delete()).is_err();
            assert!(refused, "{work} in {}", at.display());
            assert!(
                all.iter().all(|a| a.join(".git").exists()),
                "{work} in {}",
                at.display()
            );
            sh(at, undo);
            if only_commit {
                assert_eq!(std::fs::read_to_string(at.join("a.txt")).unwrap(), "x\n");
                sh(at, &format!("git checkout -q -b {branch}"));
            }
        }
    }
    put_away(&rig, &thread);
    assert!(!tree.exists());
}

#[test]
fn commits_that_were_not_pushed_stay_on_their_branch_when_the_folder_goes() {
    let rig = rig();
    let (project, shop) = folders(&rig, true);
    let thread = worked(&rig, &project);
    let (tree, branch) = (PathBuf::from(&thread.cwd), thread.branch.clone().unwrap());
    let all = [tree.clone(), tree.join("api"), tree.join("apps/web")];
    for at in &all {
        sh(at, "echo mine > a.txt && git commit -qam mine");
    }
    cleaned(&rig, &thread);
    assert!(!tree.exists());
    let kept = || {
        for at in [shop.clone(), shop.join("api"), shop.join("apps/web")] {
            assert_eq!(sh(&at, &format!("git show {branch}:a.txt")), "mine\n");
        }
    };
    kept();
    goes_on(&rig, &thread.id);
    for at in &all {
        assert_eq!(std::fs::read_to_string(at.join("a.txt")).unwrap(), "mine\n");
    }
    rig.finish(&thread.id, "Go on", "Done");
    rig.call(ThreadCall::Delete {
        thread: thread.id.clone(),
        remove_worktree: true,
    });
    assert!(!tree.exists());
    kept();
}
