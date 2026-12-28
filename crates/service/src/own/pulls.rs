use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_core::place::parted;
use shed_ui_forge::{Can, Forge, Merge, Move, Words, many, number, number_in, text as said};

use super::issues::{changed, words};
use super::{Tool, flag, text};
use crate::hub::Hub;
use crate::pages::moves::{ask_for, asked, still};
use crate::{Error, fail};

const WHICH: &str = "Its number in this thread's project, or its link. Without it, this thread's own one";
const LONG: usize = 60_000;

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "pulls",
        about: "List the pull requests of this thread's project.",
        takes: || json!({"kind": {"type": "string", "enum": ["open", "review", "mine", "merged", "closed"]}}),
        needs: &[],
        run: list,
    },
    Tool {
        name: "pull_read",
        about: "Read a pull request: what it says, its checks and what people wrote, or its change.",
        takes: || {
            json!({
                "pull": {"type": "string", "description": WHICH},
                "change": {"type": "boolean", "description": "Give the change itself instead of the conversation"},
            })
        },
        needs: &[],
        run: read,
    },
    Tool {
        name: "pull_open",
        about: "Push this thread's branch and open a pull request for it. Commit first. Only when the person asks for it.",
        takes: || json!({"title": {"type": "string"}, "body": {"type": "string", "description": "Markdown"}}),
        needs: &["title"],
        run: |hub, own, given| hub.open_pull(own, words(given, "title")?, text(given, "body")),
    },
    Tool {
        name: "pull_comment",
        about: "Comment on a pull request. Only when the person asks for it.",
        takes: || {
            json!({
                "pull": {"type": "string", "description": WHICH},
                "text": {"type": "string", "description": "Markdown"},
            })
        },
        needs: &["text"],
        run: |hub, own, given| {
            let (forge, number) = hub.pull_for(own, given)?;
            forge.change(number, Move::Comment(words(given, "text")?))?;
            Ok(format!("Commented on #{number}"))
        },
    },
    Tool {
        name: "pull_edit",
        about: "Change a pull request: its title, its description, who should review it, or its state. Only when the \
                person asks for it.",
        takes: || {
            json!({
                "pull": {"type": "string", "description": WHICH},
                "title": {"type": "string"},
                "body": {"type": "string", "description": "Markdown. It replaces the whole description"},
                "reviewers": {"type": "array", "items": {"type": "string"}, "description": "Everybody it should wait for"},
                "state": {"type": "string", "enum": ["ready", "update", "close", "reopen"],
                    "description": "update brings the target branch into it"},
            })
        },
        needs: &[],
        run: edit,
    },
    Tool {
        name: "pull_merge",
        about: "Merge a pull request. Only when the person asks for exactly that. Read it first: this is refused when \
                commits were pushed after the head you give.",
        takes: || {
            json!({
                "pull": {"type": "string", "description": WHICH},
                "head": {"type": "string", "description": "The head that pull_read gave"},
                "how": {"type": "string", "description": "One of the ways that pull_read gave"},
                "delete": {"type": "boolean", "description": "Delete the branch afterwards"},
            })
        },
        needs: &["head"],
        run: merge,
    },
    Tool {
        name: "watch_pull_request",
        about: "Watch this thread's pull request, or stop watching it. A message wakes you when a check fails, when all \
            checks pass, when somebody else comments or reviews, when it conflicts, and when it is merged or closed. \
            Use it when the person asks you to watch a pull request or to see it through. Push first, then end your \
            turn; never wait for checks in a loop.",
        takes: || {
            json!({
                "watch": {"type": "boolean"},
                "link": {"type": "string", "description": "The pull request, when this thread is not tied to it yet"},
            })
        },
        needs: &["watch"],
        run: |hub, own, given| {
            let on = flag(given, "watch").unwrap_or(true);
            let link = text(given, "link");
            if !link.is_empty() {
                if number_in(link).is_none() || !link.starts_with("https://") {
                    return fail("Give the pull request's whole link");
                }
                let place = hub.place_of(link).unwrap_or_default();
                let repo = place.split('/').nth(1).and_then(|p| parted(p).1);
                hub.edit(own, |r| {
                    if let Some(repo) = repo {
                        r.pulls.insert(repo, link.to_owned());
                    }
                    if r.thread.pull_request.as_deref() != Some(link) {
                        (r.thread.pull_request, r.thread.pull_state) = (Some(link.to_owned()), None);
                    }
                })?;
            }
            hub.watch(own, on)?;
            Ok(if on {
                "You will hear when something happens. End your turn now".into()
            } else {
                "It is no longer watched".into()
            })
        },
    },
];

fn list(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let project = hub.project_at(&hub.project_id_of(own)?)?;
    let kind = Some(text(given, "kind")).filter(|k| !k.is_empty()).unwrap_or("open");
    let mut out = String::new();
    for pull in hub.forge_at(Path::new(&project.path))?.pulls(kind)? {
        let (title, from) = (said(&pull, "/title"), said(&pull, "/headRefName"));
        writeln!(out, "- #{} {title} [{from}]", number(&pull, "/number"))?;
    }
    if out.is_empty() {
        out.push_str("There are none");
    }
    Ok(out)
}

fn shortened(mut text: String) -> String {
    if let Some((end, _)) = text.char_indices().nth(LONG) {
        text.truncate(end);
        text.push_str("\n\n(The rest is left out. Read the files in the checkout)");
    }
    text
}

fn about(pull: &Value, forge: &dyn Forge) -> Result<String, Error> {
    let part = |at: &str| said(pull, at);
    let mut out = format!(
        "#{} {}\n{}\nBy {}, {}, {} into {}\nHead: {}\n",
        number(pull, "/number"),
        part("/title"),
        part("/url"),
        part("/author/login"),
        part("/state").to_lowercase(),
        part("/headRefName"),
        part("/baseRefName"),
        part("/headRefOid"),
    );
    let ways: Vec<&str> = forge.ways().iter().map(|(id, _)| *id).collect();
    let more = [
        ("Review", part("/reviewDecision").to_lowercase().replace('_', " ")),
        ("Waits for", asked(pull).join(", ")),
        ("Merging", part("/mergeable").to_lowercase()),
        ("Ways to merge", ways.join(", ")),
    ];
    for (name, what) in more.iter().filter(|(_, what)| !what.is_empty()) {
        writeln!(out, "{name}: {what}")?;
    }
    for check in many(pull, "/statusCheckRollup") {
        let [name, state] =
            [["/name", "/context"], ["/conclusion", "/state"]].map(|at| at.map(|a| said(check, a)).concat());
        let state = if state.is_empty() {
            "running".to_owned()
        } else {
            state.to_lowercase()
        };
        writeln!(out, "Check {name}: {state}")?;
    }
    Ok(out)
}

fn read(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let (forge, at) = hub.pull_for(own, given)?;
    if flag(given, "change") == Some(true) {
        return Ok(shortened(forge.diff(at)?));
    }
    let pull = forge.pull(at)?;
    let mut out = about(&pull, forge.as_ref())?;
    write!(out, "\n{}\n", said(&pull, "/body"))?;
    for note in many(&pull, "/comments").iter().chain(many(&pull, "/reviews")) {
        let (who, body) = (said(note, "/author/login"), said(note, "/body"));
        let state = said(note, "/state").to_lowercase().replace('_', " ");
        if !(body.is_empty() && state.is_empty()) {
            write!(out, "\n--- {who} {state}\n{body}\n")?;
        }
    }
    for note in forge.remarks(at).unwrap_or_default() {
        let (who, body) = (said(&note, "/author/login"), said(&note, "/body"));
        let place = format!("{}:{}", said(&note, "/path"), number(&note, "/line"));
        write!(out, "\n--- {who} on {place}\n{body}\n")?;
    }
    Ok(shortened(out))
}

fn edit(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let (forge, at) = hub.pull_for(own, given)?;
    let mut done = Vec::new();
    if given.get("title").is_some() || given.get("body").is_some() {
        let (title, body) = changed(given, || Ok(forge.pull(at)?))?;
        let body = body.as_deref();
        forge.change(at, Move::Edit(Words { title: &title, body }))?;
        done.push("the text");
    }
    if let Some(names) = given.get("reviewers").and_then(Value::as_array) {
        let names: Vec<String> = names.iter().filter_map(|n| Some(n.as_str()?.to_owned())).collect();
        ask_for(forge.as_ref(), at, &names)?;
        done.push("the reviewers");
    }
    let step = match text(given, "state") {
        "" => None,
        "ready" => Some(Move::Ready),
        "update" => Some(Move::Update),
        "close" => Some(Move::Close),
        "reopen" => Some(Move::Reopen),
        other => return fail(format!("There is no state {other}")),
    };
    if let Some(step) = step {
        forge.change(at, step)?;
        done.push("the state");
    }
    if done.is_empty() {
        return fail("Give what to change");
    }
    Ok(format!("Changed {} of #{at}", done.join(" and ")))
}

fn merge(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let (forge, at) = hub.pull_for(own, given)?;
    let head = words(given, "head")?;
    still(forge.as_ref(), at, head)?;
    let ways = forge.ways();
    let how = match text(given, "how") {
        "" => ways.first().map_or("", |(id, _)| *id),
        how if ways.iter().any(|(id, _)| *id == how) => how,
        how => return fail(format!("{} does not merge by {how}", forge.name())),
    };
    let delete = flag(given, "delete") == Some(true);
    if delete && !forge.can().contains(&Can::Drop) {
        return fail(format!(
            "{} does not delete the branch. Merge without that",
            forge.name()
        ));
    }
    let merge = Merge {
        how,
        delete,
        auto: false,
        guarded: false,
        head: Some(head),
        said: hub.merges_say(),
    };
    forge.change(at, Move::Merge(merge))?;
    Ok(format!("Merged #{at}"))
}

impl Hub {
    fn pull_for(&self, own: &str, given: &Value) -> Result<(Box<dyn Forge>, u64), Error> {
        let thread = self.world().thread(own)?.clone();
        let named = text(given, "pull");
        let link = if named.is_empty() {
            thread.pull_request.unwrap_or_default()
        } else {
            named.to_owned()
        };
        let Some(number) = number_in(link.trim_start_matches('#')) else {
            return fail("Say which pull request: its number or its link");
        };
        let project = if link.contains("://") {
            let place = self.place_of(&link);
            let id = place
                .as_deref()
                .and_then(|p| p.strip_prefix("pull/")?.split('/').next());
            id.map(str::to_owned)
                .ok_or_else(|| Error("That link belongs to no project here".into()))?
        } else {
            self.project_id_of(own)?
        };
        let project = self.project_at(&project)?;
        Ok((self.forge_at(Path::new(&project.path))?, number))
    }
}
