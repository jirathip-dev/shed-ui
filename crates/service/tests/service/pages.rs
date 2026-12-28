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
    assert!(menu::find("").iter().all(|f| f.place != "widgets"));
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
    for found in menu::find("") {
        let read = rig.page(found.place);
        assert!(!read.title.is_empty() && !read.blocks.is_empty(), "{}", found.place);
        assert_eq!(read.place, found.place);
        let beside = menu::beside(found.place);
        if !beside.is_empty() {
            let on: Vec<_> = read.tabs.iter().filter(|t| t.on).map(|t| t.place.as_str()).collect();
            assert_eq!((read.tabs.len(), on), (beside.len(), vec![found.place]));
        }
        assert_eq!(read.back.as_deref(), menu::above(found.place), "{}", found.place);
    }
    let more = rig.page("more");
    let listed: Vec<_> = rows(&more).iter().map(|r| r.place.clone().unwrap()).collect();
    assert!(menu::MORE.iter().map(|s| s.place).eq(listed.iter().map(String::as_str)));
    assert!(rows(&more).iter().all(|r| !r.about.is_empty()));
    assert!(
        rig.session
            .call(PageCall::Show {
                place: "nowhere".into()
            })
            .is_err()
    );
}

#[test]
fn addresses_and_folders_stand_behind_details() {
    let rig = rig();
    rig.gh("echo gh version 2");
    let project = rig.project(true);
    let twin = rig.dir.path().join("elsewhere/repo");
    for method in [
        Method::AccountLs,
        Method::AccountUsage,
        Method::Doctor,
        Method::SecretLs,
        Method::MachineLs,
    ] {
        rig.shed.answer(method, json!([]));
    }
    let own = rig.dir.path().display().to_string();
    let technical = |text: &str| text.contains(&own) || text.contains("127.0.0.1") || text.contains("op://");
    let words = |block: &Block| match block {
        Block::Section { title, about } => format!("{title} {about}"),
        Block::Row(row) => format!("{} {} {}", row.title, row.about, row.side),
        Block::Code { text } | Block::Markdown { text } | Block::Empty { text } => text.clone(),
        _ => String::new(),
    };
    let mut kept = 0;
    let detail = format!("project/{}", project.id);
    for place in menu::find("").iter().map(|f| f.place).chain([detail.as_str(), "log"]) {
        let page = rig.page(place);
        assert!(!technical(&page.about), "{place}: {}", page.about);
        let split = page
            .blocks
            .iter()
            .position(|b| matches!(b, Block::Section { title, .. } if title == "Details"));
        let (first, more) = page.blocks.split_at(split.unwrap_or(page.blocks.len()));
        for block in first {
            assert!(!technical(&words(block)), "{place}: {}", words(block));
        }
        kept += more.iter().filter(|b| technical(&words(b))).count();
    }
    assert!(kept > 4, "{kept}");
    std::fs::create_dir_all(&twin).unwrap();
    rig.act("project.add", &[("path", &twin.display().to_string())])
        .unwrap();
    let page = rig.page("projects");
    assert!(
        rows(&page)
            .iter()
            .take(2)
            .all(|r| r.title == "repo" && technical(&r.about)),
        "{page:?}"
    );
}
