use shed_ui_core::graph::{Graph, GraphKind};
use shed_ui_core::{Block, Glyph, Outcome, Page, Row, Tone, fmt};

use super::{Args, Doors, details, done, empty, long, sure, tabs, unknown};
use crate::health::{Entry, Level, end, tasks};
use crate::hub::Hub;
use crate::{Error, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("tasks", |_, _| Hub::tasks_page()),
        ("log", |hub, rest| Ok(hub.log_page(rest))),
    ],
    acts: &[("health", |hub, verb, args| hub.health_act(verb, args))],
};

const LINES: usize = 300;

fn line(entry: &Entry) -> Block {
    let bad = entry.level == Level::Bad;
    let glyph = if bad { Glyph::Alert } else { Glyph::None };
    let tone = if bad { Tone::Bad } else { Tone::Plain };
    let row = Row::new(glyph, &entry.text).side(fmt::ago(now(), entry.at));
    row.tone(tone).into()
}

fn back(page: Page) -> Page {
    Page {
        back: Some("diagnostics".into()),
        ..page
    }
}

impl Hub {
    pub(super) fn health_blocks(&self) -> Vec<Block> {
        let past = self.health.past();
        let Some((_, last)) = past.back() else {
            return Vec::new();
        };
        let mut blocks: Vec<Block> = Vec::new();
        let facts = [
            ("Free memory", last.memory.map(|m| format!("{m:.0}%"))),
            ("Free disk space", last.disk.map(fmt::size)),
            ("Work for each processor", last.load.map(|l| format!("{l:.1}"))),
        ];
        for (name, value) in facts {
            blocks.extend(value.map(|v| Row::new(Glyph::Machine, name).side(v).into()));
        }
        blocks.extend(self.health.busy_since().map(|since| {
            let about = "Everything takes longer. Let fewer threads work at once, or end a program";
            let row = Row::new(Glyph::Clock, "Busy").about(about);
            row.side(fmt::ago(now(), since)).to("tasks").into()
        }));
        let clock = |at: u64| {
            let at = jiff::Timestamp::from_second(i64::try_from(at).unwrap_or(0)).unwrap_or_default();
            at.to_zoned(jiff::tz::TimeZone::system()).strftime("%H:%M").to_string()
        };
        let names = past.iter().map(|(at, _)| clock(*at)).collect();
        let used = past.iter().map(|(_, r)| 100. - r.memory.unwrap_or(100.)).collect();
        let load = past.iter().map(|(_, r)| r.load.unwrap_or(0.) * 100.).collect();
        let lines = [("Memory used".to_owned(), used), ("Load".to_owned(), load)];
        let chart = Graph::new("The last two hours", GraphKind::Lines, names, &lines, "%");
        if past.len() > 1 {
            blocks.extend(chart.map(Block::Chart));
        }
        blocks
    }

    pub(super) fn tasks_page() -> Result<Page, Error> {
        let all = tasks()?;
        let bytes = all.iter().map(|t| t.bytes).sum();
        let row = |task: &crate::health::Task| -> Block {
            let row = Row::new(Glyph::Terminal, &task.name)
                .about(format!("{:.0}% of a processor · {}", task.busy, task.pid))
                .side(fmt::size(task.bytes));
            if task.deep == 0 {
                return row.into();
            }
            let act = |name: &str, force: bool| {
                let question = format!("End {}? An agent that uses it may fail.", task.name);
                sure(name, "health.end", question)
                    .arg("pid", task.pid.to_string())
                    .arg("name", &task.name)
                    .arg("force", force.to_string())
            };
            row.act(act("End", false)).act(act("Force", true)).into()
        };
        Ok(back(Page {
            title: "Running programs".into(),
            about: format!(
                "What shed and this service started, using {} of memory together",
                fmt::size(bytes)
            ),
            blocks: all.iter().map(row).collect(),
            refresh: 5,
            ..Page::default()
        }))
    }

    pub(super) fn log_page(&self, which: &str) -> Page {
        let journal = &self.health.journal;
        let found = journal.latest(LINES, which == "bad");
        let on = if which == "bad" { "bad" } else { "all" };
        let blocks = if found.is_empty() {
            vec![empty("Nothing was written yet")]
        } else {
            let file = long("File", journal.file().display().to_string());
            found.iter().map(line).chain(details(vec![file])).collect()
        };
        back(Page {
            title: "Log".into(),
            about: "What the service did and what went wrong, the latest first.".into(),
            tabs: tabs("log", on, &[("all", "Everything"), ("bad", "Problems")]),
            actions: vec![sure("Clear", "health.clear", "Delete the log?")],
            blocks,
            refresh: 10,
            ..Page::default()
        })
    }

    pub(super) fn health_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "end" => {
                let name = args.need("name")?;
                let pid = u32::try_from(args.number("pid")?).unwrap_or(0);
                end(pid, name, args.on("force"))?;
                Ok(done(format!("Told {name} to end")))
            }
            "clear" => {
                self.health.journal.clear();
                Ok(Outcome::default())
            }
            _ => unknown(),
        }
    }

    pub(super) fn health_links() -> [Block; 2] {
        [
            Row::new(Glyph::Terminal, "Running programs")
                .about("What shed and this service started, with the memory each one uses")
                .to("tasks")
                .into(),
            Row::new(Glyph::Chat, "Log")
                .about("What the service did and what went wrong")
                .to("log")
                .into(),
        ]
    }
}
