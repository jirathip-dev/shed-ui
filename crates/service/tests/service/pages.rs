use std::path::Path;

use crate::rig::{rig, rows, until};
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_core::{Block, PageCall, menu};

#[test]
fn an_older_app_hears_where_the_widgets_went() {
    let page = rig().page("widgets");
    let [Block::Empty { text }] = &page.blocks[..] else {
        panic!("{page:?}")
    };
    assert!(text.contains("on Home now") && page.actions.is_empty(), "{text}");
    assert!(menu::SETTINGS.iter().all(|s| s.place != "widgets"));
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
