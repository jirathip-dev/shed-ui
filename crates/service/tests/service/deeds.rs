use std::path::Path;

use serde_json::json;
use shed_ui_core::deed::MOMENT;
use shed_ui_core::{Deed, Event, Stand, Status, Thread, ThreadCall};
use shed_ui_service::now;

use crate::late::{handed, late_message};
use crate::over::{begins, tell};
use crate::own::Agent;
use crate::rig::{Rig, kept, rig, serve, until};
use crate::sites::{on_github, use_claude};

const LATER: u64 = 100 * MOMENT;

fn begin(rig: &Rig, id: &str, prompt: &str) {
    handed(rig, id, prompt.lines().last().unwrap());
    rig.emit(id, json!({"event": "turn", "prompt": prompt, "agent": []}));
    until("the turn", || (of(rig, id).status == Status::Working).then_some(()));
}

fn of(rig: &Rig, id: &str) -> Thread {
    let mut all = rig.hub.snapshot().threads.into_iter();
    all.find(|t| t.id == id).unwrap()
}

fn does(rig: &Rig, id: &str) -> Option<Deed> {
    of(rig, id).doing.map(|d| d.deed)
}

fn step(rig: &Rig, id: &str, call: &str, (kind, command, status): (&str, &str, &str)) {
    let step = json!({"event": "tool_call", "id": call, "title": call, "kind": kind, "status": status,
        "raw_input": {"command": command}});
    rig.emit(id, step);
    let shown =
        |b: &shed_ui_core::Body| matches!(b, shed_ui_core::Body::Tool(t) if t.call == call && t.status == status);
    until("the step", || {
        let items = rig.session.store().details.get(id)?.items.clone();
        items.iter().any(|i| shown(&i.body)).then_some(())
    });
}

fn goes_on(rig: &Rig, id: &str, call: &str, kind: &str) {
    step(rig, id, call, (kind, "", "in_progress"));
    rig.hub.mind_deeds(now() + LATER);
}

fn busy(rig: &Rig) -> String {
    let id = rig.start(&rig.project(false), false).id;
    begin(rig, &id, "Fix the login page");
    id
}

fn told(events: &mut tokio::sync::broadcast::Receiver<(u64, Event)>) -> Vec<Option<Deed>> {
    let mut out = Vec::new();
    while let Ok((_, event)) = events.try_recv() {
        if let Event::Thread { thread } = event {
            out.push(thread.doing.map(|d| d.deed));
        }
    }
    out
}

#[test]
fn the_word_changes_after_a_moment_and_only_then_is_there_an_event() {
    let rig = rig();
    let id = busy(&rig);
    assert_eq!(does(&rig, &id), Some(Deed::Working));
    let mut events = rig.hub.listen();
    step(&rig, &id, "a", ("edit", "", "completed"));
    step(&rig, &id, "b", ("edit", "", "in_progress"));
    rig.hub.mind_deeds(now());
    assert_eq!(told(&mut events), []);
    rig.hub.mind_deeds(now() + LATER);
    assert_eq!(told(&mut events), [Some(Deed::Writing)]);
    step(&rig, &id, "b", ("edit", "", "completed"));
    step(&rig, &id, "c", ("read", "", "completed"));
    rig.hub.mind_deeds(now() + LATER);
    step(&rig, &id, "d", ("edit", "", "completed"));
    rig.hub.mind_deeds(now() + LATER);
    assert_eq!(told(&mut events), []);
    step(&rig, &id, "e", ("execute", "cd a && cargo test", "in_progress"));
    rig.hub.mind_deeds(now() + LATER);
    assert_eq!(told(&mut events), [Some(Deed::Testing)]);
    let shown = || rig.session.store().thread(&id).and_then(|t| t.doing);
    until("the list", || shown().filter(|d| d.deed == Deed::Testing));
}

#[test]
fn a_turn_that_waits_ends_or_fails_says_so_at_once_and_goes_on_after_the_answer() {
    let rig = rig();
    let id = busy(&rig);
    goes_on(&rig, &id, "a", "edit");
    assert_eq!(does(&rig, &id), Some(Deed::Writing));
    rig.emit(
        &id,
        json!({"event": "approval_request", "id": "7", "tool": "ls", "options": []}),
    );
    let waits = until("the wait", || {
        Some(of(&rig, &id)).filter(|t| t.status == Status::Approval)
    });
    assert_eq!((waits.stand().0.word(), waits.doing), ("Needs you", None));
    assert!(
        waits
            .stood
            .is_some_and(|at| at >= waits.working_since.unwrap() && at <= now())
    );
    rig.emit(&id, json!({"event": "approved", "id": "7", "option": "allow-once"}));
    let on = until("the answer", || {
        Some(of(&rig, &id)).filter(|t| t.status == Status::Working)
    });
    assert_eq!(on.stand().0.word(), "Writing");
    rig.emit(
        &id,
        json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
    );
    let done = until("the end", || Some(of(&rig, &id)).filter(|t| t.status == Status::Idle));
    assert_eq!((done.stand().0.word(), done.doing), ("Done", None));
    rig.hub.send(&id, "Again", Vec::new()).unwrap();
    begin(&rig, &id, "Again");
    assert_eq!(does(&rig, &id), Some(Deed::Working));
    goes_on(&rig, &id, "b", "read");
    assert_eq!(does(&rig, &id), Some(Deed::Reading));
    rig.emit(&id, json!({"event": "exited", "code": 1}));
    let failed = until("the failure", || {
        Some(of(&rig, &id)).filter(|t| t.status == Status::Failed)
    });
    assert_eq!((failed.stand().0.word(), failed.doing), ("Failed", None));
}

#[test]
fn a_project_names_its_own_tests_and_the_word_survives_a_restart() {
    let rig = rig();
    let project = rig.project(false);
    std::fs::write(
        Path::new(&project.path).join("shed-ui.json"),
        r#"{"tests": ["./tools/verify", " "]}"#,
    )
    .unwrap();
    let id = rig.start(&project, false).id;
    begin(&rig, &id, "Fix the login page");
    step(&rig, &id, "a", ("execute", "A=1 tools/verify all", "in_progress"));
    rig.hub.mind_deeds(now() + LATER);
    let before = of(&rig, &id).doing.unwrap();
    assert_eq!(before.deed, Deed::Testing);
    let page = rig.page(&format!("project/{}", project.id));
    assert!(serde_json::to_string(&page).unwrap().contains("./tools/verify"));
    let (hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
    let again = || session.store().thread(&id).and_then(|t| t.doing);
    assert_eq!(again(), Some(before));
    hub.mind_deeds(now() + LATER);
    assert_eq!(again(), Some(before));
}

#[test]
fn a_helper_that_reads_what_its_parent_wrote_makes_that_a_review() {
    let rig = rig();
    let id = busy(&rig);
    let helper = |run: usize, given: serde_json::Value| {
        let (fine, said) = Agent::of(&rig, &id).call("delegate", &given);
        assert!(fine, "{said}");
        let helper = said.rsplit(' ').next().unwrap().to_owned();
        rig.call(ThreadCall::Open { thread: helper.clone() });
        until("its prompt", || (rig.prompts().len() > run).then_some(()));
        begin(&rig, &helper, given["prompt"].as_str().unwrap());
        helper
    };
    let ends = |helper: &str| {
        rig.emit(
            helper,
            json!({"event": "reply", "text": "Fine", "stop_reason": "end_turn"}),
        );
        until("its end", || (of(&rig, helper).status == Status::Idle).then_some(()));
    };
    let early = helper(1, json!({"prompt": "Look around", "wait": false}));
    goes_on(&rig, &early, "r", "read");
    assert_eq!(does(&rig, &early), Some(Deed::Reading));
    assert_eq!(does(&rig, &id), Some(Deed::Working));
    ends(&early);

    goes_on(&rig, &id, "a", "edit");
    goes_on(&rig, &id, "b", "other");
    assert_eq!(does(&rig, &id), Some(Deed::Working));
    let second = helper(2, json!({"prompt": "Look at it", "wait": false}));
    assert_eq!(does(&rig, &id), Some(Deed::Working));
    goes_on(&rig, &second, "r", "read");
    assert_eq!(does(&rig, &second), Some(Deed::Reviewing));
    assert_eq!(does(&rig, &id), Some(Deed::Reviewing));
    goes_on(&rig, &second, "w", "edit");
    assert_eq!(does(&rig, &second), Some(Deed::Writing));
    assert_eq!(does(&rig, &id), Some(Deed::Working));
    ends(&second);

    let third = helper(3, json!({"prompt": "Judge it", "wait": false, "review": true}));
    rig.hub.mind_deeds(now());
    assert_eq!(does(&rig, &third), Some(Deed::Reviewing));
    assert_eq!(does(&rig, &id), Some(Deed::Reviewing));
    ends(&third);
    until("the parent again", || {
        (does(&rig, &id) == Some(Deed::Working)).then_some(())
    });
}

#[test]
fn a_thread_on_a_pull_request_reviews_it_until_it_changes_files() {
    let rig = rig();
    use_claude(&rig);
    let project = on_github(&rig);
    let at = [("project", project.id.as_str()), ("number", "7"), ("text", "Go")];
    let id = rig.act("pull.thread", &at).unwrap().thread.unwrap();
    rig.call(ThreadCall::Open { thread: id.clone() });
    let prompt = until("the prompt", || rig.prompts().first().cloned());
    begin(&rig, &id, &prompt);
    assert_eq!(does(&rig, &id), Some(Deed::Reviewing));
    goes_on(&rig, &id, "a", "read");
    assert_eq!(does(&rig, &id), Some(Deed::Reviewing));
    step(&rig, &id, "t", ("execute", "cargo test", "in_progress"));
    rig.hub.mind_deeds(now() + LATER);
    assert_eq!(does(&rig, &id), Some(Deed::Testing));
    goes_on(&rig, &id, "b", "edit");
    assert_eq!(does(&rig, &id), Some(Deed::Writing));
    goes_on(&rig, &id, "c", "read");
    assert_eq!(does(&rig, &id), Some(Deed::Reading));
}

#[test]
fn a_message_that_came_too_late_begins_a_turn_with_nothing_of_the_last_one() {
    let rig = rig();
    let (id, steer) = late_message(&rig);
    step(&rig, &id, "a", ("execute", "cargo test", "in_progress"));
    rig.hub.mind_deeds(now() + LATER);
    tell(
        &rig,
        &id,
        json!({"event": "steer", "prompt": "Use the new form", "id": steer, "outcome": "new_turn"}),
    );
    assert_eq!(does(&rig, &id), Some(Deed::Testing));
    begins(&rig, &id, "Use the new form");
    let new = of(&rig, &id);
    assert_eq!(new.stand(), (Stand::Working, new.working_since.unwrap()));
    assert!(new.doing.is_some_and(|d| d.before.is_none()));
}

#[test]
fn streamed_text_looks_at_no_thread_and_a_step_only_at_those_it_concerns() {
    let rig = rig();
    let id = busy(&rig);
    for _ in 0..5 {
        rig.start(&rig.project(false), false);
    }
    let agent = Agent::of(&rig, &id);
    let judge = json!({"prompt": "Judge it", "wait": false, "review": true});
    let helper = agent.call("delegate", &judge).1.rsplit(' ').next().unwrap().to_owned();
    rig.call(ThreadCall::Open { thread: helper.clone() });
    begin(&rig, &helper, "Judge it");
    assert_eq!(does(&rig, &id), Some(Deed::Reviewing));
    let looks = || rig.hub.world().looks;
    let before = looks();
    for n in 0..50 {
        rig.emit(&id, json!({"event": "text", "text": format!("{n} ")}));
    }
    until("the text", || {
        let items = rig.detail(&id).items;
        let ends =
            |b: &shed_ui_core::Body| matches!(b, shed_ui_core::Body::Assistant { text } if text.ends_with("49 "));
        items.iter().any(|i| ends(&i.body)).then_some(())
    });
    assert_eq!(looks(), before);
    step(&rig, &id, "a", ("read", "", "completed"));
    assert_eq!(looks(), before + 1);
    assert_eq!(rig.hub.world().live(&id).unwrap().reviewers.len(), 1);
    rig.emit(
        &helper,
        json!({"event": "reply", "text": "Fine", "stop_reason": "end_turn"}),
    );
    until("the parent again", || {
        (does(&rig, &id) == Some(Deed::Working)).then_some(())
    });
}
