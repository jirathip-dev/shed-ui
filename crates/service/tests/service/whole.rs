use std::path::{Path, PathBuf};

use crate::back::{FIRST, cleaned, folders, goes_on, on, put_away, refused, worked};
use crate::leaving::sh;
use crate::queue::send;
use crate::rig::{Rig, rig, until};
use crate::turns::sent;

fn once_more(rig: &Rig, id: &str) {
    send(rig, id, "Once more", false);
    until("the next prompt", || (sent(rig, "Once more") == 1).then_some(()));
}

fn read(at: &Path) -> String {
    std::fs::read_to_string(at).unwrap()
}

#[test]
fn a_repository_in_a_folder_called_modules_is_no_submodule() {
    let rig = rig();
    let (project, shop) = folders(&rig, true);
    let api = shop.join("modules/api");
    std::fs::create_dir_all(&api).unwrap();
    sh(&api, FIRST);
    sh(&shop, "echo modules >> .git/info/exclude");
    let thread = worked(&rig, &project);
    let file = Path::new(&thread.cwd).join("modules/api/a.txt");
    std::fs::write(&file, "not saved\n").unwrap();
    rig.act("project.ignore", &[("id", &project.id), ("name", "modules/api")])
        .unwrap();
    cleaned(&rig, &thread);
    put_away(&rig, &thread);
    assert_eq!(read(&file), "not saved\n");
}

#[test]
fn a_worktree_that_was_deleted_by_hand_comes_back() {
    let rig = rig();
    let (project, _) = folders(&rig, true);
    let thread = worked(&rig, &project);
    let tree = Path::new(&thread.cwd);
    std::fs::remove_dir_all(tree).unwrap();
    std::fs::remove_dir_all(format!("{}+", thread.cwd)).unwrap();
    goes_on(&rig, &thread.id);
    let all = [on(tree), on(&tree.join("api"))].map(Some);
    assert_eq!(all, [thread.branch.clone(), thread.branch]);
}

#[test]
fn nothing_is_made_while_the_file_patterns_cannot_work() {
    let rig = rig();
    let (project, _) = folders(&rig, true);
    let thread = worked(&rig, &project);
    let tree = Path::new(&thread.cwd);
    put_away(&rig, &thread);
    let parts = |parts| {
        let files = [("id", project.id.as_str()), ("modules", "all"), ("parts", parts)];
        rig.act("project.files", &files).unwrap();
    };
    parts("--stdin");
    refused(&rig, &thread, "cannot start with -");
    assert!(!tree.exists());
    parts("");
    once_more(&rig, &thread.id);
    assert!(tree.join("a.txt").exists() && tree.join("api/a.txt").exists());
}

#[test]
fn a_link_inside_a_plain_folder_is_not_written_through() {
    let rig = rig();
    let (project, shop) = folders(&rig, false);
    std::fs::write(shop.join("apps/notes"), "shared\n").unwrap();
    let thread = worked(&rig, &project);
    let (tree, away) = (Path::new(&thread.cwd), rig.dir.path().join("away"));
    put_away(&rig, &thread);
    assert!(!tree.exists());
    std::fs::create_dir(&away).unwrap();
    std::fs::create_dir(tree).unwrap();
    std::os::unix::fs::symlink(&away, tree.join("apps")).unwrap();
    refused(&rig, &thread, "There is a link");
    assert!(std::fs::read_dir(&away).unwrap().next().is_none());
    std::fs::remove_file(tree.join("apps")).unwrap();
    once_more(&rig, &thread.id);
    assert_eq!(read(&tree.join("apps/notes")), "shared\n");
}

#[test]
fn another_checkout_in_its_place_is_not_taken_for_it() {
    let rig = rig();
    let project = rig.project(true);
    let thread = worked(&rig, &project);
    let (home, tree) = (Path::new(&project.path), Path::new(&thread.cwd));
    put_away(&rig, &thread);
    sh(home, &format!("git worktree add -q -b stray '{}'", thread.cwd));
    refused(&rig, &thread, "something else");
    assert_eq!(on(tree), "stray");
    sh(home, &format!("git worktree remove '{}'", thread.cwd));
    once_more(&rig, &thread.id);
    assert_eq!(Some(on(tree)), thread.branch);
}

#[test]
fn another_repository_in_the_same_folder_does_not_take_its_place() {
    let rig = rig();
    let (project, _) = folders(&rig, true);
    let thread = worked(&rig, &project);
    let other = rig.dir.path().canonicalize().unwrap().join("other");
    put_away(&rig, &thread);
    let kept: PathBuf = other.with_file_name("kept");
    std::fs::rename(&other, &kept).unwrap();
    std::fs::create_dir(&other).unwrap();
    sh(&other, &FIRST.replace("first", "another"));
    sh(&other, &format!("git branch {}", thread.branch.as_ref().unwrap()));
    refused(&rig, &thread, "another repository now");
    assert!(!Path::new(&thread.cwd).exists());
    std::fs::remove_dir_all(&other).unwrap();
    std::fs::rename(&kept, &other).unwrap();
    once_more(&rig, &thread.id);
}

#[test]
fn a_worktree_that_was_only_half_written_is_finished_first() {
    let rig = rig();
    let project = rig.project(true);
    let home = Path::new(&project.path);
    sh(home, "echo b > b.txt && git add b.txt && git commit -qm b");
    let thread = worked(&rig, &project);
    let (tree, branch) = (Path::new(&thread.cwd), thread.branch.clone().unwrap());
    put_away(&rig, &thread);
    sh(
        home,
        &format!("git worktree add -q --no-checkout '{}' {branch}", thread.cwd),
    );
    std::fs::write(tree.join("a.txt"), "mine\n").unwrap();
    goes_on(&rig, &thread.id);
    assert_eq!(
        [read(&tree.join("a.txt")), read(&tree.join("b.txt"))],
        ["mine\n", "b\n"]
    );
    assert_eq!(sh(tree, "git status --porcelain").trim(), "M a.txt");
}
