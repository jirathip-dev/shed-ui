use std::collections::BTreeSet;

use crate::fmt;
use crate::model::{Body, Item, Step, Tool};

/// One row of a thread's screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    User {
        id: u64,
        at: u64,
        text: String,
        files: Vec<String>,
    },
    Assistant {
        id: u64,
        text: String,
    },
    Worked {
        id: u64,
        label: String,
        open: bool,
    },
    Tools {
        id: u64,
        label: String,
        tools: Vec<Tool>,
        open: bool,
        running: bool,
    },
    Plan {
        id: u64,
        steps: Vec<Step>,
    },
    Note {
        id: u64,
        text: String,
    },
}

impl Row {
    /// The entry the row starts at.
    #[must_use]
    pub const fn id(&self) -> u64 {
        match self {
            Self::User { id, .. }
            | Self::Assistant { id, .. }
            | Self::Worked { id, .. }
            | Self::Tools { id, .. }
            | Self::Plan { id, .. }
            | Self::Note { id, .. } => *id,
        }
    }
}

/// Whether a tool call has ended.
#[must_use]
pub fn ended(tool: &Tool) -> bool {
    matches!(tool.status.as_str(), "completed" | "failed" | "cancelled")
}

/// What a group of tool calls did, such as `Read 2 files, ran 1 command`.
#[must_use]
pub fn summary(tools: &[Tool]) -> String {
    let count = |kinds: &[&str]| tools.iter().filter(|t| kinds.contains(&t.kind.as_str())).count();
    let (read, edit) = (count(&["read"]), count(&["edit", "delete", "move"]));
    let (run, search, fetch) = (count(&["execute"]), count(&["search"]), count(&["fetch"]));
    let other = tools.len().saturating_sub(read + edit + run + search + fetch);
    let plural = |n: usize, one: &str, many: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {many}")
        }
    };
    let mut parts = Vec::new();
    let mut add = |n: usize, verb: &str, one: &str, many: &str| {
        if n > 0 {
            parts.push(format!("{verb} {}", plural(n, one, many)));
        }
    };
    add(read, "read", "file", "files");
    add(edit, "edited", "file", "files");
    add(run, "ran", "command", "commands");
    add(search, "made", "search", "searches");
    add(fetch, "fetched", "page", "pages");
    add(other, "used", "tool", "tools");
    let text = parts.join(", ");
    let mut chars = text.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

fn work(items: &[Item], open: &BTreeSet<u64>, live: bool, out: &mut Vec<Row>) {
    let mut group: Vec<Tool> = Vec::new();
    let mut first = 0;
    let close = |group: &mut Vec<Tool>, first: u64, out: &mut Vec<Row>| {
        if group.is_empty() {
            return;
        }
        let tools = std::mem::take(group);
        let running = live && tools.iter().any(|t| !ended(t));
        let label = match tools.as_slice() {
            [one] => one.title.clone(),
            many => summary(many),
        };
        out.push(Row::Tools {
            id: first,
            label,
            tools,
            open: open.contains(&first),
            running,
        });
    };
    for item in items {
        if let Body::Tool(tool) = &item.body {
            if group.is_empty() {
                first = item.id;
            }
            group.push(tool.clone());
            continue;
        }
        if matches!(&item.body, Body::Assistant { text } if text.trim().is_empty()) {
            continue;
        }
        close(&mut group, first, out);
        match &item.body {
            Body::User { text, files } => out.push(Row::User {
                id: item.id,
                at: item.at,
                text: text.clone(),
                files: files.clone(),
            }),
            Body::Assistant { text } => out.push(Row::Assistant {
                id: item.id,
                text: text.clone(),
            }),
            Body::Plan { steps } => out.push(Row::Plan {
                id: item.id,
                steps: steps.clone(),
            }),
            Body::Note { text } => out.push(Row::Note {
                id: item.id,
                text: text.clone(),
            }),
            Body::Tool(_) | Body::TurnEnd { .. } => {}
        }
    }
    close(&mut group, first, out);
}

/// The rows a thread shows. `open` holds the ids of the folds the reader opened.
#[must_use]
pub fn rows(items: &[Item], open: &BTreeSet<u64>) -> Vec<Row> {
    let mut out = Vec::new();
    let mut rest = items;
    while !rest.is_empty() {
        let next = rest.iter().skip(1).position(|i| matches!(i.body, Body::User { .. }));
        let (turn, after) = rest
            .split_at_checked(next.map_or(rest.len(), |n| n + 1))
            .unwrap_or((rest, &[]));
        rest = after;
        let end = turn.iter().find_map(|i| match &i.body {
            Body::TurnEnd { secs, .. } => Some((i.id, *secs)),
            _ => None,
        });
        let last_work = turn
            .iter()
            .rposition(|i| matches!(i.body, Body::Tool(_) | Body::Plan { .. }));
        let (Some((id, secs)), Some(last)) = (end, last_work) else {
            work(turn, open, end.is_none(), &mut out);
            continue;
        };
        let asked = usize::from(matches!(turn.first().map(|i| &i.body), Some(Body::User { .. })));
        let (head, tail) = turn.split_at_checked(asked).unwrap_or((&[], turn));
        let (done, reply) = tail
            .split_at_checked((last + 1).saturating_sub(asked))
            .unwrap_or((tail, &[]));
        work(head, open, false, &mut out);
        let shown = open.contains(&id);
        out.push(Row::Worked {
            id,
            label: format!("Worked for {}", fmt::duration(secs)),
            open: shown,
        });
        if shown {
            work(done, open, false, &mut out);
        }
        work(reply, open, false, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(text: &str) -> Body {
        Body::User {
            text: text.into(),
            files: Vec::new(),
        }
    }

    fn item(id: u64, body: Body) -> Item {
        Item { id, at: id, body }
    }

    fn tool(kind: &str, status: &str) -> Body {
        Body::Tool(Tool {
            kind: kind.into(),
            status: status.into(),
            title: kind.into(),
            ..Tool::default()
        })
    }

    fn turn() -> Vec<Item> {
        vec![
            item(1, user("go")),
            item(2, Body::Assistant { text: "looking".into() }),
            item(3, tool("read", "completed")),
            item(4, tool("execute", "in_progress")),
            item(5, Body::Assistant { text: "done".into() }),
        ]
    }

    #[test]
    fn a_running_turn_shows_its_work() {
        let rows = rows(&turn(), &BTreeSet::new());
        assert_eq!(rows.len(), 4);
        assert!(matches!(&rows[2], Row::Tools { label, running: true, .. } if label == "Read 1 file, ran 1 command"));
    }

    #[test]
    fn a_finished_turn_folds_all_but_its_reply() {
        let mut items = turn();
        items.push(item(
            6,
            Body::TurnEnd {
                secs: 20,
                reason: "end_turn".into(),
            },
        ));
        items.push(item(7, user("next")));
        let shut = rows(&items, &BTreeSet::new());
        let ids: Vec<u64> = shut.iter().map(Row::id).collect();
        assert_eq!(ids, [1, 6, 5, 7]);
        assert!(matches!(&shut[1], Row::Worked { label, open: false, .. } if label == "Worked for 20s"));
        let open = rows(&items, &BTreeSet::from([6]));
        assert_eq!(open.iter().map(Row::id).collect::<Vec<_>>(), [1, 6, 2, 3, 5, 7]);
        assert!(matches!(&open[3], Row::Tools { running: false, .. }));
    }

    #[test]
    fn a_plain_answer_has_no_fold_and_nothing_is_nothing() {
        let items = [
            item(1, user("hi")),
            item(2, Body::Assistant { text: "hello".into() }),
            item(
                3,
                Body::TurnEnd {
                    secs: 1,
                    reason: "end_turn".into(),
                },
            ),
        ];
        assert_eq!(rows(&items, &BTreeSet::new()).len(), 2);
        assert_eq!(rows(&[], &BTreeSet::new()), []);
    }
}
