use crate::leaving::sh;
use crate::rig::{Rig, rig, rows, until};
use shed_ui_core::{Status, Thread, ThreadCall};
use std::path::Path;

fn thread(rig: &Rig, id: &str) -> Thread {
    rig.session.store().thread(id).unwrap().clone()
}

#[test]
fn a_thread_sleeps_until_a_time_in_words_or_until_the_person_wakes_it() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    let till = |when: &str| {
        rig.session.call(ThreadCall::SnoozeTill {
            thread: id.clone(),
            when: when.into(),
        })
    };
    assert!(till("someday").is_err());
    let now = shed_ui_service::now();
    till("2 hours").unwrap();
    let at = until("the snooze", || thread(&rig, &id).snoozed);
    assert!((7_199..7_260).contains(&(at - now)), "{at}");
    till("").unwrap();
    until("the longer one", || {
        (thread(&rig, &id).snoozed > Some(at)).then_some(())
    });
    rig.hub.tidy(now + 9 * 365 * 86_400);
    assert_eq!(rows(&rig.page("threads/snoozed"))[0].side, "until you wake it");
    rig.finish(&id, "Fix the login page", "Done");
    let done = until("the end", || {
        Some(thread(&rig, &id)).filter(|t| t.status == Status::Idle)
    });
    assert_eq!((done.snoozed, done.unread), (None, true));
    rig.call(ThreadCall::Seen { thread: id.clone() });
    rig.call(ThreadCall::Unread { thread: id.clone() });
    until("unread again", || thread(&rig, &id).unread.then_some(()));
}

#[test]
fn the_worktree_of_a_settled_thread_goes_and_comes_back_with_the_next_message() {
    let rig = rig();
    let id = rig.start(&rig.project(true), true).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.finish(&id, "Fix the login page", "Done");
    let tree = until("the end", || {
        Some(thread(&rig, &id))
            .filter(|t| t.status == Status::Idle)
            .map(|t| t.cwd)
    });
    let rules = [
        ("settle_days", "0"),
        ("archive_days", "0"),
        ("clean_days", "3"),
        ("awake", "true"),
    ];
    rig.act("threads.rules", &rules).unwrap();
    let late = shed_ui_service::now() + 4 * 86_400;
    rig.hub.clear_trees(late);
    assert!(Path::new(&tree).exists(), "it is not settled");
    rig.call(ThreadCall::Settle {
        thread: id.clone(),
        settled: true,
    });
    std::fs::write(Path::new(&tree).join("new.txt"), "x").unwrap();
    rig.hub.clear_trees(late);
    assert!(Path::new(&tree).exists(), "it has work that no commit has");
    std::fs::remove_file(Path::new(&tree).join("new.txt")).unwrap();
    rig.hub.clear_trees(shed_ui_service::now());
    assert!(Path::new(&tree).exists(), "it is too early");
    rig.hub.clear_trees(late);
    assert!(!Path::new(&tree).exists());
    let before = rig.prompts().len();
    rig.call(ThreadCall::Send {
        thread: id.clone(),
        text: "Go on".into(),
        files: Vec::new(),
        now: false,
    });
    until("the next prompt", || (rig.prompts().len() > before).then_some(()));
    assert!(Path::new(&tree).join(".git").exists());
}

#[test]
fn a_worktree_with_work_in_a_submodule_stays() {
    let rig = rig();
    let project = rig.project(true);
    let lib = rig.dir.path().join("lib");
    let add = format!(
        "git clone -q . '{0}' && git -c protocol.file.allow=always submodule add -q '{0}' lib \
         && git config -f .gitmodules submodule.lib.ignore dirty && git add . && git commit -qm lib",
        lib.display()
    );
    sh(Path::new(&project.path), &add);
    let thread = rig.start(&project, true);
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.finish(&thread.id, "Fix the login page", "Done");
    let at = Path::new(&thread.cwd);
    let fill = "git -c protocol.file.allow=always submodule update -q --init && echo edited > lib/a.txt";
    sh(at, fill);
    let rules = [
        ("settle_days", "0"),
        ("archive_days", "0"),
        ("clean_days", "3"),
        ("clean", "true"),
    ];
    rig.act("threads.rules", &rules).unwrap();
    let archive = |archived| ThreadCall::Archive {
        thread: thread.id.clone(),
        archived,
    };
    let edited = || std::fs::read_to_string(at.join("lib/a.txt")).ok();
    rig.call(archive(true));
    rig.hub.clear_trees(shed_ui_service::now() + 4 * 86_400);
    assert_eq!(edited().as_deref(), Some("edited\n"));
    sh(at, "git -C lib checkout -q a.txt");
    rig.call(archive(false));
    rig.call(archive(true));
    assert!(at.exists(), "a rule never forces a folder away");
    rig.call(ThreadCall::Delete {
        thread: thread.id.clone(),
        remove_worktree: true,
    });
    assert!(!at.exists());
}

#[test]
fn the_computer_stays_awake_while_an_agent_works_unless_the_person_says_no() {
    let rig = rig();
    assert!(!rig.hub.at_work());
    let id = rig.start(&rig.project(false), false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    assert!(rig.hub.at_work());
    let off = [("settle_days", "0"), ("archive_days", "0"), ("clean_days", "0")];
    rig.act("threads.rules", &off).unwrap();
    assert!(!rig.hub.at_work());
    rig.act("threads.rules", &[&off[..], &[("awake", "true")]].concat())
        .unwrap();
    rig.finish(&id, "Fix the login page", "Done");
    until("the end", || (!rig.hub.at_work()).then_some(()));
}
