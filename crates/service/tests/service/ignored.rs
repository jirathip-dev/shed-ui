use std::path::Path;

use serde_json::json;
use shed_ui_core::{Outcome, Project, Row, Status, Thread, ThreadCall};

use crate::back::{cleaned, folders, put_away, worked};
use crate::late::is;
use crate::leaving::sh;
use crate::rig::{Rig, rig, rows};
use crate::shared::trust;

const LEFT_OUT: &str = "printf '.env*\\ntarget/\\nnode_modules/\\nlocal/\\n' > .gitignore && git add .gitignore \
    && git commit -qm ignore";

fn prepared(rig: &Rig) -> (Project, Thread) {
    let project = rig.project(true);
    sh(Path::new(&project.path), LEFT_OUT);
    let thread = worked(rig, &project);
    (project, thread)
}

fn row(rig: &Rig) -> Row {
    rows(&rig.page("worktrees"))[0].clone()
}

fn question(row: &Row) -> String {
    row.actions[0].confirm.clone().unwrap()
}

fn remove(rig: &Rig, path: &str, told: &Row) -> Outcome {
    let told = told.actions[0].args.iter().find(|a| a.key == "told").unwrap();
    rig.act("threads.tree", &[("path", path), ("told", &told.value)])
        .unwrap()
}

fn asks(again: &Outcome) -> String {
    again.ask.as_ref().unwrap().confirm.clone().unwrap()
}

#[test]
fn a_file_that_git_ignores_and_only_a_worktree_has_keeps_it_until_a_person_says_otherwise() {
    let rig = rig();
    let (project, thread) = prepared(&rig);
    let tree = Path::new(&thread.cwd);
    std::fs::write(Path::new(&project.path).join(".env"), "KEY=old\n").unwrap();
    std::fs::write(tree.join(".env"), "KEY=new\n").unwrap();
    cleaned(&rig, &thread);
    put_away(&rig, &thread);
    assert_eq!(std::fs::read_to_string(tree.join(".env")).unwrap(), "KEY=new\n");
    let row = row(&rig);
    assert!(
        row.about.contains(".env") && row.tags[0].text == "1 only here",
        "{row:?}"
    );
    assert!(question(&row).contains(": .env."), "{}", question(&row));
    let delete = ThreadCall::Delete {
        thread: thread.id.clone(),
        remove_worktree: true,
    };
    let refused = rig.session.call(delete).unwrap_err().to_string();
    assert!(refused.contains(".env"), "{refused}");
    let untold = rig.act("threads.tree", &[("path", &thread.cwd)]).unwrap();
    assert!(asks(&untold).contains(": .env."));
    assert!(tree.join(".env").exists());
    assert_eq!(remove(&rig, &thread.cwd, &row).ask, None);
    assert!(!tree.exists());
}

#[test]
fn a_file_made_after_the_question_is_asked_about_too() {
    let rig = rig();
    let (_, thread) = prepared(&rig);
    let tree = Path::new(&thread.cwd);
    for (file, says) in [(".env", ": .env."), ("b.txt", "1 changed"), ("c.txt", "2 changed")] {
        let told = row(&rig);
        std::fs::write(tree.join(file), "new\n").unwrap();
        let again = remove(&rig, &thread.cwd, &told);
        assert!(asks(&again).contains(says), "{again:?}");
        assert!(tree.join(file).exists());
    }
    let told = row(&rig);
    std::fs::rename(tree.join("b.txt"), tree.join("d.txt")).unwrap();
    assert!(remove(&rig, &thread.cwd, &told).ask.is_some());
    assert_eq!(remove(&rig, &thread.cwd, &row(&rig)).ask, None);
    assert!(!tree.exists());
}

#[test]
fn what_the_clean_up_of_a_project_leaves_behind_is_asked_about() {
    for (command, goes) in [
        ("echo late > \"$SHED_UI_WORKTREE/.env.late\"", false),
        ("rm -f \"$SHED_UI_WORKTREE/.env\"", true),
    ] {
        let rig = rig();
        let (project, thread) = prepared(&rig);
        let tree = Path::new(&thread.cwd);
        let shared = json!({"layout": {"create": "true", "remove": command}});
        std::fs::write(Path::new(&project.path).join("shed-ui.json"), shared.to_string()).unwrap();
        trust(&rig);
        std::fs::write(tree.join(".env"), "KEY=new\n").unwrap();
        let done = remove(&rig, &thread.cwd, &row(&rig));
        assert_eq!(tree.exists(), !goes, "{done:?}");
        if !goes {
            assert!(asks(&done).contains(".env, .env.late"), "{done:?}");
            assert_eq!(remove(&rig, &thread.cwd, &row(&rig)).ask, None);
            assert!(!tree.exists());
        }
    }
}

#[test]
fn a_command_that_fails_to_make_a_worktree_leaves_the_ignored_file_it_wrote() {
    let rig = rig();
    let project = rig.project(true);
    sh(Path::new(&project.path), LEFT_OUT);
    let create = "git worktree add -q -b \"$SHED_UI_BRANCH\" \"$SHED_UI_WORKTREE\" && \
        echo KEY=new > \"$SHED_UI_WORKTREE/.env\" && exit 1";
    let shared = json!({"layout": {"create": create}});
    std::fs::write(Path::new(&project.path).join("shed-ui.json"), shared.to_string()).unwrap();
    trust(&rig);
    let thread = rig.start(&project, true);
    is(&rig, &thread.id, Status::Failed);
    let file = Path::new(&thread.cwd).join(".env");
    assert_eq!(std::fs::read_to_string(file).unwrap(), "KEY=new\n");
}

#[test]
fn a_copy_of_a_file_of_the_project_and_build_output_keep_no_worktree() {
    let rig = rig();
    let (project, thread) = prepared(&rig);
    let (home, tree) = (Path::new(&project.path), Path::new(&thread.cwd));
    for at in [home, tree] {
        std::fs::create_dir_all(at.join("local/keys")).unwrap();
        std::fs::write(at.join(".env"), "KEY=one\n").unwrap();
        std::fs::write(at.join("local/keys/dev"), "key\n").unwrap();
    }
    for folder in ["target/debug", "web/node_modules/left"] {
        std::fs::create_dir_all(tree.join(folder)).unwrap();
        std::fs::write(tree.join(folder).join("made"), "built\n").unwrap();
    }
    assert_eq!(row(&rig).tags[0].text, "Clean");
    cleaned(&rig, &thread);
    assert!(!tree.exists());
}

#[test]
fn a_worktree_with_nothing_but_build_output_goes() {
    let rig = rig();
    let (_, thread) = prepared(&rig);
    let tree = Path::new(&thread.cwd);
    std::fs::create_dir_all(tree.join("target/debug")).unwrap();
    std::fs::write(tree.join("target/debug/made"), "built\n").unwrap();
    put_away(&rig, &thread);
    assert!(!tree.exists());
}

#[test]
fn the_question_names_the_first_five_files_and_how_many_more() {
    let rig = rig();
    let (_, thread) = prepared(&rig);
    let tree = Path::new(&thread.cwd);
    for n in 1..=7 {
        std::fs::write(tree.join(format!(".env.{n}")), "x\n").unwrap();
    }
    std::fs::write(tree.join("a.txt"), "edited\n").unwrap();
    let asked = question(&row(&rig));
    assert!(asked.contains("1 changed files"), "{asked}");
    assert!(
        asked.contains(".env.1, .env.2, .env.3, .env.4, .env.5 and 2 more"),
        "{asked}"
    );
}

#[test]
fn an_ignored_file_is_found_in_every_repository_of_a_worktree() {
    for (own, left_out) in [(false, false), (true, false), (true, true)] {
        let rig = rig();
        let (project, shop) = folders(&rig, own);
        let thread = worked(&rig, &project);
        let tree = Path::new(&thread.cwd);
        sh(&shop.join("api"), "echo .env >> .git/info/exclude");
        sh(&rig.dir.path().join("other"), "echo .env >> .git/info/exclude");
        if left_out {
            rig.act("project.ignore", &[("id", &project.id), ("name", "api")])
                .unwrap();
        }
        let beside = format!("{}+/other/.env", thread.cwd);
        for (file, name) in [(tree.join("api/.env"), "api/.env"), (beside.into(), "other/.env")] {
            std::fs::write(&file, "KEY=new\n").unwrap();
            put_away(&rig, &thread);
            assert!(file.exists(), "{name}");
            assert!(row(&rig).about.contains(name), "{:?}", row(&rig));
            std::fs::remove_file(&file).unwrap();
        }
        assert_eq!(row(&rig).tags[0].text, "Clean");
    }
}

#[test]
fn a_worktree_without_a_thread_asks_about_ignored_files_too() {
    let rig = rig();
    let (_, thread) = prepared(&rig);
    let tree = Path::new(&thread.cwd);
    rig.call(ThreadCall::Delete {
        thread: thread.id.clone(),
        remove_worktree: false,
    });
    assert_eq!(row(&rig).tags[0].text, "No thread");
    std::fs::write(tree.join(".env"), "KEY=new\n").unwrap();
    assert!(rig.act("threads.tree", &[("path", &thread.cwd)]).unwrap().ask.is_some());
    assert!(tree.join(".env").exists());
    let told = row(&rig);
    assert!(question(&told).contains(".env"));
    assert_eq!(remove(&rig, &thread.cwd, &told).ask, None);
    assert!(!tree.exists());
}
