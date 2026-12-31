use std::path::PathBuf;

use serde_json::Value;
use shed_client::proto::{ApprovalOption, EventKind};
use shed_ui_core::store::place;
use shed_ui_core::{Approval, Body, Choice, Edit, Item, Tool, fmt};

use super::print::printed;
use super::{Change, Fold};

impl Fold {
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

    pub(super) fn tool(&mut self, event: &EventKind, now: u64, out: &mut Vec<Change>) {
        let EventKind::ToolCall {
            id,
            title,
            status,
            kind,
            locations,
            raw_input,
            parent_call,
            exit_code,
            output,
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
        if let Some(output) = output {
            (tool.output, tool.cut) = (printed(&output.text), output.cut.unwrap_or(0));
        }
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

pub(super) fn asked(id: &str, tool: &str, options: &[ApprovalOption], call: Option<&Value>) -> Approval {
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
        asking: 0,
        id: id.to_owned(),
        tool: fmt::tool(tool),
        detail: if whole.is_empty() || (known && !brief.is_empty()) {
            brief
        } else {
            whole
        },
        options: options.iter().map(choice).collect(),
        questions: None,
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

    #[test]
    fn a_command_keeps_what_it_printed() {
        let mut fold = Fold::new(vec![], None);
        let update = |more: Value| {
            let mut whole =
                json!({"event": "tool_call", "id": "a", "title": "make", "kind": "execute", "status": "failed"});
            whole
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().cloned().unwrap());
            serde_json::from_value::<EventKind>(whole).unwrap()
        };
        fold.apply(
            &update(json!({"exit_code": 2, "output": {"text": "\u{1b}[31mno rule\u{1b}[0m", "cut": 7}})),
            1,
        );
        fold.apply(&update(json!({})), 2);
        let Body::Tool(tool) = &fold.items[0].body else {
            panic!("no tool")
        };
        assert_eq!((tool.output.as_str(), tool.cut, tool.exit), ("no rule", 7, Some(2)));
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
}
