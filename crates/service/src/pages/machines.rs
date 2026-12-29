use shed_client::Calls as _;
use shed_client::proto::flow::machine::State;
use shed_client::proto::{MachineInfo, MemLevel, Proc, Sample, StatsParams};
use shed_ui_core::{Action, Block, Glyph, Outcome, Page, Row, Tone, fmt};

use super::{Args, Doors, details, go, joined, line, long, section, sure, unknown};
use crate::hub::Hub;
use crate::trouble::Words;
use crate::{Error, fail, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("machines", |hub, _| hub.machines_page()),
        ("machine", |hub, rest| hub.machine_page(rest)),
    ],
    acts: &[("machine", |hub, verb, args| hub.machine_act(verb, args))],
};

const fn state(at: State) -> (&'static str, Tone) {
    match at {
        State::Up => ("Connected", Tone::Good),
        State::Added => ("Connecting", Tone::Info),
        State::Draining => ("Shutting down", Tone::Info),
        State::Offline => ("Offline", Tone::Bad),
        State::KeyChanged => ("Its key changed", Tone::Bad),
        State::Removed => ("Removed", Tone::Plain),
    }
}

fn listed(machine: &MachineInfo) -> Row {
    let (word, tone) = state(machine.flow.state);
    let link = machine.link.as_ref();
    let version = link
        .and_then(|l| l.hello.as_ref())
        .map(|h| format!("shed {}", h.version));
    let trouble = link.and_then(|l| l.error.clone());
    Row::new(Glyph::Machine, &machine.name)
        .about(trouble.unwrap_or_default())
        .side(version.unwrap_or_default())
        .tone(tone)
        .tag(word, tone)
        .to(format!("machine/{}", machine.name))
}

fn share(part: u64, whole: u64) -> Option<u32> {
    let percent = part.saturating_mul(100).checked_div(whole)?;
    u32::try_from(percent.min(100)).ok()
}

fn gauges(at: &Sample) -> Vec<Block> {
    let gauge = |name: &str, side: String, used: Option<u32>, tone: Tone| {
        let mut row = Row::new(Glyph::Chart, name).side(side).tone(tone);
        row.meter = used;
        Block::from(row)
    };
    let level = match at.mem_level {
        Some(MemLevel::Critical) => Tone::Bad,
        Some(MemLevel::Warn) => Tone::Info,
        _ => Tone::Good,
    };
    let mb = |n: u64| fmt::size(n.saturating_mul(1_000_000));
    let used = share(at.disk_total_mb.saturating_sub(at.disk_free_mb), at.disk_total_mb);
    let load = format!("{:.0}%", at.load_per_cpu * 100.0);
    let busy = load.trim_end_matches('%').parse::<u32>().ok().map(|p| p.min(100));
    vec![
        gauge("Processor", format!("{load} of {} cores", at.cpus), busy, Tone::Info),
        gauge(
            "Memory",
            format!("{} free of {}", mb(at.mem_free_mb), mb(at.mem_total_mb)),
            u32::try_from(at.mem_pressure_pct.min(100)).ok(),
            level,
        ),
        gauge(
            "Disk",
            format!("{} free of {}", mb(at.disk_free_mb), mb(at.disk_total_mb)),
            used,
            if used > Some(95) { Tone::Bad } else { Tone::Info },
        ),
        Row::new(Glyph::Clock, "Up for").side(fmt::duration(at.uptime_s)).into(),
    ]
}

fn process(p: &Proc) -> Block {
    let program = p.command.split_whitespace().next().unwrap_or("?");
    let name = program.rsplit('/').next().unwrap_or(program);
    Row::new(Glyph::Terminal, name)
        .about(p.terminal.clone().unwrap_or_else(|| format!("process {}", p.pid)))
        .side(format!("{}% · {} MB", p.cpu_pct, p.rss_mb))
        .into()
}

impl Hub {
    pub(super) fn marked(&self, row: Row, computer: &str) -> Row {
        let world = self.world();
        let Some((tag, words)) = world.troubles.of(computer).into_iter().next() else {
            return row;
        };
        let about = joined([row.about.clone(), words.about.clone()]);
        row.about(about).tag(tag, Tone::Warn).tone(Tone::Warn)
    }

    pub(super) fn wrong_with(&self, computer: &str) -> Vec<Block> {
        let row = |(_, words): (_, &Words)| {
            let row = Row::new(Glyph::Alert, &words.text).about(&words.about).tone(Tone::Warn);
            let clears = computer.is_empty();
            Block::from(if clears { row.to("storage") } else { row })
        };
        self.world().troubles.of(computer).into_iter().map(row).collect()
    }

    pub(super) fn machines_page(&self) -> Result<Page, Error> {
        let mut here = Row::new(Glyph::Machine, self.config.called())
            .about("This computer")
            .tone(Tone::Good)
            .tag("Connected", Tone::Good)
            .to("machine/");
        if self.health.busy_since().is_some() {
            here = here.tag("Busy", Tone::Plain);
        }
        here = self.marked(here, "");
        let mut blocks: Vec<Block> = vec![here.into()];
        blocks.extend(self.shed().machines()?.iter().map(|m| listed(m).into()));
        blocks.extend(self.computer_blocks());
        let add = Action::new("Add a computer", "machine.add")
            .input(line("name", "Name"))
            .input(line("target", "SSH address").hint("user@host"));
        Ok(Page {
            title: "Machines".into(),
            about: "Your computers, and what each one is doing.".into(),
            actions: vec![add],
            blocks,
            refresh: 10,
            ..Page::default()
        })
    }

    pub(super) fn machine_page(&self, name: &str) -> Result<Page, Error> {
        let shed = self.shed();
        let mut blocks: Vec<Block> = Vec::new();
        if name.is_empty() {
            blocks = self.wrong_with("");
        }
        let (mut actions, mut more) = (Vec::new(), Vec::new());
        if !name.is_empty() {
            let all = shed.machines()?;
            let Some(machine) = all.iter().find(|m| m.name == name) else {
                return fail("That computer is gone");
            };
            let mut row = listed(machine);
            row.place = None;
            if let Some(at) = machine.link.as_ref().and_then(|l| l.last_up) {
                row = row.side(format!("seen {}", fmt::since(now(), at)));
            }
            blocks.push(row.into());
            more.push(long("SSH address", &machine.target));
            actions.push(sure("Remove", "machine.remove", "Forget this computer?").arg("name", name));
        }
        let stats = shed.stats(&StatsParams {
            top: Some(8),
            machine: Some(name.to_owned()).filter(|n| !n.is_empty()),
            ..StatsParams::default()
        });
        match stats {
            Ok(stats) => {
                blocks.extend(gauges(&stats.now));
                blocks.push(section("Busiest", "By processor"));
                blocks.extend(stats.top_cpu.iter().map(process));
                blocks.push(section("Largest", "By memory"));
                blocks.extend(stats.top_mem.iter().map(process));
            }
            Err(e) => blocks.push(super::empty(Error::from(e).0)),
        }
        blocks.extend(details(more));
        Ok(Page {
            title: if name.is_empty() {
                self.config.called()
            } else {
                name.to_owned()
            },
            back: Some("machines".into()),
            actions,
            blocks,
            refresh: 5,
            ..Page::default()
        })
    }

    pub(super) fn machine_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let name = args.need("name")?;
        match verb {
            "add" => {
                let target = args.need("target")?;
                if target.starts_with('-') || target.contains(char::is_whitespace) {
                    return fail("That is not an SSH address");
                }
                self.shed().machine_add(name, target)?;
                Ok(go(format!("machine/{name}")))
            }
            "remove" => {
                self.shed().machine_rm(name)?;
                Ok(go("machines"))
            }
            _ => unknown(),
        }
    }
}
