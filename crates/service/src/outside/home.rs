use serde_json::{Value, json};

use super::Level;
use super::tools::{Said, Tool};
use crate::home::{Writer, takes, takes_back};
use crate::now;
use crate::own::{card_takes, cards, made, text};

fn said(text: impl Into<String>, data: Value) -> Said {
    Said {
        text: text.into(),
        data,
    }
}

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "home",
        about: "Read Home, the first screen of the person: what went wrong or needs them, what runs, what is done \
                today, and what agents and apps wrote there.",
        takes: || json!({}),
        needs: &[],
        level: Level::Read,
        run: |hub, _, _| {
            let home = json!(hub.world().home(now()).unwrap_or_default());
            Ok(said(serde_json::to_string_pretty(&home)?, home))
        },
    },
    Tool {
        name: "home_write",
        about: "Write on Home, the first screen of the person: a headline, a few words under a thread, or an entry \
                for work outside shed-ui that went wrong or is done. It is shown as plain text with this app's \
                name, and ends by itself.",
        takes,
        needs: &[],
        level: Level::Ask,
        run: |hub, who, given| {
            let may = |_: &str| who.reach(hub, given).map(|t| t.id);
            let told = hub.write_home(&Writer::app(who), given, may)?;
            Ok(said(told, json!({})))
        },
    },
    Tool {
        name: "home_take_back",
        about: "Take back what this app wrote on Home before it ends by itself.",
        takes: takes_back,
        needs: &[],
        level: Level::Ask,
        run: |hub, who, given| {
            let may = |_: &str| who.reach(hub, given).map(|t| t.id);
            hub.unwrite_home(Some(&Writer::app(who)), given, may)?;
            Ok(said("Gone", json!({})))
        },
    },
    Tool {
        name: "widgets",
        about: "Read the cards on Home, with what the person ticked and counted since.",
        takes: || json!({}),
        needs: &[],
        level: Level::Read,
        run: |hub, _, _| Ok(said(cards(hub)?, json!({"cards": hub.world().boards()?}))),
    },
    Tool {
        name: "widget_save",
        about: "Make a card for Home, or write one of this app again. The person can put it on the Home Screen of \
                their phone. A button can only open a web page.",
        takes: card_takes,
        needs: &["title", "parts"],
        level: Level::Ask,
        run: |hub, who, given| {
            let board = hub.save_board(made("", given)?, &Writer::app(who))?;
            Ok(said(format!("Saved as {}", board.id), json!({"id": board.id})))
        },
    },
    Tool {
        name: "widget_remove",
        about: "Delete a card this app made.",
        takes: || json!({"id": {"type": "string"}}),
        needs: &["id"],
        level: Level::Ask,
        run: |hub, who, given| {
            hub.remove_board(text(given, "id"), Some(&Writer::app(who)))?;
            Ok(said("Removed", json!({})))
        },
    },
];
