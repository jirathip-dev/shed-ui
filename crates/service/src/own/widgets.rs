use std::fmt::Write as _;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_core::Board;

use super::{Tool, text};
use crate::hub::Hub;
use crate::{Error, now};

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "widget_save",
        about: "Make a widget for the person's phone, or write one again. It shows in this thread too. Only when \
                the person asks for one. It keeps what you wrote until you write it again, so for a widget that \
                stays up to date also schedule a task that calls widgets and then widget_save with its id.",
        takes: || {
            let tone = json!({"type": "string", "enum": ["plain", "good", "warn", "bad", "info"]});
            let word = json!({"type": "string"});
            json!({
                "id": {"type": "string", "description": "The widget to write again"},
                "title": {"type": "string", "description": "Two or three words, to choose it by"},
                "parts": {"type": "array", "minItems": 1, "maxItems": 20, "description":
                    "From the top down, the most important first: a small widget has room for about 3 parts, a \
                     medium one for 4 and a large one for 10. text needs text; fact needs name and value; gauge \
                     needs name and percent; check needs name, and on when it is ticked; count needs name and \
                     count, and the person can change it; button needs name and push",
                    "items": {"type": "object", "required": ["part"], "properties": {
                        "part": {"type": "string", "enum": ["text", "fact", "gauge", "check", "count", "button"]},
                        "text": word, "big": {"type": "boolean"}, "name": word, "value": word,
                        "percent": {"type": "integer", "minimum": 0, "maximum": 100},
                        "about": {"type": "string", "description": "What a gauge's percent stands for, such as 3 of 4"},
                        "on": {"type": "boolean"}, "count": {"type": "integer"}, "tone": tone,
                        "push": {"type": "object", "description":
                            "One of open: a web address, say: a message to this thread, run: a scheduled task's id",
                            "properties": {"open": word, "say": word, "run": word}},
                    }}},
            })
        },
        needs: &["title", "parts"],
        run: save,
    },
    Tool {
        name: "widgets",
        about: "Read the widgets agents made, with what the person ticked and counted since.",
        takes: || json!({}),
        needs: &[],
        run: list,
    },
    Tool {
        name: "widget_remove",
        about: "Delete a widget everywhere. Only when the person asks for it.",
        takes: || json!({"id": {"type": "string"}}),
        needs: &["id"],
        run: |hub, _, given| hub.remove_board(text(given, "id")).map(|()| "Removed".into()),
    },
];

fn save(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let parts = given.get("parts").cloned().unwrap_or_default();
    let board = hub.save_board(Board {
        id: text(given, "id").to_owned(),
        title: text(given, "title").to_owned(),
        thread: own.to_owned(),
        written: now(),
        parts: serde_json::from_value(parts).map_err(|e| Error(format!("One of the parts is not right: {e}")))?,
    })?;
    Ok(format!(
        "Saved as {}. The person sees it in the thread, and can add it to their Home Screen in the iPhone app",
        board.id
    ))
}

fn list(hub: &Arc<Hub>, _: &str, _: &Value) -> Result<String, Error> {
    let mut out = String::new();
    for board in hub.world().boards()? {
        let parts = serde_json::to_string(&board.parts)?;
        writeln!(out, "- {}: {}\n  {parts}", board.id, board.title)?;
    }
    if out.is_empty() {
        out.push_str("There are no widgets");
    }
    Ok(out)
}
