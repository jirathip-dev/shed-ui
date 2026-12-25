use std::sync::Arc;

use serde_json::{Value, json};

use super::tools::{Said, Tool};
use super::{Level, Outsider};
use crate::flows::{Brief, State};
use crate::hub::Hub;
use crate::own::text;
use crate::{Error, fail};

fn run_of() -> Value {
    json!({"run": {"type": "string", "description": "Its id"}})
}

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "workflows",
        about: "List the workflow files of shed-ui and their runs, the newest first.",
        takes: || {
            json!({
                "status": {"type": "string", "enum": ["queued", "running", "paused", "done", "stopped", "cancelled", "asks"]},
                "tag": {"type": "string"},
                "subject": {"type": "string", "description": "A link or an id a run is about"},
                "name": {"type": "string", "description": "Only runs of this file"},
            })
        },
        needs: &[],
        level: Level::Read,
        run: list,
    },
    Tool {
        name: "workflow_show",
        about: "A run of a workflow: its steps, its questions and what it wrote.",
        takes: run_of,
        needs: &["run"],
        level: Level::Read,
        run: |hub, _, given| {
            let flow = hub.flow(text(given, "run"))?;
            let data = serde_json::to_value(&flow)?;
            let words = format!("{data:#}");
            Ok(Said { text: words, data })
        },
    },
    Tool {
        name: "workflow_start",
        about: "Start a workflow file.",
        takes: || {
            json!({"name": {"type": "string"}, "given": {"description": "What it takes"},
                "key": {"type": "string", "description": "The same key starts it once"}})
        },
        needs: &["name"],
        level: Level::Full,
        run: |hub, _, given| {
            let key = Some(text(given, "key").to_owned()).filter(|k| !k.is_empty());
            let with = given.get("given").cloned().unwrap_or_default();
            let run = hub.start_flow(text(given, "name"), with, key, None)?;
            Ok(short(&run, &run))
        },
    },
    Tool {
        name: "workflow_answer",
        about: "Answer a question of a run for the person, or withdraw it when no answer is given.",
        takes: || {
            json!({"run": {"type": "string"}, "step": {"type": "string", "description": "The question's name"},
                "answer": {"type": "string"}, "reason": {"type": "string"}})
        },
        needs: &["run", "step"],
        level: Level::Full,
        run: |hub, _, given| {
            let run = text(given, "run");
            let answer = (text(given, "answer"), text(given, "reason"));
            let answer = Some(answer).filter(|(a, _)| !a.is_empty());
            hub.answer_flow(run, text(given, "step"), answer)?;
            Ok(short("Taken", run))
        },
    },
    Tool {
        name: "workflow_signal",
        about: "Say something to a workflow that waits on a channel. It is kept for 7 days when none listens yet.",
        takes: || json!({"name": {"type": "string"}, "channel": {"type": "string"}, "value": {}}),
        needs: &["name", "channel"],
        level: Level::Full,
        run: |hub, _, given| {
            let value = given.get("value").cloned().unwrap_or_default();
            hub.signal(text(given, "name"), text(given, "channel"), &value)?;
            Ok(short("Sent", ""))
        },
    },
    Tool {
        name: "workflow_resume",
        about: "Go on with a paused run, with its file as it is now.",
        takes: run_of,
        needs: &["run"],
        level: Level::Full,
        run: |hub, _, given| {
            hub.resume_flow(text(given, "run"))?;
            Ok(short("Goes on", text(given, "run")))
        },
    },
    Tool {
        name: "workflow_cancel",
        about: "End a run for good.",
        takes: || json!({"run": {"type": "string", "description": "Its id"}, "reason": {"type": "string"}}),
        needs: &["run"],
        level: Level::Full,
        run: |hub, _, given| {
            hub.cancel_flow(text(given, "run"), text(given, "reason"))?;
            Ok(short("Cancelled", text(given, "run")))
        },
    },
    Tool {
        name: "workflow_store",
        about: "Read what workflows remember between runs, or change one word of it.",
        takes: || json!({"key": {"type": "string"}, "value": {"description": "Left out: only read"}}),
        needs: &[],
        level: Level::Full,
        run: |hub, _, given| {
            if let Some(value) = given.get("value") {
                if text(given, "key").is_empty() {
                    return fail("Name the key");
                }
                hub.keep_word(text(given, "key"), value.clone())?;
            }
            let data: Value = hub.world().db.get("flow-store")?.unwrap_or_else(|| json!({}));
            let words = format!("{data:#}");
            Ok(Said { text: words, data })
        },
    },
];

fn short(said: &str, run: &str) -> Said {
    Said {
        text: said.to_owned(),
        data: json!({"run": run}),
    }
}

fn list(hub: &Arc<Hub>, _: &Outsider, given: &Value) -> Result<Said, Error> {
    let of = |key: &str| Some(text(given, key)).filter(|t| !t.is_empty());
    let fits = |b: &Brief| {
        let state = of("status").is_none_or(|s| match s {
            "asks" => b.asks > 0,
            s => json!(b.state) == json!(s),
        });
        state
            && of("tag").is_none_or(|t| b.tags.iter().any(|k| k == t))
            && of("subject").is_none_or(|s| b.subject.as_deref() == Some(s))
            && of("name").is_none_or(|n| b.name == n)
    };
    let runs: Vec<Brief> = hub.flows().into_iter().filter(fits).take(100).collect();
    let asks: Vec<Value> = runs
        .iter()
        .filter(|b| b.asks > 0 && b.state == State::Running)
        .filter_map(|b| hub.flow(&b.id).ok())
        .flat_map(|f| {
            f.asks()
                .map(|m| json!({"run": f.id, "step": m.name, "asks": m.wants}))
                .collect::<Vec<_>>()
        })
        .collect();
    let files = hub.scripts().into_iter();
    let files: Vec<Value> = files
        .map(|s| {
            let hook = (s.hook == Some(true)).then(|| hub.flow_key(&s.name).ok()).flatten();
            json!({"name": s.name, "about": s.about, "error": s.error, "hook": hook.map(|k| format!("/hook/{k}"))})
        })
        .collect();
    Ok(Said {
        text: hub.told_flows()?,
        data: json!({"files": files, "runs": runs, "questions": asks}),
    })
}
