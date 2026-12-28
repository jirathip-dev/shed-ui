use std::path::Path;

use shed_client::proto::{CheckStatus, DoctorCheck, DoctorParams, Method};
use shed_client::{Calls as _, Shed};
use shed_ui_core::menu::MORE;
use shed_ui_core::{Block, Glyph, Page, Row, Strain, Tone};

use super::{Doors, details, fact, long, section};
use crate::hub::Hub;
use shed_ui_forge::git;

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("source", |hub, _| Ok(hub.source_page())),
        ("diagnostics", |hub, _| Ok(hub.diagnostics_page())),
        ("licences", |_, _| Ok(licences_page())),
    ],
    acts: &[],
};

const LICENCES: &str = include_str!("../licences.txt");
const NOTICE: &str = "shed-ui is unofficial. Its design follows T3 Code, which is MIT licensed, copyright (c) 2026 \
                      T3 Tools Inc. It holds none of its code and is not made or endorsed by T3 Tools.";

fn checks(shed: &Shed) -> Result<Vec<DoctorCheck>, shed_client::Error> {
    let bad = |e: serde_json::Error| shed_client::Error::Bad(e.to_string());
    let params = serde_json::to_value(DoctorParams::default()).map_err(bad)?;
    serde_json::from_value(shed.call_raw(Method::Doctor, params)?).map_err(bad)
}

fn unasked(e: &shed_client::Error) -> Block {
    let (title, about) = if matches!(e, shed_client::Error::Io { .. }) {
        (
            "shed cannot be reached",
            "It runs your agents, so none can start or answer now. Start it on this computer with the command shed serve. \
             What was said in your threads is kept",
        )
    } else {
        (
            "shed could not check itself",
            "It runs your agents. What else is known stands below. Update shed if this stays",
        )
    };
    Row::new(Glyph::Alert, title).about(about).tone(Tone::Bad).into()
}

fn verdict(check: &DoctorCheck) -> Row {
    let tone = match check.status {
        CheckStatus::Ok => Tone::Good,
        CheckStatus::Warn => Tone::Info,
        CheckStatus::Fail => Tone::Bad,
    };
    let glyph = if tone == Tone::Good { Glyph::Check } else { Glyph::Alert };
    Row::new(glyph, &check.check).about(&check.detail).tone(tone)
}

fn tool(name: &str, found: Result<(bool, String, String), shed_ui_forge::Error>) -> Row {
    match found {
        Ok((true, out, err)) => {
            let said = if out.trim().is_empty() { err } else { out };
            let first = said.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
            Row::new(Glyph::Check, name).about(first).tone(Tone::Good)
        }
        Ok((false, out, err)) => {
            let said = if err.trim().is_empty() { out } else { err };
            Row::new(Glyph::Alert, name).about(said.trim()).tone(Tone::Bad)
        }
        Err(e) => Row::new(Glyph::Alert, name).about(e.0).tone(Tone::Bad),
    }
}

fn warning(strain: &Strain) -> Block {
    let (helps, place) = match strain.id.as_str() {
        "memory" => (
            "End programs you do not need, or let fewer threads work at once",
            "tasks",
        ),
        "disk" => (
            "When it is full, nothing new can be saved. Clear old files and worktrees",
            "storage",
        ),
        "load" => (
            "Everything takes longer. Let fewer threads work at once, or end a program",
            "tasks",
        ),
        "git" => ("Until then no thread can work in a project", "source"),
        _ => ("", "log"),
    };
    let about = [strain.about.as_str(), helps].join(". ");
    let row = Row::new(Glyph::Alert, &strain.text).about(about.trim_end_matches(". "));
    row.tone(Tone::Bad).to(place).into()
}

fn led(place: &str) -> Option<Block> {
    let stop = MORE.iter().find(|s| s.place == place)?;
    Some(Row::new(stop.glyph, stop.name).about(stop.about).to(place).into())
}

impl Hub {
    pub(super) fn diagnostics_page(&self) -> Page {
        let world = self.world();
        let (threads, busy) = (
            world.threads.len(),
            world.threads.values().filter(|l| l.record.thread.status.busy()).count(),
        );
        let shed = world.shed.clone();
        drop(world);
        let (checked, trouble) = match checks(&self.shed()) {
            Ok(checked) => (checked, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let (good, wrong): (Vec<Row>, Vec<Row>) = checked.iter().map(verdict).partition(|r| r.tone == Tone::Good);
        let mut blocks: Vec<Block> = trouble.iter().map(unasked).collect();
        blocks.extend(self.health.strains().iter().map(warning));
        blocks.extend(wrong.into_iter().map(Block::from));
        if blocks.is_empty() {
            blocks.push(Row::new(Glyph::Check, "Nothing is wrong").tone(Tone::Good).into());
        }
        blocks.extend(Self::health_links());
        blocks.push(section("This computer", ""));
        blocks.extend(self.health_blocks());
        blocks.push(fact("Threads", format!("{threads}, {busy} working")));
        let mut more = vec![
            fact("shed-ui", env!("CARGO_PKG_VERSION")),
            fact("shed", shed.unwrap_or_else(|| "not reachable".into())),
            long("Data", self.config.data.display().to_string()),
        ];
        more.extend(trouble.map(|e| long("Why shed did not answer", e.to_string())));
        let unfit = self.health.past().back().and_then(|(_, r)| r.git.clone());
        more.extend(unfit.map(|unfit| long("What git said", unfit.said)));
        if !good.is_empty() {
            more.push(section("What was checked", ""));
        }
        more.extend(good.into_iter().map(Block::from));
        blocks.extend(details(more));
        Page {
            title: "Health".into(),
            about: "Whether everything works, and what went wrong.".into(),
            blocks,
            refresh: 30,
            ..Page::default()
        }
    }

    pub(super) fn source_page(&self) -> Page {
        let home = std::env::var("HOME").unwrap_or_default();
        let home = Path::new(&home);
        let gh = self.config.gh.display().to_string();
        let logins = self.gh().logins();
        let tools = [
            tool("Git", git::run(home, "git", &["--version"])),
            tool("GitHub command line", git::run(home, &gh, &["--version"])),
        ];
        let (good, wrong): (Vec<Row>, Vec<Row>) = tools.into_iter().partition(|r| r.tone == Tone::Good);
        let mut blocks: Vec<Block> = wrong.into_iter().map(Block::from).collect();
        blocks.extend(self.account_rows(&logins));
        blocks.extend(self.site_rows());
        blocks.push(section("Also about your code", ""));
        blocks.extend(["guides", "writer"].into_iter().filter_map(led));
        let mut more: Vec<Block> = good.into_iter().map(Block::from).collect();
        more.push(section("Where each project is pushed", ""));
        for project in &self.world().projects {
            let remote = git::remote(Path::new(&project.path));
            let tone = if remote.is_some() { Tone::Good } else { Tone::Plain };
            more.push(
                Row::new(Glyph::Folder, &project.name)
                    .about(remote.map_or_else(|| "No remote".to_owned(), |r| git::plain(&r)))
                    .tone(tone)
                    .to(format!("project/{}", project.id))
                    .into(),
            );
        }
        blocks.extend(details(more));
        let mut actions = vec![super::sites::add()];
        actions.extend(self.account_form(logins));
        Page {
            title: "Sites".into(),
            about: "Where your code goes, and where pull requests and issues come from.".into(),
            actions,
            blocks,
            ..Page::default()
        }
    }
}

pub fn licences_page() -> Page {
    let mut blocks = vec![
        Block::Markdown { text: NOTICE.into() },
        section("Libraries", "What this app is built with"),
    ];
    blocks.extend(LICENCES.lines().filter_map(|line| {
        let mut parts = line.splitn(3, '\t');
        let (name, version, licence) = (parts.next()?, parts.next()?, parts.next()?);
        Some(Row::new(Glyph::None, name).about(version).side(licence).into())
    }));
    Page {
        title: "Licences".into(),
        blocks,
        ..Page::default()
    }
}
