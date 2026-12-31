use std::fmt::Write as _;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_core::{Access, Arg, fmt};

use super::{Tool, text};
use crate::db::Right;
use crate::hub::Hub;
use crate::pages::Args;
use crate::schedule::ASKS;
use crate::{Error, fail, now};

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "task_save",
        about: "Schedule a prompt that starts a thread by itself, or replace a scheduled task. Only when the person \
                asks for it.",
        takes: || {
            let days = [
                "daily", "weekdays", "every", "once", "day1", "day2", "day3", "day4", "day5", "day6", "day7",
            ];
            json!({
                "id": {"type": "string", "description": "The task to replace"},
                "name": {"type": "string"},
                "prompt": {"type": "string"},
                "when": {"type": "string", "enum": days,
                    "description": "every needs minutes, once needs at, the others need time. day1 is Monday"},
                "time": {"type": "string", "description": "HH:MM on this computer's clock"},
                "minutes": {"type": "integer"},
                "at": {"type": "string", "description": "YYYY-MM-DD HH:MM"},
                "worktree": {"type": "boolean", "description": "Run in a git worktree of its own"},
                "to": {"type": "string", "enum": ["new", "one", "fresh"],
                    "description": "A new thread for every run, one thread that keeps its conversation, or one \
                        thread with a new session each time. A run that ends without any text settles its thread \
                        quietly, so tell the prompt to say nothing when there is nothing to report"},
                "here": {"type": "boolean", "description": "The one thread is this one"},
                "joins": {"type": "boolean", "description": "Join a turn that is running instead of waiting"},
            })
        },
        needs: &["name", "prompt", "when"],
        run: save,
    },
    Tool {
        name: "tasks",
        about: "List the scheduled tasks and when they run.",
        takes: || json!({}),
        needs: &[],
        run: list,
    },
    Tool {
        name: "task_remove",
        about: "Remove a scheduled task. Only when the person asks for it.",
        takes: || json!({"id": {"type": "string"}}),
        needs: &["id"],
        run: |hub, _, given| {
            hub.with_schedules(|all| {
                let count = all.len();
                all.retain(|t| t.id != text(given, "id"));
                if all.len() == count {
                    fail("There is no such task")
                } else {
                    Ok("Removed".into())
                }
            })
        },
    },
];

fn save(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let (me, asks) = {
        let mut world = hub.world();
        let record = &world.live(own)?.record;
        (record.thread.clone(), record.sends_as() == Right::Asks)
    };
    let access = if me.next_access() == Access::Full {
        "full"
    } else {
        "ask"
    };
    let project = me.project.unwrap_or_default();
    let known = [
        "id", "name", "prompt", "when", "time", "minutes", "at", "worktree", "to", "joins",
    ];
    let word = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_owned);
    let mut args: Vec<Arg> = known
        .iter()
        .filter_map(|key| {
            Some(Arg {
                key: (*key).to_owned(),
                value: word(given.get(key)?),
            })
        })
        .collect();
    if given.get("here") == Some(&Value::Bool(true)) {
        let way = args.iter().find(|a| a.key == "to" && a.value == "fresh");
        let way = way.map_or("one", |_| "fresh");
        for (key, value) in [("thread", own), ("to", way)] {
            args.push(Arg {
                key: key.into(),
                value: value.into(),
            });
        }
    }
    for (key, value) in [("project", project.as_str()), ("agent", &me.agent), ("access", access)] {
        args.push(Arg {
            key: key.into(),
            value: value.into(),
        });
    }
    if asks {
        args.push(Arg {
            key: ASKS.into(),
            value: "true".into(),
        });
    }
    hub.save_task(&Args(args))?;
    list(hub, own, given)
}

fn list(hub: &Arc<Hub>, _: &str, _: &Value) -> Result<String, Error> {
    let mut out = String::new();
    for task in hub.schedules() {
        let next = match task.next.filter(|_| task.on) {
            Some(at) => format!("next in {}", fmt::duration(at.saturating_sub(now()))),
            None => "off".into(),
        };
        writeln!(out, "- {}: {} ({}, {next})", task.id, task.name, task.when.words())?;
    }
    if out.is_empty() {
        out.push_str("Nothing is scheduled");
    }
    Ok(out)
}
