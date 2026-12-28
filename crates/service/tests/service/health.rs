use serde_json::json;
use shed_client::proto::{ErrorCode, Method, RpcError};
use shed_ui_core::{Block, PageCall, Tone};
use shed_ui_forge::fit::Unfit;
use shed_ui_service::Reading;

use crate::rig::{rig, rows};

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
        .take(5)
        .map(|r| (r.title.as_str(), r.place.as_deref()))
        .collect();
    let short = [
        ("Low on memory", Some("tasks")),
        ("Almost out of disk space", Some("storage")),
        ("The computer is overloaded", Some("tasks")),
        ("Git does not work here", Some("source")),
        ("socket", None),
    ];
    assert_eq!(told, short);
    assert!(first[..4].iter().all(|r| r.tone == Tone::Bad), "{first:?}");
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
        strains.len() == 4 && strains.iter().all(|s| !s.about.contains('/')),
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
