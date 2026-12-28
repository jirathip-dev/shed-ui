use shed_ui_core::Page;

use super::{Doors, empty};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("widgets", |_, _| Ok(moved()))],
    acts: &[],
};

fn moved() -> Page {
    Page {
        title: "Widgets".into(),
        blocks: vec![empty(
            "The cards of your agents are on Home now. Update this app to see them there.",
        )],
        ..Page::default()
    }
}
