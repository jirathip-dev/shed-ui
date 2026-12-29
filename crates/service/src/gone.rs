mod cards;
mod older;
mod options;

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};
use shed_ui_core::{Linked, Thread, Tie};
use shed_ui_forge::text;

use crate::db::Db;
use crate::{Error, now};

pub use cards::Late;
pub use older::{WithHome, as_text, readable, refusal};
pub use options::{no_issue, refuse_act, refuse_tool};

const SECRETS: [&str; 1] = ["trackers"];
const SHARES: &str = "shares";
const TASKS: &str = "schedules";
const UNSWEPT: &str = "unswept";
const HOME: &str = "home";
const TOLD: &str = "control lost, from home";

#[derive(Deserialize)]
struct Told {
    id: String,
    title: String,
    by: Who,
    at: u64,
    until: u64,
}

#[derive(Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct Who {
    name: String,
    thread: Option<String>,
    app: Option<String>,
}

impl Who {
    fn service() -> Self {
        Self {
            name: "shed-ui".into(),
            ..Self::default()
        }
    }
}

/// Turn off the tasks that started a workflow, and delete the secrets that nothing uses, also from the file's free space.
pub fn clear(db: &Db) -> Result<(), Error> {
    turn_tasks_off(db)?;
    for name in SECRETS {
        if db.has(name)? {
            db.set(UNSWEPT, &true)?;
            db.remove(name)?;
        }
    }
    lock_guests_out(db)?;
    if db.has(UNSWEPT)? && db.compact().is_ok() {
        db.remove(UNSWEPT)?;
    }
    Ok(())
}

/// When an older version said on Home that the record of the control thread could not be read, and the person did not take that away, keep that under `lost`. It is told once.
pub fn lost_before(db: &Db, lost: &str) -> Result<(), Error> {
    let Some(home) = db.legible(HOME)? else {
        return Ok(());
    };
    let entries = home
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut entries = entries
        .into_iter()
        .filter_map(|e| serde_json::from_value::<Told>(e).ok());
    let told = entries.find(|e| e.by == Who::service() && e.title == "Control thread" && e.until > now());
    let Some(told) = told else { return Ok(()) };
    let id = json!(told.id);
    if db.legible(TOLD)?.as_ref() == Some(&id) {
        return Ok(());
    }
    let new = [(lost.to_owned(), json!(told.at)), (TOLD.to_owned(), id)];
    db.set_all(&new.into())
}

fn lock_guests_out(db: &Db) -> Result<(), Error> {
    if !db.has(SHARES)? {
        return Ok(());
    }
    let Some(kept) = db.legible(SHARES)? else {
        db.set(UNSWEPT, &true)?;
        return db.remove(SHARES);
    };
    let mut shut = kept.clone();
    forget_secrets(&mut shut);
    if shut == kept {
        return Ok(());
    }
    db.set(UNSWEPT, &true)?;
    db.set(SHARES, &shut)
}

fn forget_secrets(kept: &mut Value) {
    match kept {
        Value::Array(all) => all.iter_mut().for_each(forget_secrets),
        Value::Object(all) => all.iter_mut().for_each(|(name, value)| match name.as_str() {
            "token" | "seat" => *value = Value::Null,
            "hash" => *value = json!(""),
            _ => forget_secrets(value),
        }),
        _ => {}
    }
}

fn turn_tasks_off(db: &Db) -> Result<(), Error> {
    let Some(Value::Array(mut tasks)) = db.legible(TASKS)? else {
        return Ok(());
    };
    let (mut any, mut changed) = (false, BTreeMap::new());
    let ours = tasks
        .iter_mut()
        .filter(|t| t.get("workflow").is_some_and(|w| !w.is_null()));
    for task in ours.filter_map(Value::as_object_mut) {
        let calls = format!("hook/{}", task.get("id").map_or_default(|id| text(id, "")));
        if let Some(Value::Object(mut log)) = db.legible(&calls)? {
            log.insert("waiting".to_owned(), json!({}));
            changed.insert(calls, json!(log));
        }
        let why = "It started a workflow, and workflows were removed. To use it again, edit it and give it a prompt";
        let mut ran = task.get("ran").and_then(Value::as_array).cloned().unwrap_or_default();
        ran.insert(0, json!({"at": now(), "thread": null, "error": why}));
        let new = [
            ("on", json!(false)),
            ("next", Value::Null),
            ("waiting", Value::Null),
            ("prompt", json!("")),
            ("workflow", Value::Null),
            ("ran", json!(ran)),
        ];
        task.extend(new.map(|(name, value)| (name.to_owned(), value)));
        any = true;
    }
    if !any {
        return Ok(());
    }
    changed.insert(TASKS.to_owned(), json!(tasks));
    db.set_all(&changed)
}

/// Make plain links of those that lead to issues of a tracker. Returns whether there was one.
pub fn unlink_trackers(thread: &mut Thread) -> bool {
    let mut any = false;
    for linked in thread.linked.iter_mut().filter(|l| of_tracker(l)) {
        any = true;
        *linked = Linked {
            title: linked.called(),
            link: std::mem::take(&mut linked.link),
            ..Linked::default()
        };
    }
    any
}

fn of_tracker(linked: &Linked) -> bool {
    let place = linked.place.as_deref().and_then(|p| p.strip_prefix("issue/"));
    let key = place.and_then(|p| p.split_once('/')).map(|(_, key)| key);
    linked.kind == Tie::Issue && key.is_some_and(options::is_key)
}
