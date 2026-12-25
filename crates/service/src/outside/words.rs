use serde_json::{Value, json};
use shed_ui_forge::{many, text};

use super::cli::{Door, Line, say};
use crate::{Error, fail};

fn read(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| Value::from(text))
}

fn rows(door: &Door, line: &Line, list: &str, one: &str, other: &str) -> Result<u8, Error> {
    let told = door.call("workflows", &json!({}))?;
    let all = many(&told, list).iter().map(|v| (text(v, one), text(v, other)));
    let all = all.filter(|(_, b)| !b.is_empty());
    let all: Vec<String> = all.map(|(a, b)| format!("{a} {b}")).collect();
    say(line, &told, &all.join("\n"))?;
    Ok(0)
}

/// The commands for workflow files.
pub fn workflow(door: &Door, line: &Line) -> Result<u8, Error> {
    let whole = |told: &Value| text(told, "/content/0/text");
    let run = || line.word(2, "the run");
    let (tool, given) = match line.word(1, "what to do")? {
        "start" => {
            let mut given = json!({"name": line.word(2, "the workflow")?, "given": read(line.get("--input"))});
            if let (true, Some(given)) = (line.on("--key"), given.as_object_mut()) {
                given.insert("key".into(), json!(line.get("--key")));
            }
            ("workflow_start", given)
        }
        "list" => {
            let given = json!({"status": line.get("--status"), "tag": line.get("--tag"),
                "subject": line.get("--subject")});
            ("workflows", given)
        }
        "questions" => return rows(door, line, "/structuredContent/questions", "/run", "/step"),
        "hooks" => return rows(door, line, "/structuredContent/files", "/name", "/hook"),
        "show" => ("workflow_show", json!({"run": run()?})),
        "resume" => ("workflow_resume", json!({"run": run()?})),
        "cancel" => (
            "workflow_cancel",
            json!({"run": run()?, "reason": line.get("--reason")}),
        ),
        "withdraw" => (
            "workflow_answer",
            json!({"run": run()?, "step": line.word(3, "the question")?}),
        ),
        "answer" => {
            let (step, answer) = (line.word(3, "the question")?, line.word(4, "the answer")?);
            (
                "workflow_answer",
                json!({"run": run()?, "step": step, "answer": answer, "reason": line.get("--reason")}),
            )
        }
        "signal" => {
            let value = line.words.get(4).map_or(Value::Null, |t| read(t));
            let given = json!({"name": line.word(2, "the workflow")?, "channel": line.word(3, "the channel")?,
                "value": value});
            ("workflow_signal", given)
        }
        "store" => match line.words.get(2) {
            None => ("workflow_store", json!({})),
            Some(key) => (
                "workflow_store",
                json!({"key": key, "value": read(line.word(3, "the value")?)}),
            ),
        },
        verb => return fail(format!("There is no workflow {verb}. See shed-ui-service --help")),
    };
    let told = door.call(tool, &given)?;
    say(line, &told, &whole(&told))?;
    Ok(0)
}
