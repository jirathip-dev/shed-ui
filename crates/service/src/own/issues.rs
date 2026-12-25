use std::fmt::Write as _;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_forge::{Words, many, number, text as said};

use super::{Tool, flag, text};
use crate::hub::Hub;
use crate::trackers::Issue;
use crate::{Error, fail};

const WHICH: &str = "Its number, its key such as ENG-12, or its link";

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "issues",
        about: "List the issues of this thread's project, from its site and from the trackers it follows.",
        takes: || json!({"kind": {"type": "string", "enum": ["open", "assigned", "mine", "closed"]}}),
        needs: &[],
        run: list,
    },
    Tool {
        name: "issue_read",
        about: "Read an issue with its comments, and the states it can go to.",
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
                "group": {"type": "string", "description": "The key of a followed team or project. Without it the \
                    first one the project follows is used, or else the project's site. \"site\" means the site"},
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
                "customer": {"type": "boolean", "description": "On a service desk: the customer sees it. Off unless \
                    the person asked for a reply to the customer"},
            })
        },
        needs: &["issue", "text"],
        run: |hub, own, given| {
            let issue = hub.issue_for(own, given)?;
            issue.say(words(given, "text")?, flag(given, "customer") == Some(true))?;
            Ok(format!("Commented on {}", issue.called()))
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
            let issue = hub.issue_for(own, given)?;
            let (title, body) = changed(given, || issue.read())?;
            issue.edit(Words {
                title: &title,
                body: body.as_deref(),
            })?;
            Ok(format!("Changed {}", issue.called()))
        },
    },
    Tool {
        name: "issue_move",
        about: "Close an issue, open it again, or move it to another state. Only when the person asks for it.",
        takes: || {
            json!({
                "issue": {"type": "string", "description": WHICH},
                "state": {"type": "string", "description": "close or reopen, or in a tracker the name of a state \
                    that issue_read gave"},
            })
        },
        needs: &["issue", "state"],
        run: |hub, own, given| {
            let issue = hub.issue_for(own, given)?;
            issue.go(words(given, "state")?)?;
            Ok(format!("{}: {}", issue.called(), text(given, "state")))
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

fn called(issue: &Value) -> String {
    match said(issue, "/key") {
        key if key.is_empty() => format!("#{}", number(issue, "/number")),
        key => key,
    }
}

fn labels(issue: &Value) -> String {
    let names: Vec<String> = many(issue, "/labels").iter().map(|l| said(l, "/name")).collect();
    names.join(", ")
}

fn list(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let project = hub.project_id_of(own)?;
    let kind = Some(text(given, "kind")).filter(|k| !k.is_empty()).unwrap_or("open");
    let (mut found, mut asked, mut out) = (Vec::new(), false, String::new());
    if let Some(forge) = hub.forge_of(std::path::Path::new(&hub.project_at(&project)?.path)) {
        asked = true;
        match forge.issues(kind) {
            Ok(issues) => found.extend(issues),
            Err(e) => writeln!(out, "{}: {e}", forge.name())?,
        }
    }
    for (track, group) in hub.tracked(&project) {
        asked = true;
        match track.issues(&group, kind) {
            Ok(issues) => found.extend(issues),
            Err(e) => writeln!(out, "{} {group}: {e}", track.name())?,
        }
    }
    if !asked {
        return fail("This project has no site with issues, and follows no tracker");
    }
    for issue in &found {
        writeln!(out, "- {} {} [{}]", called(issue), said(issue, "/title"), labels(issue))?;
    }
    if out.is_empty() {
        out.push_str("There are none");
    }
    Ok(out)
}

fn read(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let issue = hub.issue_for(own, given)?.read()?;
    let mut out = format!(
        "{} {}\n{}\nBy {}, {} [{}]\n\n{}\n",
        called(&issue),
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
    let moves: Vec<String> = many(&issue, "/moves").iter().map(|m| said(m, "/name")).collect();
    if !moves.is_empty() {
        write!(out, "\nIt can go to: {}\n", moves.join(", "))?;
    }
    Ok(out)
}

fn open(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let project = hub.project_id_of(own)?;
    let first = hub.tracked(&project).into_iter().next().map(|(_, group)| group);
    let group = match text(given, "group") {
        "" => first.unwrap_or_default(),
        "site" => String::new(),
        group => group.to_owned(),
    };
    let made = hub.new_issue(&project, &group, words(given, "title")?, text(given, "body"))?;
    let link = hub.issue_of(&project, &made)?.read()?;
    Ok(format!("Opened {}: {}", called(&link), said(&link, "/url")))
}

impl Hub {
    pub(super) fn project_id_of(&self, thread: &str) -> Result<String, Error> {
        let project = self.world().thread(thread)?.project.clone();
        project.ok_or_else(|| Error("This thread belongs to no project".into()))
    }

    fn issue_for(&self, thread: &str, given: &Value) -> Result<Issue, Error> {
        let project = self.world().thread(thread)?.project.clone();
        self.issue_of(&project.unwrap_or_default(), words(given, "issue")?)
    }
}
