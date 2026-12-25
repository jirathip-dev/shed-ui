use shed_ui_core::{Block, PageCall};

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
