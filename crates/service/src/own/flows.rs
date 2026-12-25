use std::fmt::Write as _;
use std::sync::Arc;

use serde_json::{Value, json};

use super::{Tool, text};
use crate::Error;
use crate::hub::Hub;

const GUIDE: &str = include_str!("../../../../docs/workflows.md");

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "workflow_result",
        about: "Give a workflow the result it asked this thread for. Only when a prompt told you to.",
        takes: || json!({"result": {"description": "As the JSON schema in the prompt says"}}),
        needs: &["result"],
        run: |hub, own, given| {
            let result = given.get("result").cloned().unwrap_or_default();
            let read = result.as_str().and_then(|t| serde_json::from_str::<Value>(t).ok());
            let first = hub.take_result(own, &result);
            match (first, read) {
                (Err(_), Some(read)) => hub.take_result(own, &read)?,
                (first, _) => first?,
            }
            Ok("Taken. End your turn now".into())
        },
    },
    Tool {
        name: "workflow_guide",
        about: "How to write a workflow file for shed-ui: durable steps in TypeScript, with agents, questions and \
                triggers. Read it before you write or change one.",
        takes: || json!({}),
        needs: &[],
        run: |hub, _, _| Ok(format!("The folder is {}\n\n{GUIDE}", hub.flow_folder().display())),
    },
    Tool {
        name: "workflows",
        about: "List the workflow files, whether each can be read, and their latest runs.",
        takes: || json!({}),
        needs: &[],
        run: |hub, _, _| hub.told_flows(),
    },
    Tool {
        name: "workflow_start",
        about: "Start a workflow file. Only when the person asks for it.",
        takes: || {
            json!({"name": {"type": "string"}, "given": {"description": "What it takes"},
                "key": {"type": "string", "description": "The same key starts it once"}})
        },
        needs: &["name"],
        run: |hub, _, given| {
            let key = Some(text(given, "key").to_owned()).filter(|k| !k.is_empty());
            let with = given.get("given").cloned().unwrap_or_default();
            let id = hub.start_flow(text(given, "name"), with, key, None)?;
            Ok(format!("Started as run {id}"))
        },
    },
];

impl Hub {
    /// The workflow files and their latest runs, in words.
    pub fn told_flows(self: &Arc<Self>) -> Result<String, Error> {
        if !self.flows_on() {
            return Ok("Workflow files are off. The person can turn them on under Workflows".into());
        }
        let mut out = String::from("Files:\n");
        for script in self.scripts() {
            let how = script.error.or(script.about).unwrap_or_default();
            writeln!(out, "- {}: {how}", script.name)?;
        }
        out.push_str("\nRuns:\n");
        for run in self.flows().iter().take(30) {
            let state = if run.asks > 0 {
                json!("asks the person")
            } else {
                json!(run.state)
            };
            let state = state.as_str().unwrap_or_default().to_owned();
            writeln!(out, "- {}: {} ({}, {state}) {}", run.id, run.title, run.name, run.why)?;
        }
        Ok(out)
    }
}
