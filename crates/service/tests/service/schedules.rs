use crate::rig::{Rig, rig, rows, texts, until};
use serde_json::json;
use shed_ui_core::{Status, Thread, ThreadCall};

fn save(rig: &Rig, more: &[(&str, &str)]) -> String {
    let form = [
        ("name", "Look"),
        ("prompt", "Look for news"),
        ("when", "every"),
        ("minutes", "10"),
    ];
    let place = rig.act("schedule.save", &[&form[..], more].concat()).unwrap().place;
    place.unwrap().strip_prefix("schedule/").unwrap().to_owned()
}

fn run(rig: &Rig, task: &str) -> String {
    let thread = rig.act("schedule.run", &[("id", task)]).unwrap().thread.unwrap();
    rig.call(ThreadCall::Open { thread: thread.clone() });
    thread
}

fn now(rig: &Rig, id: &str) -> Thread {
    let all = rig.hub.snapshot().threads;
    all.into_iter().find(|t| t.id == id).unwrap()
}

fn silence(rig: &Rig, id: &str) {
    rig.emit(id, json!({"event": "turn", "prompt": "Look for news", "agent": []}));
    rig.emit(id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    until("the end", || (!now(rig, id).status.busy()).then_some(()));
}

#[test]
fn a_task_goes_on_in_one_thread_until_that_is_deleted() {
    let rig = rig();
    let task = save(&rig, &[("to", "one")]);
    let first = run(&rig, &task);
    rig.finish(&first, "Look for news", "Rain");
    assert_eq!(run(&rig, &task), first);
    rig.finish(&first, "Look for news", "Sun");
    let said = ["Look for news", "Rain", "Look for news", "Sun"];
    assert_eq!(texts(&rig.detail(&first)), said);
    let page = rig.page(&format!("schedule/{task}"));
    assert_eq!(rows(&page)[1].thread.as_ref(), Some(&first));
    let archive = |archived| ThreadCall::Archive {
        thread: first.clone(),
        archived,
    };
    rig.call(archive(true));
    assert!(rig.act("schedule.run", &[("id", &task)]).is_err());
    rig.call(archive(false));
    rig.call(ThreadCall::Delete {
        thread: first.clone(),
        remove_worktree: false,
    });
    assert_eq!(rows(&rig.page("schedules"))[0].tags[0].text, "Off");
    assert_ne!(run(&rig, &task), first);
}

#[test]
fn a_task_can_start_a_new_session_in_a_thread_you_pick() {
    let rig = rig();
    let project = rig.project(false);
    let thread = rig.start(&project, false).id;
    rig.finish(&thread, "Fix the login page", "Done");
    let task = save(&rig, &[("to", "fresh"), ("thread", &thread)]);
    assert_eq!(run(&rig, &task), thread);
    let told = texts(&rig.detail(&thread));
    assert_eq!(told[2..], ["New session", "Look for news"]);
    let last = until("the prompt", || {
        rig.prompts().into_iter().find(|p| p.contains("Look for news"))
    });
    assert!(!last.contains("login"), "{last}");
    assert!(
        rig.act(
            "schedule.save",
            &[("name", "x"), ("prompt", "x"), ("to", "one"), ("thread", "gone")]
        )
        .is_err()
    );
}

#[test]
fn a_run_with_nothing_to_say_settles_its_thread() {
    let rig = rig();
    let task = save(&rig, &[("to", "one")]);
    let id = run(&rig, &task);
    silence(&rig, &id);
    let thread = now(&rig, &id);
    assert!(thread.settled && !thread.unread && thread.news(Status::Working).is_none());
    run(&rig, &task);
    rig.finish(&id, "Look for news", "Rain");
    assert!(!now(&rig, &id).settled);
    rig.call(ThreadCall::Pin {
        thread: id.clone(),
        pinned: true,
    });
    run(&rig, &task);
    silence(&rig, &id);
    assert!(!now(&rig, &id).settled);
}

#[test]
fn a_silent_answer_to_a_person_does_not_settle() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    silence(&rig, &id);
    let thread = now(&rig, &id);
    assert!(!thread.settled && thread.news(Status::Working).is_some());
}
