use shed_ui_core::menu::MORE;
use shed_ui_core::{Block, Page, Row, Tone, warning};

use super::{Doors, section};
use crate::hub::Hub;

pub(super) const ENTRY: Doors = Doors {
    shows: &[("more", |hub, _| Ok(hub.more_page()))],
    acts: &[],
};

impl Hub {
    fn more_page(&self) -> Page {
        let warnings = self.world().warnings();
        let mut blocks: Vec<Block> = Vec::new();
        let mut group = "";
        for stop in MORE.iter() {
            if stop.group != group {
                group = stop.group;
                blocks.push(section(group, ""));
            }
            let row = Row::new(stop.glyph, stop.name).to(stop.place);
            let row = match warning::below(stop.place, &warnings) {
                Some(wrong) => row.about(wrong).tone(Tone::Warn),
                None => row.about(stop.about),
            };
            blocks.push(row.into());
        }
        Page {
            title: "More".into(),
            about: "Seldom needed".into(),
            blocks,
            ..Page::default()
        }
    }
}
