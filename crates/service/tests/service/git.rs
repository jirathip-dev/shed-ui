use crate::rig::{rig, texts, until};
use serde_json::json;
use shed_ui_core::diff::parse;
use shed_ui_core::{Body, Command, GitCall, Reply, ThreadCall};
use std::path::Path;
use std::process::Command as Shell;

#[test]
fn a_commit_is_pushed_and_then_only_the_pull_request_is_left() {
    let rig = rig();
    let project = rig.project(true);
    let origin = rig.dir.path().join("origin.git");
    let script = "git init -q --bare \"$1\" && git remote add origin \"$1\" && git push -q origin main";
    let made = Shell::new("sh")
        .args(["-c", script, "sh"])
        .arg(&origin)
        .current_dir(&project.path)
        .status()
        .unwrap();
    assert!(made.success());
    let thread = rig.start(&project, true);
    until("the prompt", || rig.prompts().first().cloned());
    let thread = rig.detail(&thread.id).thread;
    std::fs::write(Path::new(&thread.cwd).join("new.txt"), "one\n").unwrap();
    let id = thread.id;
    let git = |command| match rig.call(command) {
        Reply::Git { git } => git,
        other => panic!("{other:?}"),
    };
    let commit = GitCall::Commit {
        thread: id.clone(),
        message: "Add new.txt".into(),
    };
    let after = git(commit);
    assert_eq!((after.files.len(), after.commits, after.ahead), (0, 1, 1));
    let after = git(GitCall::Push { thread: id.clone() });
    assert_eq!((after.commits, after.ahead, after.upstream), (1, 0, true));
    assert!(after.unfinished(false));
    let Reply::Commits { commits } = rig.call(GitCall::Commits { thread: id.clone() }) else {
        panic!("no commits")
    };
    assert_eq!(commits[0].title, "Add new.txt");
    let (thread, commit) = (id.clone(), commits[0].id.clone());
    let Reply::Text { text } = rig.call(GitCall::CommitDiff { thread, commit }) else {
        panic!("no diff")
    };
    assert!(text.contains("+++ b/new.txt"), "{text}");
    let text = "Nothing new to pull".into();
    assert_eq!(rig.call(GitCall::Pull { thread: id }), Reply::Text { text });
}

#[test]
fn the_files_of_a_thread_go_back_to_before_a_message() {
    let rig = rig();
    let project = rig.project(true);
    let file = Path::new(&project.path).join("a.txt");
    std::fs::write(&file, "before\n").unwrap();
    let thread = rig.start(&project, false);
    until("the prompt", || rig.prompts().first().cloned());
    rig.finish(&thread.id, "Fix the login page", "done");
    std::fs::write(&file, "after\n").unwrap();
    let said = |body: &Body| matches!(body, Body::User { .. });
    let item = rig.detail(&thread.id).items.iter().find(|i| said(&i.body)).unwrap().id;
    let id = || thread.id.clone();
    let Reply::Text { text } = rig.call(GitCall::TurnDiff { thread: id(), item }) else {
        panic!("no diff")
    };
    assert!(text.contains("-before") && text.contains("+after"), "{text}");
    rig.call(GitCall::Rewind {
        thread: id(),
        item,
        forget: false,
    });
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "before\n");
    until("the note", || {
        let last = rig.detail(&thread.id).items.pop()?;
        matches!(last.body, Body::Note { .. }).then_some(())
    });
}

#[test]
fn a_conversation_goes_back_and_a_new_session_hears_what_is_left() {
    let rig = rig();
    let project = rig.project(false);
    let thread = rig.start(&project, false);
    until("the prompt", || rig.prompts().first().cloned());
    rig.finish(&thread.id, "Fix the login page", "It is fixed");
    let id = || thread.id.clone();
    let say = |text: &str| ThreadCall::Send {
        thread: id(),
        text: text.into(),
        files: Vec::new(),
        now: false,
    };
    rig.call(say("Now break it"));
    until("the second prompt", || rig.prompts().get(1).cloned());
    rig.finish(&thread.id, "Now break it", "Broken");
    let items = rig.detail(&thread.id).items;
    let last = items.iter().rfind(|i| matches!(i.body, Body::User { .. })).unwrap().id;
    rig.call(GitCall::Rewind {
        thread: id(),
        item: last,
        forget: true,
    });
    until("the shorter thread", || {
        let left = texts(&rig.detail(&thread.id)).join("\n");
        (left.contains("It is fixed") && !left.contains("break")).then_some(())
    });
    rig.call(say("Add a test"));
    let sent = until("the third prompt", || rig.prompts().get(2).cloned());
    let sent: serde_json::Value = serde_json::from_str(sent.trim_start_matches('\u{1e}')).unwrap();
    let sent = sent["prompt"].as_str().unwrap().to_owned();
    assert!(
        sent.contains("You: It is fixed") && sent.ends_with("Add a test"),
        "{sent}"
    );
    assert!(!sent.contains("break"), "{sent}");
    rig.finish(&thread.id, &sent, "Added");
    let after = texts(&rig.detail(&thread.id));
    assert_eq!(
        after.iter().filter(|t| t.contains("Add a test")).count(),
        1,
        "{after:?}"
    );
}

#[test]
fn the_changes_name_every_file_that_a_commit_takes() {
    let rig = rig();
    let project = rig.project(true);
    let thread = rig.start(&project, true);
    until("the prompt", || rig.prompts().first().cloned());
    let thread = rig.detail(&thread.id).thread;
    for n in 0..203 {
        std::fs::write(Path::new(&thread.cwd).join(format!("n{n:03}")), "x\n").unwrap();
    }
    let changes = |path: Option<&str>| {
        let mut call = json!({"area": "git", "do": "diff", "thread": thread.id, "scope": "working"});
        if let Some(path) = path {
            call["path"] = path.into();
        }
        let call: Command = serde_json::from_value(call).unwrap();
        match rig.session.call(call).unwrap() {
            Reply::Text { text } => parse(&text),
            other => panic!("{other:?}"),
        }
    };
    let all = changes(None);
    let left: Vec<_> = all.iter().filter(|f| f.left).map(|f| f.path.as_str()).collect();
    assert_eq!((all.len(), left), (203, vec!["n200", "n201", "n202"]));
    let one = changes(Some("n202"));
    assert_eq!((one.len(), one[0].left, one[0].additions), (1, false, 1));
}
