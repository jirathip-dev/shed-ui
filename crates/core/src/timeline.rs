use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::applet::Applet;
use crate::fmt;
use crate::graph::Graph;
use crate::model::{Body, Item, Step, Tool};
use crate::sketch::Sketch;

/// How much of the agent's work a thread shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Noise {
    #[default]
    All,
    Failed,
    Quiet,
    Zen,
}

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
    Sketch {
        id: u64,
        sketch: Sketch,
    },
    Applet {
        id: u64,
        applet: Applet,
    },
    Chart {
        id: u64,
        chart: Graph,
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
            | Self::Note { id, .. }
            | Self::Sketch { id, .. }
            | Self::Applet { id, .. }
            | Self::Chart { id, .. } => *id,
        }
    }
}

/// Whether a tool call has ended.
#[must_use]
pub fn ended(tool: &Tool) -> bool {
    matches!(tool.status.as_str(), "completed" | "failed" | "cancelled")
}

/// Whether a tool call did not work.
#[must_use]
pub fn failed(tool: &Tool) -> bool {
    tool.status == "failed" || tool.exit.is_some_and(|c| c != 0)
}

/// What is said above the output of a command when its beginning is not there.
#[must_use]
pub fn left_out(tool: &Tool) -> Option<String> {
    (tool.cut > 0).then(|| format!("The first {} are not shown", crate::fmt::size(tool.cut)))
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

fn single(item: &Item) -> Option<Row> {
    let id = item.id;
    Some(match item.body.clone() {
        Body::User { text, files } => Row::User {
            id,
            at: item.at,
            text,
            files,
        },
        Body::Assistant { text } => Row::Assistant { id, text },
        Body::Plan { steps } => Row::Plan { id, steps },
        Body::Note { text } => Row::Note { id, text },
        Body::Sketch(sketch) => Row::Sketch { id, sketch },
        Body::Applet(applet) => Row::Applet { id, applet },
        Body::Chart(chart) => Row::Chart { id, chart },
        Body::Card(card) => Row::Note { id, text: card.text() },
        Body::Tool(_) | Body::TurnEnd { .. } => return None,
    })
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
            [one] if !one.title.trim().is_empty() => one.title.clone(),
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
        out.extend(single(item));
    }
    close(&mut group, first, out);
}

impl Noise {
    fn keeps(self, item: &Item, live: bool) -> bool {
        match (self, &item.body) {
            (Self::Failed, Body::Tool(tool)) => failed(tool) || (live && !ended(tool)),
            (Self::Quiet | Self::Zen, Body::Tool(_)) | (Self::Zen, Body::Plan { .. } | Body::Assistant { .. }) => false,
            _ => true,
        }
    }

    fn of(self, items: &[Item], live: bool) -> Vec<Item> {
        items.iter().filter(|i| self.keeps(i, live)).cloned().collect()
    }

    fn unended(self, turn: &[Item], over: bool, live: bool) -> Vec<Item> {
        let mut kept = self.of(turn, live);
        let said = |i: &&Item| matches!(&i.body, Body::Assistant { text } if !text.trim().is_empty());
        if self == Self::Zen
            && over
            && let Some(last) = turn.iter().rfind(said)
        {
            let at = kept.partition_point(|i| i.id < last.id);
            kept.insert(at, last.clone());
        }
        kept
    }
}

fn runs_on(rest: &[Item]) -> bool {
    !rest.iter().any(|i| matches!(i.body, Body::TurnEnd { .. }))
}

/// The rows a thread shows. `open` holds the ids of the folds the reader opened.
#[must_use]
pub fn rows(items: &[Item], open: &BTreeSet<u64>, noise: Noise) -> Vec<Row> {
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
            if end.is_none() {
                let live = runs_on(rest);
                work(&noise.unended(turn, !rest.is_empty(), live), open, live, &mut out);
            } else {
                work(turn, open, false, &mut out);
            }
            continue;
        };
        let asked = usize::from(matches!(turn.first().map(|i| &i.body), Some(Body::User { .. })));
        let (head, tail) = turn.split_at_checked(asked).unwrap_or((&[], turn));
        let (done, reply) = tail
            .split_at_checked((last + 1).saturating_sub(asked))
            .unwrap_or((tail, &[]));
        work(head, open, false, &mut out);
        let mute = noise == Noise::Zen && reply.iter().any(|i| matches!(i.body, Body::Assistant { .. }));
        let done = if noise == Noise::Zen && !mute {
            noise.unended(done, true, false)
        } else {
            noise.of(done, false)
        };
        let shown = open.contains(&id) || noise == Noise::Zen;
        if noise != Noise::Zen && !done.is_empty() {
            out.push(Row::Worked {
                id,
                label: format!("Worked for {}", fmt::duration(secs)),
                open: shown,
            });
        }
        if shown {
            work(&done, open, false, &mut out);
        } else {
            let shown = |i: &&Item| {
                matches!(
                    i.body,
                    Body::Applet(_) | Body::Card(_) | Body::Chart(_) | Body::Sketch(_)
                )
            };
            let shown = done.iter().filter(shown).cloned();
            work(&shown.collect::<Vec<_>>(), open, false, &mut out);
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
        let rows = rows(&turn(), &BTreeSet::new(), Noise::All);
        assert_eq!(rows.len(), 4);
        assert!(matches!(&rows[2], Row::Tools { label, running: true, .. } if label == "Read 1 file, ran 1 command"));
    }

    #[test]
    fn a_step_runs_on_when_a_message_joins_and_not_after_the_turn() {
        let runs = |items: &[Item]| {
            [Noise::All, Noise::Failed].map(|noise| {
                let rows = rows(items, &BTreeSet::new(), noise);
                rows.iter().any(|r| matches!(r, Row::Tools { running: true, .. }))
            })
        };
        let mut items = turn();
        items.push(item(6, user("and this")));
        assert_eq!(runs(&items), [true, true]);
        items.push(item(
            7,
            Body::TurnEnd {
                secs: 20,
                reason: "cancelled".into(),
            },
        ));
        assert_eq!(runs(&items), [false, false]);
        items.push(item(8, user("next")));
        assert_eq!(runs(&items), [false, false]);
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
        let shut = rows(&items, &BTreeSet::new(), Noise::All);
        let ids: Vec<u64> = shut.iter().map(Row::id).collect();
        assert_eq!(ids, [1, 6, 5, 7]);
        assert!(matches!(&shut[1], Row::Worked { label, open: false, .. } if label == "Worked for 20s"));
        let open = rows(&items, &BTreeSet::from([6]), Noise::All);
        assert_eq!(open.iter().map(Row::id).collect::<Vec<_>>(), [1, 6, 2, 3, 5, 7]);
        assert!(matches!(&open[3], Row::Tools { running: false, .. }));
        items.insert(3, item(8, Body::Chart(Graph::default())));
        items.insert(4, item(9, Body::Sketch(Sketch::default())));
        let ids = |open| rows(&items, &open, Noise::All).iter().map(Row::id).collect::<Vec<_>>();
        assert_eq!(ids(BTreeSet::new()), [1, 6, 8, 9, 5, 7]);
        assert_eq!(ids(BTreeSet::from([6])), [1, 6, 2, 3, 8, 9, 4, 5, 7]);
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
        assert_eq!(rows(&items, &BTreeSet::new(), Noise::All).len(), 2);
        assert_eq!(rows(&[], &BTreeSet::new(), Noise::All), []);
    }

    #[test]
    fn a_step_without_a_title_still_says_what_it_does() {
        let mut step = tool("read", "in_progress");
        if let Body::Tool(tool) = &mut step {
            tool.title = " ".into();
        }
        let rows = rows(&[item(1, user("a")), item(2, step)], &BTreeSet::new(), Noise::default());
        assert!(matches!(&rows[1], Row::Tools { label, .. } if label == "Read 1 file"));
    }

    #[test]
    fn less_noise_keeps_what_matters() {
        let say = |text: &str| Body::Assistant { text: text.into() };
        let end = || Body::TurnEnd {
            secs: 5,
            reason: "end_turn".into(),
        };
        let bodies = [
            user("a"),
            say("Looking"),
            tool("read", "completed"),
            tool("execute", "failed"),
            Body::Note { text: "Note".into() },
            say("Done"),
            end(),
            user("b"),
            say("One"),
            say("Two"),
            user("c"),
            say("Three"),
            tool("read", "in_progress"),
        ];
        let items: Vec<Item> = (1..).zip(bodies).map(|(id, body)| item(id, body)).collect();
        let all = |open: &[u64], noise| {
            let rows = rows(&items, &open.iter().copied().collect(), noise);
            rows.iter().map(Row::id).collect::<Vec<_>>()
        };
        assert_eq!(all(&[7], Noise::Failed), [1, 7, 2, 4, 5, 6, 8, 9, 10, 11, 12, 13]);
        assert_eq!(all(&[7], Noise::Quiet), [1, 7, 2, 5, 6, 8, 9, 10, 11, 12]);
        assert_eq!(all(&[], Noise::Quiet), [1, 7, 5, 6, 8, 9, 10, 11, 12]);
        assert_eq!(all(&[], Noise::Zen), [1, 5, 6, 8, 10, 11]);
        let silent = [
            item(1, user("a")),
            item(2, say("Here")),
            item(3, tool("read", "completed")),
            item(4, end()),
        ];
        let left = |noise| {
            let rows = rows(&silent, &BTreeSet::new(), noise);
            rows.iter().map(Row::id).collect::<Vec<_>>()
        };
        assert_eq!((left(Noise::Zen), left(Noise::Quiet)), (vec![1, 2], vec![1, 4]));
        let only = [item(1, user("a")), item(2, tool("read", "completed")), item(3, end())];
        assert_eq!(rows(&only, &BTreeSet::new(), Noise::Quiet).len(), 1);
    }
}
