use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_forge::{Forge, Step, Words, many, number, text as said};

use super::{Tool, text};
use crate::hub::Hub;
use crate::{Error, fail};

const WHICH: &str = "Its number or its link";

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "issues",
        about: "List the issues of this thread's project.",
        takes: || json!({"kind": {"type": "string", "enum": ["open", "assigned", "mine", "closed"]}}),
        needs: &[],
        run: list,
    },
    Tool {
        name: "issue_read",
        about: "Read an issue with its comments.",
        takes: || json!({"issue": {"type": "string", "description": WHICH}}),
        needs: &["issue"],
        run: read,
    },
    Tool {
        name: "issue_new",
        about: "Open an issue in this thread's project. Only when the person asks for it.",
        takes: || {
            json!({
                "title": {"type": "string"},
                "body": {"type": "string", "description": "Markdown"},
            })
        },
        needs: &["title"],
        run: open,
    },
    Tool {
        name: "issue_comment",
        about: "Comment on an issue. Only when the person asks for it.",
        takes: || {
            json!({
                "issue": {"type": "string", "description": WHICH},
                "text": {"type": "string", "description": "Markdown"},
            })
        },
        needs: &["issue", "text"],
        run: |hub, own, given| {
            let (forge, number) = hub.issue_for(own, given)?;
            forge.tend(number, Step::Comment(words(given, "text")?))?;
            Ok(format!("Commented on #{number}"))
        },
    },
    Tool {
        name: "issue_edit",
        about: "Change the title or the description of an issue. Only when the person asks for it.",
        takes: || {
            json!({
                "issue": {"type": "string", "description": WHICH},
                "title": {"type": "string"},
                "body": {"type": "string", "description": "Markdown. It replaces the whole description"},
            })
        },
        needs: &["issue"],
        run: |hub, own, given| {
            let (forge, number) = hub.issue_for(own, given)?;
            let (title, body) = changed(given, || Ok(forge.issue(number)?))?;
            let body = body.as_deref();
            forge.tend(number, Step::Edit(Words { title: &title, body }))?;
            Ok(format!("Changed #{number}"))
        },
    },
    Tool {
        name: "issue_move",
        about: "Close an issue or open it again. Only when the person asks for it.",
        takes: || {
            json!({
                "issue": {"type": "string", "description": WHICH},
                "state": {"type": "string", "enum": ["close", "reopen"]},
            })
        },
        needs: &["issue", "state"],
        run: |hub, own, given| {
            let (forge, number) = hub.issue_for(own, given)?;
            let (step, done) = match words(given, "state")? {
                "close" => (Step::Close, "Closed"),
                "reopen" => (Step::Reopen, "Opened again:"),
                _ => return fail("An issue is only closed or opened again: say close or reopen"),
            };
            forge.tend(number, step)?;
            Ok(format!("{done} #{number}"))
        },
    },
];

/// The title to keep or give, and the text when a new one is given.
pub fn changed(given: &Value, read: impl FnOnce() -> Result<Value, Error>) -> Result<(String, Option<String>), Error> {
    let body = given.get("body").and_then(Value::as_str).map(str::to_owned);
    match text(given, "title") {
        "" if body.is_none() => fail("Give a title or a body"),
        "" => Ok((said(&read()?, "/title"), body)),
        title => Ok((title.to_owned(), body)),
    }
}

/// A text the agent has to give.
pub fn words<'a>(given: &'a Value, key: &str) -> Result<&'a str, Error> {
    match text(given, key) {
        "" => fail(format!("Give {key}")),
        said => Ok(said),
    }
}

fn labels(issue: &Value) -> String {
    let names: Vec<String> = many(issue, "/labels").iter().map(|l| said(l, "/name")).collect();
    names.join(", ")
}

fn list(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let project = hub.project_id_of(own)?;
    let kind = Some(text(given, "kind")).filter(|k| !k.is_empty()).unwrap_or("open");
    let forge = hub.forge_at(Path::new(&hub.project_at(&project)?.path))?;
    let mut out = String::new();
    for issue in forge.issues(kind)? {
        let (number, title) = (number(&issue, "/number"), said(&issue, "/title"));
        writeln!(out, "- #{number} {title} [{}]", labels(&issue))?;
    }
    if out.is_empty() {
        out.push_str("There are none");
    }
    Ok(out)
}

fn read(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let (forge, number) = hub.issue_for(own, given)?;
    let issue = forge.issue(number)?;
    let mut out = format!(
        "#{number} {}\n{}\nBy {}, {} [{}]\n\n{}\n",
        said(&issue, "/title"),
        said(&issue, "/url"),
        said(&issue, "/author/login"),
        said(&issue, "/state").to_lowercase(),
        labels(&issue),
        said(&issue, "/body")
    );
    for note in many(&issue, "/comments") {
        let (who, body) = (said(note, "/author/login"), said(note, "/body"));
        write!(out, "\n--- {who}, {}\n{body}\n", said(note, "/createdAt"))?;
    }
    Ok(out)
}

fn open(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let project = hub.project_id_of(own)?;
    let forge = hub.forge_at(Path::new(&hub.project_at(&project)?.path))?;
    let number = forge.report(words(given, "title")?, text(given, "body"))?;
    Ok(format!("Opened #{number}: {}", said(&forge.issue(number)?, "/url")))
}

impl Hub {
    pub(super) fn project_id_of(&self, thread: &str) -> Result<String, Error> {
        let project = self.world().thread(thread)?.project.clone();
        project.ok_or_else(|| Error("This thread belongs to no project".into()))
    }

    fn issue_for(&self, thread: &str, given: &Value) -> Result<(Box<dyn Forge>, u64), Error> {
        let project = self.world().thread(thread)?.project.clone();
        self.issue_of(&project.unwrap_or_default(), words(given, "issue")?)
    }
}
