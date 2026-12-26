use shed_ui_core::{Block, Glyph, Outcome, Page, Row, fmt};

use super::{Args, Doors, done, empty, sure, unknown};
use crate::hub::Hub;
use crate::{Error, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("widgets", |hub, _| Ok(hub.widgets_page()))],
    acts: &[("widgets", |hub, verb, args| hub.widgets_act(verb, args))],
};

impl Hub {
    pub(super) fn widgets_page(&self) -> Page {
        let world = self.world();
        let row = |board: &shed_ui_core::Board| {
            let mut row =
                Row::new(Glyph::Phone, &board.title).about(format!("Written {}", fmt::ago(now(), board.written)));
            if world.thread(&board.thread).is_ok() {
                row.thread = Some(board.thread.clone());
            }
            let question = "Delete this widget? It goes from every Home Screen too.";
            Block::from(row.act(sure("Delete", "widgets.remove", question).arg("id", &board.id)))
        };
        let mut blocks: Vec<Block> = world.boards().unwrap_or_default().iter().map(row).collect();
        if blocks.is_empty() {
            blocks.push(empty(
                "None yet. Ask an agent for one, such as “a widget with my open pull requests”",
            ));
        }
        Page {
            title: "Widgets".into(),
            about: "Agents make them. Put them on your Home Screen with the iPhone app.".into(),
            blocks,
            ..Page::default()
        }
    }

    pub(super) fn widgets_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        if verb != "remove" {
            return unknown();
        }
        self.remove_board(args.need("id")?)?;
        Ok(done("Deleted"))
    }
}
