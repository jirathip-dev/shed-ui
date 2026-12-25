mod claude;
mod codex;
mod take;

pub use take::Place;

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufRead as _, BufReader, Read as _};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::Value;
use shed_ui_core::{Body, Item, fmt};

const DEEP: usize = 4;
const HEAD_LINES: usize = 400;
const HEAD_BYTES: u64 = 8_000_000;
const KEPT: usize = 200;

/// What one line of a session file says.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub session: Option<String>,
    pub cwd: Option<PathBuf>,
    pub named: Option<String>,
    /// It belongs to a helper the agent started.
    pub side: bool,
    pub said: Option<Said>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub me: bool,
    pub text: String,
    pub at: u64,
}

struct Keeper {
    agent: &'static str,
    folder: &'static str,
    read: fn(&Value) -> Line,
}

const KEEPERS: [Keeper; 2] = [
    Keeper {
        agent: "claude-acp",
        folder: ".claude/projects",
        read: claude::read,
    },
    Keeper {
        agent: "codex-acp",
        folder: ".codex/sessions",
        read: codex::read,
    },
];

/// A conversation held outside this app.
#[derive(Clone)]
pub struct Old {
    pub agent: &'static str,
    pub session: String,
    pub cwd: PathBuf,
    pub at: u64,
    file: PathBuf,
    read: fn(&Value) -> Line,
}

/// What was said in one, as a thread keeps it.
#[derive(Debug)]
pub struct Talk {
    pub title: String,
    pub items: Vec<Item>,
}

pub fn when(line: &Value) -> u64 {
    let at = line.get("timestamp").and_then(Value::as_str);
    let at = at.and_then(|t| t.parse::<jiff::Timestamp>().ok());
    at.and_then(|t| u64::try_from(t.as_second()).ok()).unwrap_or(0)
}

fn injected(text: &str) -> bool {
    let tag = text
        .strip_prefix('<')
        .and_then(|t| t.split_once('>'))
        .map(|(tag, _)| tag);
    let tag = tag.and_then(|t| t.split_whitespace().next());
    tag.is_some_and(|t| t.contains(['-', '_']) || t == "INSTRUCTIONS")
        || text.starts_with("# AGENTS.md instructions")
        || text.starts_with("[Request interrupted by user")
}

fn spoken(content: &Value, kinds: &[&str]) -> Option<String> {
    let known = |b: &&Value| {
        b.get("type")
            .and_then(Value::as_str)
            .is_some_and(|t| kinds.contains(&t))
    };
    let parts: Vec<&str> = match content {
        Value::String(text) => vec![text],
        Value::Array(all) => {
            let texts = all.iter().filter(known);
            texts.filter_map(|b| b.get("text")?.as_str()).collect()
        }
        _ => return None,
    };
    let parts = parts.into_iter().map(str::trim);
    let parts: Vec<&str> = parts.filter(|p| !p.is_empty() && !injected(p)).collect();
    Some(parts.join("\n\n")).filter(|t| !t.is_empty())
}

/// The logs under a folder that changed after `since`, outside the folders called `skip`.
pub fn files(at: &Path, since: u64, deep: usize, skip: &str, found: &mut Vec<(u64, PathBuf)>) {
    for entry in std::fs::read_dir(at).into_iter().flatten().flatten() {
        let (path, Ok(meta)) = (entry.path(), entry.metadata()) else {
            continue;
        };
        if meta.is_dir() && deep > 0 && entry.file_name() != skip {
            files(&path, since, deep - 1, skip, found);
        }
        let changed = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        let changed = changed.map_or(0, |d| d.as_secs());
        if meta.is_file() && changed >= since && path.extension().is_some_and(|e| e == "jsonl") {
            found.push((changed, path));
        }
    }
}

fn head(keeper: &Keeper, at: u64, file: PathBuf) -> Option<Old> {
    let start = BufReader::new(File::open(&file).ok()?.take(HEAD_BYTES));
    let (mut session, mut cwd, mut asked) = (None, None, false);
    for line in start.split(b'\n').take(HEAD_LINES) {
        let Ok(value) = serde_json::from_slice(&line.ok()?) else {
            continue;
        };
        let line = (keeper.read)(&value);
        if line.side {
            return None;
        }
        session = session.or(line.session);
        cwd = cwd.or(line.cwd);
        asked |= line.said.is_some_and(|s| s.me);
        if asked && session.is_some() && cwd.is_some() {
            break;
        }
    }
    asked.then_some(())?;
    Some(Old {
        agent: keeper.agent,
        session: session?,
        cwd: cwd?,
        at,
        file,
        read: keeper.read,
    })
}

/// The conversations agents kept under `home` that went on after `since`, newest first.
pub fn recent(home: &Path, since: u64) -> Vec<Old> {
    let mut all = Vec::new();
    for keeper in &KEEPERS {
        let mut found = Vec::new();
        files(&home.join(keeper.folder), since, DEEP, "subagents", &mut found);
        all.extend(found.into_iter().filter_map(|(at, file)| head(keeper, at, file)));
    }
    all.sort_by_key(|o| std::cmp::Reverse(o.at));
    all
}

fn items(first: Option<Said>, last: VecDeque<Said>) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    let mut put = |at, body| {
        let id = u64::try_from(items.len()).map_or(1, |n| n + 1);
        items.push(Item { id, at, body });
    };
    let (mut began, mut ended) = (0, None);
    let end = |secs| Body::TurnEnd {
        secs,
        reason: "end_turn".into(),
    };
    for said in first.into_iter().chain(last) {
        if said.me {
            if let Some(at) = ended.take() {
                put(at, end(at.saturating_sub(began)));
            }
            began = said.at;
            let files = Vec::new();
            put(said.at, Body::User { text: said.text, files });
        } else {
            ended = Some(said.at);
            put(said.at, Body::Assistant { text: said.text });
        }
    }
    if let Some(at) = ended {
        put(at, end(at.saturating_sub(began)));
    }
    items
}

impl Old {
    /// The first question and the latest messages, unless nobody answered.
    pub fn talk(&self) -> Option<Talk> {
        let (mut first, mut last): (Option<Said>, VecDeque<Said>) = (None, VecDeque::new());
        let (mut named, mut answered) = (None, false);
        for line in BufReader::new(File::open(&self.file).ok()?).split(b'\n') {
            let Ok(value) = serde_json::from_slice(&line.ok()?) else {
                continue;
            };
            let line = (self.read)(&value);
            named = line.named.or(named);
            let Some(said) = line.said.filter(|_| !line.side) else {
                continue;
            };
            answered |= !said.me;
            if first.is_none() {
                first = said.me.then_some(said);
                continue;
            }
            last.push_back(said);
            if last.len() >= KEPT {
                last.pop_front();
            }
        }
        let first = first.filter(|_| answered)?;
        let title = fmt::title_from(named.as_deref().unwrap_or(&first.text));
        Some(Talk {
            title,
            items: items(Some(first), last),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn said(line: &Line) -> Option<(bool, &str)> {
        line.said.as_ref().map(|s| (s.me, s.text.as_str()))
    }

    #[test]
    fn claude_lines_give_what_was_said() {
        let read = |content: Value| {
            claude::read(&json!({"type": "user", "sessionId": "s1", "cwd": "/code/shop",
                "timestamp": "2026-01-02T03:04:05.678Z", "message": {"role": "user", "content": content}}))
        };
        let line = read(json!("Fix <b>this</b>"));
        assert_eq!(said(&line), Some((true, "Fix <b>this</b>")));
        assert_eq!(line.said.unwrap().at, 1_767_323_045);
        assert_eq!(line.cwd, Some("/code/shop".into()));
        let parts = json!([{"type": "text", "text": "<system-reminder>x</system-reminder>"},
            {"type": "text", "text": "Go on"}, {"type": "tool_result", "content": "no"}]);
        assert_eq!(said(&read(parts)), Some((true, "Go on")));
        assert_eq!(said(&read(json!("<command-message>a</command-message>"))), None);
        assert_eq!(said(&read(json!([{"type": "tool_result", "content": "no"}]))), None);
        let side = claude::read(&json!({"type": "assistant", "isSidechain": true}));
        assert!(side.side && side.said.is_none());
        let named = claude::read(&json!({"type": "custom-title", "customTitle": "Carts"}));
        assert_eq!(named.named.as_deref(), Some("Carts"));
    }

    #[test]
    fn codex_lines_give_what_was_said() {
        let meta = |source: Value| {
            codex::read(&json!({"type": "session_meta",
                "payload": {"id": "c1", "cwd": "/code/shop", "source": source}}))
        };
        assert_eq!(meta(json!("cli")).session.as_deref(), Some("c1"));
        assert!(!meta(json!("cli")).side && meta(json!({"subagent": "review"})).side);
        let item = |role: &str, kind: &str, text: &str| {
            codex::read(
                &json!({"type": "response_item", "payload": {"type": "message", "role": role,
                "content": [{"type": kind, "text": text}]}}),
            )
        };
        assert_eq!(said(&item("user", "input_text", "Hi")), Some((true, "Hi")));
        assert_eq!(said(&item("assistant", "output_text", "Yes")), Some((false, "Yes")));
        assert_eq!(said(&item("developer", "input_text", "Rules")), None);
        let context = "<environment_context>\n<cwd>/x</cwd></environment_context>";
        assert_eq!(said(&item("user", "input_text", context)), None);
        assert_eq!(
            said(&item("user", "input_text", "# AGENTS.md instructions for /x")),
            None
        );
    }
}
