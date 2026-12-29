use std::sync::Arc;

use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Block, PageCall, Tone};
use shed_ui_forge::fit::Unfit;
use shed_ui_service::{Hub, Reading};

use crate::rig::{kept, opened, rig, rows};

#[test]
fn a_failed_call_is_in_the_log_and_programs_can_be_seen() {
    let rig = rig();
    assert!(
        rig.session
            .call(PageCall::Show {
                place: "nowhere".into()
            })
            .is_err()
    );
    let log = rig.page("log/bad");
    assert_eq!(rows(&log)[0].title, "page: There is no such page");
    assert!(rig.act("health.clear", &[]).is_ok());
    assert!(matches!(rig.page("log").blocks.as_slice(), [Block::Empty { .. }]));
    assert_eq!(rig.page("tasks").back.as_deref(), Some("diagnostics"));
    assert!(rig.act("health.end", &[("pid", "1"), ("name", "launchd")]).is_err());
}

#[test]
fn what_the_computer_runs_short_of_comes_first_with_what_helps() {
    let rig = rig();
    let check = json!([{"check": "socket", "status": "fail", "detail": "It is slow"}]);
    rig.shed.answer(Method::Doctor, check);
    let calm = Reading {
        disk: Some(900_000_000_000),
        ..Reading::default()
    };
    rig.hub.feel(Reading {
        memory: Some(3.),
        pressed: true,
        disk: Some(1_000_000_000),
        load: Some(9.),
        git: Some(Unfit {
            why: "Git cannot be started".into(),
            said: "no tools at /some/folder".into(),
        }),
        ..Reading::default()
    });
    let page = rig.page("diagnostics");
    let first = rows(&page);
    let told: Vec<_> = first
        .iter()
        .take(4)
        .map(|r| (r.title.as_str(), r.place.as_deref()))
        .collect();
    let short = [
        ("Low on memory", Some("tasks")),
        ("Almost out of disk space", Some("storage")),
        ("Git does not work here", Some("source")),
        ("socket", None),
    ];
    assert_eq!(told, short);
    assert!(first[..3].iter().all(|r| r.tone == Tone::Bad), "{first:?}");
    assert!(first[1].about.contains("1.0 GB left") && first[1].about.contains("Clear old files"));
    assert!(first.iter().all(|r| r.title != "Nothing is wrong"));
    let raw = |row: &shed_ui_core::Row| row.about.contains("/some/folder");
    let details = page
        .blocks
        .iter()
        .position(|b| matches!(b, Block::Section { title, .. } if title == "Details"));
    let said = page
        .blocks
        .iter()
        .position(|b| matches!(b, Block::Row(row) if raw(row)));
    assert!(said > details && details.is_some(), "{page:?}");
    let strains = rig.hub.snapshot().strains;
    assert!(
        strains.len() == 3 && strains.iter().all(|s| !s.about.contains('/')),
        "{strains:?}"
    );
    for place in short.iter().filter_map(|(_, place)| *place) {
        assert_eq!(rig.page(place).place, place);
    }
    rig.hub.feel(calm);
    rig.shed.answer(Method::Doctor, json!([]));
    assert_eq!(rows(&rig.page("diagnostics"))[0].title, "Nothing is wrong");
}

#[test]
fn health_opens_while_shed_cannot_be_reached_and_says_so_first() {
    let rig = rig();
    rig.hub.feel(Reading {
        disk: Some(1_000_000_000),
        ..Reading::default()
    });
    let titles = |page: &shed_ui_core::Page| rows(page).iter().map(|r| r.title.clone()).collect::<Vec<_>>();
    rig.shed
        .fail(Method::Doctor, RpcError::new(ErrorCode::Internal, "no such check"));
    let page = rig.page("diagnostics");
    assert_eq!(
        titles(&page)[..2],
        ["shed could not check itself", "Almost out of disk space"]
    );
    rig.shed.stop();
    let page = rig.page("diagnostics");
    assert_eq!(
        titles(&page)[..2],
        ["shed cannot be reached", "Almost out of disk space"]
    );
    let (first, tone) = (&rows(&page)[0].about, rows(&page)[0].tone);
    assert!(first.contains("shed serve") && !first.contains('/'), "{first}");
    assert_eq!(tone, Tone::Bad);
    let all = titles(&page);
    assert!(
        all.contains(&"Why shed did not answer".into()) && all.contains(&"Log".into()),
        "{all:?}"
    );
    assert!(!all.contains(&"Nothing is wrong".into()));
}

#[test]
fn a_computer_that_is_only_busy_warns_nobody_and_fills_no_log() {
    let rig = rig();
    rig.shed.answer(Method::Doctor, json!([]));
    let feel = |load, disk| {
        rig.hub.feel(Reading {
            load: Some(load),
            disk: Some(disk),
            ..Reading::default()
        });
    };
    for _ in 0..20 {
        feel(9., 900_000_000_000);
        assert_eq!(rig.hub.snapshot().strains, Vec::new());
        feel(1., 900_000_000_000);
    }
    let page = rig.page("diagnostics");
    assert_eq!(rows(&page)[0].title, "Nothing is wrong");
    let busy = rows(&page).into_iter().find(|r| r.title == "Busy").unwrap();
    assert_eq!((busy.tone, busy.place.as_deref()), (Tone::Plain, Some("tasks")));
    feel(9., 1_000_000_000);
    let log = rig.page("log/bad");
    let bad = rows(&log).into_iter().filter(|r| r.tone == Tone::Bad);
    let bad: Vec<_> = bad.map(|r| r.title.as_str()).collect();
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].starts_with("Almost out of disk space"));
    let all = rig.page("log");
    assert!(rows(&all).iter().all(|r| !r.title.contains("overloaded")));
}

#[test]
fn a_busy_time_is_told_once_when_it_is_over_also_after_a_restart() {
    let rig = rig();
    rig.shed.answer(Method::MachineLs, json!([]));
    let feel = |hub: &Hub, load, minute: u64| {
        let load = Some(load);
        hub.feel_at(
            Reading {
                load,
                ..Reading::default()
            },
            minute * 60,
        );
    };
    let told = |hub: &Arc<Hub>| -> Vec<String> {
        let log = hub.page("log").unwrap();
        let all = rows(&log).into_iter().map(|r| r.title.clone());
        all.filter(|t| t.contains("overloaded")).collect()
    };
    let busy = |page: &shed_ui_core::Page| rows(page)[0].tags.iter().any(|t| t.text == "Busy");
    for minute in 100..105 {
        feel(&rig.hub, 9., minute);
    }
    assert!(busy(&rig.page("machines")));
    let next = opened(&rig.shed, &kept(&rig), 1).unwrap();
    assert_eq!(told(&next), [""; 0]);
    for minute in 106..=113 {
        feel(&next, 1., minute);
    }
    assert_eq!(told(&next), [""; 0]);
    for minute in 114..140 {
        feel(&next, 1., minute);
    }
    let said = "The computer was overloaded for 4m 0s, with up to 9 tasks waiting for each processor";
    assert_eq!(told(&next), [said]);
    let last = opened(&rig.shed, &next.config.data, 1).unwrap();
    feel(&last, 1., 141);
    assert_eq!(told(&last).len(), 1);
}
