use std::path::Path;

use crate::rig::{rig, rows, until};
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{PageCall, menu};

#[test]
fn a_workflow_goes_on_when_its_agent_is_done_asks_and_uses_the_answer() {
    let rig = rig();
    let project = rig.project(false);
    let steps = "Plan it\n---\nask: Shall I?\n---\nDo {{answer}} after {{last}}\n---\nalso: Write docs";
    let made = rig
        .act(
            "workflow.save",
            &[("name", "Ship"), ("project", &project.id), ("steps", steps)],
        )
        .unwrap();
    let flow = made.place.unwrap().replace("workflow/", "");
    let run = rig.act("workflow.run", &[("id", &flow)]).unwrap().place.unwrap();
    let thread = until("the first step", || {
        rig.session.store().snapshot.threads.first().cloned()
    });
    until("the first prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.finish(&thread.id, "Plan it", "the plan");
    until("the question", || {
        rig.hub.step_runs();
        rig.page(&run)
            .actions
            .iter()
            .any(|a| a.act == "run.answer")
            .then_some(())
    });
    let id = run.replace("run/", "");
    rig.act("run.answer", &[("id", &id), ("answer", "yes")]).unwrap();
    until("both last prompts", || (rig.prompts().len() == 3).then_some(()));
    let sent = rig.prompts().join("\n");
    assert!(
        sent.contains("Do yes after the plan") && sent.contains("Write docs"),
        "{sent}"
    );
    let ids: Vec<String> = rig
        .session
        .store()
        .snapshot
        .threads
        .iter()
        .map(|t| t.id.clone())
        .collect();
    assert_eq!(ids.len(), 2);
    for id in &ids {
        rig.finish(id, "x", "done");
    }
    rig.hub.step_runs();
    assert_eq!(rows(&rig.page(&run))[0].tags[0].text, "Done");
}

#[test]
fn a_scheduled_task_starts_once_when_due_and_waits_for_its_last_thread() {
    let rig = rig();
    let project = rig.project(false);
    let form = [
        ("name", "Tidy"),
        ("project", project.id.as_str()),
        ("prompt", "Tidy up"),
        ("when", "every"),
        ("minutes", "10"),
    ];
    let place = rig.act("schedule.save", &form).unwrap().place.unwrap();
    let now = shed_ui_service::now();
    rig.hub.run_due(now + 60);
    assert_eq!(rig.prompts(), [""; 0]);
    rig.hub.run_due(now + 601);
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.hub.run_due(now + 1_300);
    let runs = || rows(&rig.page(&place)).iter().filter(|r| r.thread.is_some()).count();
    assert_eq!(runs(), 1);
    let thread = until("the thread", || rig.session.store().snapshot.threads.first().cloned());
    assert_eq!(thread.title, "Tidy");
    rig.finish(&thread.id, "Tidy up", "ok");
    rig.hub.run_due(now + 1_300);
    assert_eq!(runs(), 2);
    let alone = [("project", ""), ("name", "Alone")];
    let place = rig
        .act("schedule.save", &[&form[2..], &alone].concat())
        .unwrap()
        .place
        .unwrap();
    rig.act("schedule.run", &[("id", place.strip_prefix("schedule/").unwrap())])
        .unwrap();
    let snapshot = rig.hub.snapshot();
    let own = snapshot.threads.iter().find(|t| t.title == "Alone").unwrap();
    assert!(own.project.is_none() && Path::new(&own.cwd).starts_with(rig.hub.scratch()));
    assert!(
        rig.act("schedule.save", &[&form[..4], &[("minutes", "0")]].concat())
            .is_err()
    );
}

#[test]
fn every_page_the_menus_offer_can_be_read() {
    let rig = rig();
    rig.project(false);
    rig.gh("exit 1");
    for method in [
        Method::AccountLs,
        Method::AccountUsage,
        Method::Doctor,
        Method::SecretLs,
        Method::MachineLs,
    ] {
        rig.shed.answer(method, json!([]));
    }
    for stop in menu::MAIN.iter().chain(menu::SETTINGS.iter()) {
        let read = rig.page(stop.place);
        assert!(!read.title.is_empty() && !read.blocks.is_empty(), "{}", stop.place);
        assert_eq!(read.place, stop.place);
    }
    assert!(
        rig.session
            .call(PageCall::Show {
                place: "nowhere".into()
            })
            .is_err()
    );
}
