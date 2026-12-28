use shed_ui_core::menu::MORE;
use shed_ui_core::{Block, Page, Row};

use super::{Doors, section};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("more", |_, _| Ok(more_page()))],
    acts: &[],
};

fn more_page() -> Page {
    let mut blocks: Vec<Block> = Vec::new();
    let mut group = "";
    for stop in MORE.iter() {
        if stop.group != group {
            group = stop.group;
            blocks.push(section(group, ""));
        }
        blocks.push(Row::new(stop.glyph, stop.name).about(stop.about).to(stop.place).into());
    }
    Page {
        title: "More".into(),
        about: "Seldom needed".into(),
        blocks,
        ..Page::default()
    }
}
