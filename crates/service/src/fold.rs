use std::path::PathBuf;

use serde_json::Value;
use shed_client::proto::{AcpSession, AcpUsage, ApprovalOption, EventKind};
use shed_ui_core::store::place;
use shed_ui_core::{Approval, Body, Choice, Edit, Item, Step, Tool, fmt};

const LIMITED: &str = "rate_limited";

/// What one shed event did to a thread.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Item(Item),
    Delta(u64, String),
    Approval(Option<Approval>),
    Working,
    Resumed,
    Ended { failed: bool, limited: bool },
    Session(Box<AcpSession>),
    Mode(String),
    Usage(AcpUsage),
}

/// A thread's timeline, grown one shed event at a time.
#[derive(Debug, Clone, Default)]
pub struct Fold {
    pub items: Vec<Item>,
    pub next: u64,
    pub turn_at: Option<u64>,
    /// The prompt already shown because this service sent it.
    pub sent: Option<String>,
    /// The entry of the last prompt this service sent.
    pub said: Option<u64>,
    streaming: Option<u64>,
    unanswered: usize,
}

impl Fold {
    pub fn new(items: Vec<Item>, turn_at: Option<u64>) -> Self {
        let next = items.last().map_or(1, |i| i.id + 1);
        let of_turn = items
            .iter()
            .rev()
            .take_while(|i| !matches!(i.body, Body::TurnEnd { .. }));
        let prompts = of_turn.filter(|i| matches!(i.body, Body::User { .. })).count();
        Self {
            items,
            next,
            turn_at,
            sent: None,
            said: None,
            streaming: None,
            unanswered: if turn_at.is_some() { prompts } else { 0 },
        }
    }

    /// Whether a message is still growing, so the timeline is not saved yet.
    pub const fn growing(&self) -> bool {
        self.streaming.is_some()
    }

    pub fn add(&mut self, at: u64, body: Body) -> Change {
        let item = Item {
            id: self.next,
            at,
            body,
        };
        self.next += 1;
        self.items.push(item.clone());
        Change::Item(item)
    }

    fn close(&mut self, out: &mut Vec<Change>) {
        out.extend(self.pause().map(Change::Item));
    }

    /// End the message that is growing, so that another entry can follow it.
    pub fn pause(&mut self) -> Option<Item> {
        let id = self.streaming.take()?;
        self.items.iter().rfind(|i| i.id == id).cloned()
    }

    pub fn apply(&mut self, kind: &EventKind, now: u64) -> Vec<Change> {
        let mut out = Vec::new();
        match kind {
            EventKind::Text {
                text,
                parent_call: None,
            } => self.text(text, now, &mut out),
            EventKind::Turn { prompt, .. } => self.begun(prompt, now, &mut out),
            EventKind::ToolCall { .. } => {
                self.close(&mut out);
                self.tool(kind, now, &mut out);
            }
            EventKind::Plan {
                entries,
                parent_call: None,
            } => {
                self.close(&mut out);
                self.plan(entries, now, &mut out);
            }
            EventKind::ApprovalRequest {
                id,
                tool,
                options,
                call,
                ..
            } => {
                self.close(&mut out);
                out.push(Change::Approval(Some(asked(id, tool, options, call.as_ref()))));
            }
            EventKind::Approved { .. } => out.extend([Change::Approval(None), Change::Resumed]),
            EventKind::State(r) if r.state == "done" && self.unanswered > 0 => {
                self.unanswered = 1;
                self.reply("", "end_turn", now, &mut out);
            }
            EventKind::Reply { text, stop_reason } => self.reply(text, stop_reason, now, &mut out),
            EventKind::Session(s) => out.push(Change::Session(s.clone())),
            EventKind::Mode { mode } => out.push(Change::Mode(mode.clone())),
            EventKind::Usage(u) => out.push(Change::Usage(u.clone())),
            EventKind::Exited { code } => self.gone(code.filter(|c| *c != 0), now, &mut out),
            EventKind::State(r) if r.state == "error" && self.turn_at.is_some() => {
                self.broke(r.note.as_deref(), now, &mut out);
            }
            EventKind::Killed => self.gone(None, now, &mut out),
            EventKind::Account {
                account,
                was: Some(was),
                why,
            } => self.moved(account, was, why, now, &mut out),
            _ => {}
        }
        out
    }

    fn begun(&mut self, prompt: &str, now: u64, out: &mut Vec<Change>) {
        self.close(out);
        if self.sent.take().is_none_or(|sent| sent.trim() != prompt.trim()) {
            let (text, files) = (prompt.to_owned(), Vec::new());
            out.push(self.add(now, Body::User { text, files }));
        }
        if self.unanswered == 0 {
            self.turn_at = Some(now);
        }
        self.unanswered += 1;
        out.push(Change::Working);
    }

    fn moved(&mut self, to: &str, was: &str, why: &str, now: u64, out: &mut Vec<Change>) {
        self.close(out);
        let text = format!("Switched account from {was} to {to}: {why}");
        out.push(self.add(now, Body::Note { text }));
    }

    fn broke(&mut self, note: Option<&str>, now: u64, out: &mut Vec<Change>) {
        self.close(out);
        let text = note.unwrap_or("The agent reported an error").to_owned();
        out.push(self.add(now, Body::Note { text }));
        self.finish("error", now, out);
        out.extend([
            Change::Approval(None),
            Change::Ended {
                failed: true,
                limited: false,
            },
        ]);
    }

    fn text(&mut self, text: &str, now: u64, out: &mut Vec<Change>) {
        if let Some(id) = self.streaming
            && let Some(Item {
                body: Body::Assistant { text: have },
                ..
            }) = self.items.iter_mut().rfind(|i| i.id == id)
        {
            have.push_str(text);
            out.push(Change::Delta(id, text.to_owned()));
            return;
        }
        self.streaming = Some(self.next);
        out.push(self.add(now, Body::Assistant { text: text.to_owned() }));
    }

    /// Whether nothing came back for the last prompt but tool calls.
    pub fn silent(&self) -> bool {
        let told = |i: &Item| match &i.body {
            Body::Assistant { text } => !text.trim().is_empty(),
            Body::Tool(_) | Body::Plan { .. } | Body::TurnEnd { .. } => false,
            _ => true,
        };
        let since = |i: &&Item| !matches!(i.body, Body::User { .. });
        !self.items.iter().rev().take_while(since).any(told)
    }

    fn reply(&mut self, text: &str, reason: &str, now: u64, out: &mut Vec<Change>) {
        self.close(out);
        if self.unanswered > 1 {
            self.unanswered -= 1;
            return;
        }
        let said = self
            .items
            .iter()
            .rev()
            .take_while(|i| !matches!(i.body, Body::User { .. }))
            .any(|i| matches!(&i.body, Body::Assistant { text } if !text.trim().is_empty()));
        if !said && !text.trim().is_empty() {
            out.push(self.add(now, Body::Assistant { text: text.to_owned() }));
        }
        match reason {
            "end_turn" => {}
            "cancelled" => out.push(self.add(now, Body::Note { text: "Stopped".into() })),
            LIMITED => out.push(self.add(
                now,
                Body::Note {
                    text: "The agent reached its usage limit".into(),
                },
            )),
            other => out.push(self.add(
                now,
                Body::Note {
                    text: format!("Turn ended: {}", other.replace('_', " ")),
                },
            )),
        }
        self.finish(reason, now, out);
        let limited = reason == LIMITED;
        out.extend([Change::Approval(None), Change::Ended { failed: false, limited }]);
    }

    fn finish(&mut self, reason: &str, now: u64, out: &mut Vec<Change>) {
        self.unanswered = 0;
        let secs = now.saturating_sub(self.turn_at.take().unwrap_or(now));
        out.push(self.add(
            now,
            Body::TurnEnd {
                secs,
                reason: reason.to_owned(),
            },
        ));
    }

    /// The agent's process ended; a turn it was on ends with it.
    pub fn gone(&mut self, code: Option<i32>, now: u64, out: &mut Vec<Change>) {
        self.close(out);
        let running = self.turn_at.is_some();
        if let Some(code) = code {
            out.push(self.add(
                now,
                Body::Note {
                    text: format!("The agent exited with status {code}"),
                },
            ));
        } else if running {
            out.push(self.add(
                now,
                Body::Note {
                    text: "The agent stopped before it finished".into(),
                },
            ));
        }
        if running {
            self.finish("stopped", now, out);
        }
        out.extend([
            Change::Approval(None),
            Change::Ended {
                failed: code.is_some(),
                limited: false,
            },
        ]);
    }

    fn plan(&mut self, entries: &[Value], now: u64, out: &mut Vec<Change>) {
        let word = |e: &Value, key: &str| e.get(key).and_then(Value::as_str).map(str::to_owned);
        let steps: Vec<Step> = entries
            .iter()
            .filter_map(|e| {
                Some(Step {
                    text: word(e, "content")?,
                    status: word(e, "status").unwrap_or_default(),
                })
            })
            .collect();
        if steps.is_empty() {
            return;
        }
        let in_turn = |i: &&mut Item| matches!(i.body, Body::Plan { .. } | Body::User { .. });
        if let Some(item) = self.items.iter_mut().rev().find(in_turn)
            && matches!(item.body, Body::Plan { .. })
        {
            item.body = Body::Plan { steps };
            out.push(Change::Item(item.clone()));
            return;
        }
        out.push(self.add(now, Body::Plan { steps }));
    }

    fn known(&self, call: &str, now: u64) -> (u64, u64, Tool) {
        let found = self.items.iter().rev().find_map(|i| match &i.body {
            Body::Tool(t) if t.call == call => Some((i.id, i.at, t.clone())),
            _ => None,
        });
        found.unwrap_or_else(|| {
            let tool = Tool {
                call: call.to_owned(),
                kind: "other".into(),
                ..Tool::default()
            };
            (0, now, tool)
        })
    }

    fn tool(&mut self, event: &EventKind, now: u64, out: &mut Vec<Change>) {
        let EventKind::ToolCall {
            id,
            title,
            status,
            kind,
            locations,
            raw_input,
            parent_call,
            exit_code,
        } = event
        else {
            return;
        };
        let (item_id, at, mut tool) = self.known(id, now);
        if !title.is_empty() {
            tool.title = fmt::tool(title);
        }
        tool.status.clone_from(status);
        if let Some(kind) = kind {
            tool.kind.clone_from(kind);
        }
        if !locations.is_empty() {
            tool.paths = locations.iter().map(|p| p.display().to_string()).collect();
        }
        if let Some(input) = raw_input {
            let text = detail(input);
            if !text.is_empty() {
                tool.detail = text;
            }
            tool.edit = edit(input, locations).or(tool.edit);
        }
        tool.exit = exit_code.or(tool.exit);
        if parent_call.is_some() {
            tool.parent.clone_from(parent_call);
        }
        if item_id == 0 {
            out.push(self.add(at, Body::Tool(tool)));
            return;
        }
        let item = Item {
            id: item_id,
            at,
            body: Body::Tool(tool),
        };
        place(&mut self.items, item.clone());
        out.push(Change::Item(item));
    }
}

fn asked(id: &str, tool: &str, options: &[ApprovalOption], call: Option<&Value>) -> Approval {
    let input = call.and_then(|c| c.get("rawInput").or_else(|| c.get("raw_input")));
    let known = call.and_then(|c| c.get("kind")?.as_str()).is_some_and(|k| k != "other");
    let brief = input.or(call).map_or_default(detail);
    let whole = input.map_or_default(every);
    let choice = |o: &ApprovalOption| Choice {
        id: o.id.clone(),
        name: o.name.clone(),
        kind: o.kind.clone(),
    };
    Approval {
        id: id.to_owned(),
        tool: fmt::tool(tool),
        detail: if whole.is_empty() || (known && !brief.is_empty()) {
            brief
        } else {
            whole
        },
        options: options.iter().map(choice).collect(),
    }
}

fn first<'a>(input: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| input.get(k).and_then(Value::as_str))
}

fn every(input: &Value) -> String {
    let plain = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_owned);
    let lines: Vec<String> = match input.as_object() {
        Some(fields) if fields.len() == 1 => fields.values().map(plain).collect(),
        Some(fields) => fields.iter().map(|(k, v)| format!("{k}: {}", plain(v))).collect(),
        None => return String::new(),
    };
    lines.join("\n").chars().take(4_000).collect()
}

fn detail(input: &Value) -> String {
    if let Some(text) = first(
        input,
        &[
            "command",
            "CommandLine",
            "pattern",
            "query",
            "url",
            "file_path",
            "path",
            "prompt",
        ],
    ) {
        return text.chars().take(4_000).collect();
    }
    if let Some(words) = input.get("command").and_then(Value::as_array) {
        return words.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ");
    }
    String::new()
}

fn edit(input: &Value, locations: &[PathBuf]) -> Option<Edit> {
    let after = first(input, &["new_string", "new_str", "newText", "content"])?;
    let before = first(input, &["old_string", "old_str", "oldText"]);
    let path = first(input, &["file_path", "path"])
        .map(str::to_owned)
        .or_else(|| locations.first().map(|p| p.display().to_string()))?;
    let cap = |t: &str| t.chars().take(40_000).collect::<String>();
    Some(Edit {
        path,
        before: before.map_or_default(cap),
        after: cap(after),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(value: Value) -> EventKind {
        serde_json::from_value(value).unwrap()
    }

    fn say(text: &str) -> EventKind {
        event(json!({"event": "text", "text": text}))
    }

    #[test]
    fn a_turn_becomes_items_and_a_sent_prompt_shows_once() {
        let mut fold = Fold::new(vec![], None);
        fold.sent = Some("go".into());
        fold.add(
            1,
            Body::User {
                text: "go".into(),
                files: Vec::new(),
            },
        );
        fold.apply(&event(json!({"event": "turn", "prompt": "go", "agent": []})), 1);
        fold.apply(&say("He"), 2);
        assert!(fold.growing());
        assert_eq!(fold.apply(&say("llo"), 2), [Change::Delta(2, "llo".into())]);
        fold.apply(
            &event(
                json!({"event": "tool_call", "id": "a", "title": "Edit", "status": "pending", "kind": "edit",
                "raw_input": {"file_path": "x", "old_string": "1", "new_string": "2"}}),
            ),
            3,
        );
        assert!(!fold.growing());
        fold.apply(
            &event(json!({"event": "tool_call", "id": "a", "title": "", "status": "completed"})),
            4,
        );
        let last = fold.apply(
            &event(json!({"event": "reply", "text": "Hello", "stop_reason": "end_turn"})),
            9,
        );
        assert!(last.contains(&Change::Ended {
            failed: false,
            limited: false
        }));
        let kinds: Vec<&Body> = fold.items.iter().map(|i| &i.body).collect();
        assert_eq!(kinds.len(), 4);
        assert_eq!(kinds[1], &Body::Assistant { text: "Hello".into() });
        let Body::Tool(tool) = kinds[2] else { panic!("no tool") };
        assert_eq!((tool.title.as_str(), tool.status.as_str()), ("Edit", "completed"));
        assert_eq!(tool.edit.as_ref().map(|e| e.after.as_str()), Some("2"));
        assert_eq!(
            kinds[3],
            &Body::TurnEnd {
                secs: 8,
                reason: "end_turn".into()
            }
        );
    }

    #[test]
    fn a_request_shows_everything_a_tool_would_get() {
        let shown = |call: Value| asked("1", "t", &[], Some(&call)).detail;
        let both = json!({"kind": "other", "rawInput": {"access": "full", "prompt": "go", "ticks": [1]}});
        assert_eq!(shown(both), "access: full\nprompt: go\nticks: [1]");
        assert_eq!(shown(json!({"kind": "other", "rawInput": {"url": "x"}})), "x");
        assert_eq!(shown(json!({"kind": "other", "rawInput": {}})), "");
        let run = json!({"kind": "execute", "rawInput": {"command": "ls", "description": "List"}});
        assert_eq!(shown(run), "ls");
        assert_eq!(
            shown(json!({"kind": "edit", "rawInput": {"n": 1, "target": "x"}})),
            "n: 1\ntarget: x"
        );
    }

    #[test]
    fn a_turn_with_a_joined_prompt_ends_at_its_last_reply() {
        let turn = |p: &str| event(json!({"event": "turn", "prompt": p, "agent": []}));
        let reply = event(json!({"event": "reply", "text": "One", "stop_reason": "end_turn"}));
        let ended = |out: &[Change]| {
            out.contains(&Change::Ended {
                failed: false,
                limited: false,
            })
        };
        let mut fold = Fold::new(vec![], None);
        fold.apply(&turn("go"), 1);
        fold.apply(&say("One"), 2);
        fold.apply(&turn("and this"), 3);
        assert!(!ended(&fold.apply(&reply, 4)));
        fold.apply(&say("Two"), 5);
        assert!(ended(&fold.apply(&reply, 9)));
        assert_eq!(fold.items.len(), 5);
        assert!(matches!(fold.items[4].body, Body::TurnEnd { secs: 8, .. }));
    }

    #[test]
    fn a_turn_ends_when_the_agent_is_done_though_a_reply_was_missed() {
        let mut fold = Fold::new(vec![], None);
        for prompt in ["go", "and this"] {
            fold.apply(&event(json!({"event": "turn", "prompt": prompt, "agent": []})), 1);
        }
        let mut fold = Fold::new(fold.items, fold.turn_at);
        let done = event(json!({"event": "state", "state": "done"}));
        assert!(fold.apply(&done, 2).contains(&Change::Ended {
            failed: false,
            limited: false
        }));
        assert_eq!(fold.apply(&done, 3), []);
    }

    #[test]
    fn an_agent_that_dies_ends_its_turn() {
        let mut fold = Fold::new(vec![], None);
        fold.apply(&event(json!({"event": "turn", "prompt": "go", "agent": []})), 1);
        let out = fold.apply(&event(json!({"event": "exited", "code": 1})), 5);
        assert!(out.contains(&Change::Ended {
            failed: true,
            limited: false
        }));
        assert!(matches!(fold.items.last().unwrap().body, Body::TurnEnd { secs: 4, .. }));
        let quiet = fold.apply(&event(json!({"event": "exited", "code": 0})), 6);
        assert!(!quiet.iter().any(|c| matches!(c, Change::Item(_))));
    }

    #[test]
    fn a_plan_updates_in_place_within_its_turn_only() {
        let plan = |s: &str| event(json!({"event": "plan", "entries": [{"content": "a", "status": s}]}));
        let turn = event(json!({"event": "turn", "prompt": "p", "agent": []}));
        let mut fold = Fold::new(vec![], None);
        for e in [&turn, &plan("pending"), &plan("completed"), &turn, &plan("pending")] {
            fold.apply(e, 1);
        }
        assert_eq!(
            fold.items
                .iter()
                .filter(|i| matches!(i.body, Body::Plan { .. }))
                .count(),
            2
        );
    }

    #[test]
    fn a_reply_with_no_streamed_text_is_shown_and_a_subagents_text_is_not() {
        let mut fold = Fold::new(vec![], None);
        fold.apply(&event(json!({"event": "text", "text": "inner", "parent_call": "x"})), 1);
        fold.apply(
            &event(json!({"event": "reply", "text": "All", "stop_reason": "end_turn"})),
            1,
        );
        assert_eq!(fold.items[0].body, Body::Assistant { text: "All".into() });
    }
}
