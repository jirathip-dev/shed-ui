use std::sync::Arc;

use serde_json::{Value, json};

use super::{Tool, text};
use crate::Error;
use crate::control::{Kind, NOTE};
use crate::hub::Hub;
use crate::now;

const MANY: usize = 300;

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "control_note",
        about: "Keep what you must not forget when your session starts over. It takes the place of the note before, so \
                write all of it. The person's orders and what is open come by themselves.",
        takes: || json!({"note": {"type": "string", "description": "At most 4000 characters. Empty: no note"}}),
        needs: &[],
        run: |hub, own, given| {
            let note: String = text(given, "note").chars().take(NOTE).collect();
            hub.world().change_charge(own, |c| c.write(note))?;
            Ok("Kept".into())
        },
    },
    Tool {
        name: "control_hear",
        about: "Choose which news of other threads you get, out of those the person lets you have.",
        takes: || {
            json!({
                "events": {"type": "array", "items": {"type": "string", "enum": Kind::ALL.map(|(_, id, _)| id)},
                    "description": "The news you want. Left out: as before"},
                "mute": {"type": "array", "items": {"type": "string"},
                    "description": "The ids of all threads you want no news of. Left out: as before"},
            })
        },
        needs: &[],
        run: hear,
    },
    Tool {
        name: "open_now",
        about: "Read what is open: which threads need the person and why, which work, and what was done today.",
        takes: || {
            json!({"skip": {"type": "integer", "minimum": 0,
                "description": "How many of each kind to leave out from the top, to read on in a long list"}})
        },
        needs: &[],
        run: |hub, own, given| {
            let skip = given.get("skip").and_then(Value::as_u64);
            let skip = skip.map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX));
            let world = hub.world();
            world.charged(own)?;
            Ok(world.open_now(own, now(), (skip, MANY)))
        },
    },
];

fn list(given: &Value, key: &str) -> Option<Vec<String>> {
    let all = given.get(key)?.as_array()?.iter();
    Some(all.filter_map(|v| v.as_str().map(str::to_owned)).collect())
}

fn hear(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let mut world = hub.world();
    let muted = list(given, "mute");
    muted.iter().flatten().try_for_each(|id| world.thread(id).map(drop))?;
    world.change_charge(own, |charge| {
        if let Some(events) = list(given, "events") {
            charge.wants = Some(events.iter().filter_map(|id| Kind::named(id)).collect());
        }
        if let Some(muted) = muted {
            charge.muted = muted.into_iter().collect();
        }
    })?;
    let may = &world.ledger.wishes.news;
    let charge = world.ledger.charge.clone().unwrap_or_default();
    let wants = |kind: Kind| may.contains(&kind) && charge.wants.as_ref().is_none_or(|w| w.contains(&kind));
    let hears = Kind::ALL.iter().filter(|(kind, ..)| wants(*kind));
    let hears: Vec<&str> = hears.map(|(_, id, _)| *id).collect();
    Ok(format!(
        "You hear of: {}. Threads you hear nothing of: {}",
        hears.join(", "),
        charge.muted.len()
    ))
}
