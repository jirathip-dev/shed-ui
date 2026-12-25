use crate::rig::{Rig, rig, rows, until};
use serde_json::json;
use shed_client::proto::{EventKind, Method};
use shed_ui_core::call::StartThread;
use shed_ui_core::{GitCall, Project, Reply, ThreadCall, WriteCall};
use std::path::Path;

const LONG: &str = "The lamp in the hall\nblinks when the door opens. Find out why";

fn asked(rig: &Rig, known: &str) -> (String, String) {
    until("the question", || {
        let sent = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Send);
        let mut texts = sent.map(|(_, p)| {
            (
                p["name"].as_str().unwrap().to_owned(),
                p["text"].as_str().unwrap().to_owned(),
            )
        });
        texts.find(|(name, text)| name.starts_with("once-") && text.contains(known))
    })
}

fn answer(rig: &Rig, name: &str, text: &str) {
    let kind: EventKind =
        serde_json::from_value(json!({"event": "reply", "text": text, "stop_reason": "end_turn"})).unwrap();
    rig.shed.with(|w| w.emit(name, kind));
}

fn begin(rig: &Rig, project: &Project, text: &str) -> String {
    let start = StartThread {
        project: Some(project.id.clone()),
        text: text.into(),
        agent: "claude-acp".into(),
        ..StartThread::default()
    };
    let Reply::Thread { thread } = rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    thread.id
}

fn title(rig: &Rig, id: &str) -> String {
    rig.session.store().thread(id).unwrap().title.clone()
}

#[test]
fn a_long_first_message_gets_a_title_and_a_name_given_meanwhile_stays() {
    let rig = rig();
    let project = rig.project(true);
    rig.act("writer.set", &[("titles", "true"), ("title", "Rhyme")])
        .unwrap();
    let id = begin(&rig, &project, LONG);
    assert_eq!(title(&rig, &id), "The lamp in the hall");
    let (name, question) = asked(&rig, "blinks");
    assert!(question.contains("The person wants: Rhyme"));
    answer(&rig, &name, "{\"title\": \"Blinking hall lamp\"}");
    until("the title", || (title(&rig, &id) == "Blinking hall lamp").then_some(()));

    let again = ThreadCall::Retitle { thread: id.clone() };
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| rig.session.call(again));
        let second = until("the second question", || {
            let runs = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Send);
            let names = runs.map(|(_, p)| p["name"].as_str().unwrap().to_owned());
            names.into_iter().find(|n| n.starts_with("once-") && *n != name)
        });
        rig.call(ThreadCall::Rename {
            thread: id.clone(),
            title: "Mine".into(),
        });
        answer(&rig, &second, "{\"title\": \"Another\"}");
        waiting.join().unwrap().unwrap();
    });
    assert_eq!(title(&rig, &id), "Mine");
}

#[test]
fn a_title_is_only_written_when_it_is_wanted() {
    let rig = rig();
    let project = rig.project(true);
    let short = begin(&rig, &project, "Fix the lamp");
    rig.act("writer.set", &[("titles", "false")]).unwrap();
    let long = begin(&rig, &project, LONG);
    until("both agents", || (rig.prompts().len() == 2).then_some(()));
    let runs = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Run);
    assert!(runs.into_iter().all(|(_, p)| p["policy"] != "deny"));
    assert_eq!(title(&rig, &short), "Fix the lamp");
    assert_eq!(title(&rig, &long), "The lamp in the hall");
    assert!(
        rows(&rig.page("source"))
            .iter()
            .any(|r| r.about.contains("New threads keep"))
    );
}

#[test]
fn a_commit_message_is_written_from_the_change_by_an_agent_that_can_only_read() {
    let rig = rig();
    let project = rig.project(true);
    let id = begin(&rig, &project, "Fix the lamp");
    let draft = || rig.session.call(GitCall::Draft { thread: id.clone() });
    assert!(draft().unwrap_err().to_string().contains("Nothing changed"));
    std::fs::write(rig.dir.path().join("repo/a.txt"), "two\n").unwrap();
    let said = std::thread::scope(|scope| {
        let waiting = scope.spawn(draft);
        let (name, question) = asked(&rig, "+two");
        assert!(question.contains("Fix the lamp") && question.contains("- one"));
        let runs = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Run);
        let run = runs.map(|(_, p)| p).find(|p| p["name"] == name.as_str()).unwrap();
        assert_eq!(run["policy"], "deny");
        let dir = Path::new(run["cwd"].as_str().unwrap()).to_owned();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        answer(&rig, &name, "{\"title\": \"Say two\", \"body\": \"One was wrong.\"}");
        let said = waiting.join().unwrap().unwrap();
        assert!(!dir.exists());
        said
    });
    assert_eq!(
        said,
        Reply::Text {
            text: "Say two\n\nOne was wrong.".into()
        }
    );
}

#[test]
fn a_worktree_branch_follows_the_written_title() {
    let rig = rig();
    let project = rig.project(true);
    rig.act("writer.set", &[("titles", "true"), ("branch", "work/")])
        .unwrap();
    let start = StartThread {
        project: Some(project.id),
        text: LONG.into(),
        agent: "claude-acp".into(),
        worktree: true,
        ..StartThread::default()
    };
    let Reply::Thread { thread } = rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    let end = &thread.id[..4];
    assert_eq!(thread.branch, Some(format!("work/the-lamp-in-the-hall-{end}")));
    until("both agents", || (rig.prompts().len() == 2).then_some(()));
    let (name, _) = asked(&rig, "blinks");
    answer(&rig, &name, "{\"title\": \"Blinking hall lamp\"}");
    let new = format!("work/blinking-hall-lamp-{end}");
    let branch = || rig.session.store().thread(&thread.id).unwrap().branch.clone();
    until("the branch", || (branch().as_ref() == Some(&new)).then_some(()));
    let head = std::process::Command::new("git")
        .args(["-C", &thread.cwd, "branch", "--show-current"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&head.stdout).trim(), new);
}

#[test]
fn the_next_message_is_suggested_only_when_that_is_wanted() {
    let rig = rig();
    let project = rig.project(false);
    rig.act("writer.set", &[("suggest", "true")]).unwrap();
    let id = begin(&rig, &project, "Fix the lamp");
    rig.call(ThreadCall::Open { thread: id.clone() });
    rig.finish(&id, "Fix the lamp", "Done. Shall I commit it?");
    let (name, question) = asked(&rig, "Shall I commit it?");
    assert!(question.contains("Person: Fix the lamp"));
    answer(&rig, &name, "{\"text\": \"Yes, commit it\"}");
    let next = || rig.session.store().thread(&id).unwrap().next.clone();
    until("the suggestion", || {
        (next().as_deref() == Some("Yes, commit it")).then_some(())
    });
    rig.call(WriteCall::Dismiss { thread: id.clone() });
    assert_eq!(next(), None);
}

#[test]
fn dictated_text_is_corrected_only_when_that_is_wanted() {
    let rig = rig();
    let tidy = || {
        rig.call(WriteCall::Tidy {
            text: "um fix the lamp".into(),
            before: "Please".into(),
        })
    };
    let said = |text: &str| Reply::Text { text: text.into() };
    assert_eq!(tidy(), said("um fix the lamp"));
    rig.act("speech.words", &[("tidy", "true"), ("words", "Lamp")]).unwrap();
    assert_eq!(
        rig.call(WriteCall::Words),
        Reply::Names {
            names: vec!["Lamp".into()]
        }
    );
    std::thread::scope(|scope| {
        let waiting = scope.spawn(tidy);
        let (name, question) = asked(&rig, "um fix the lamp");
        assert!(question.contains("The person wants: Lamp"));
        answer(&rig, &name, "{\"text\": \"fix the Lamp\"}");
        assert_eq!(waiting.join().unwrap(), said("fix the Lamp"));
    });
}
