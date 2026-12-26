use std::path::Path;

use shed_client::proto::{CheckStatus, DoctorCheck, DoctorParams, Method};
use shed_client::{Calls as _, Shed};
use shed_ui_core::{Block, Glyph, Page, Row, Tone};

use super::{Doors, section};
use crate::Error;
use crate::hub::Hub;
use shed_ui_forge::git;

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("source", |hub, _| Ok(hub.source_page())),
        ("diagnostics", |hub, _| hub.diagnostics_page()),
        ("licences", |_, _| Ok(licences_page())),
    ],
    acts: &[],
};

const LICENCES: &str = include_str!("../licences.txt");
const NOTICE: &str = "shed-ui is unofficial. Its design follows T3 Code, which is MIT licensed, copyright (c) 2026 \
                      T3 Tools Inc. It holds none of its code and is not made or endorsed by T3 Tools.";

fn checks(shed: &Shed) -> Result<Vec<DoctorCheck>, Error> {
    let params = serde_json::to_value(DoctorParams::default())?;
    Ok(serde_json::from_value(shed.call_raw(Method::Doctor, params)?)?)
}

fn verdict(check: &DoctorCheck) -> Row {
    let tone = match check.status {
        CheckStatus::Ok => Tone::Good,
        CheckStatus::Warn => Tone::Warn,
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

impl Hub {
    pub(super) fn diagnostics_page(&self) -> Result<Page, Error> {
        let world = self.world();
        let (threads, busy) = (
            world.threads.len(),
            world.threads.values().filter(|l| l.record.thread.status.busy()).count(),
        );
        let shed = world.shed.clone();
        drop(world);
        let fact = |name: &str, value: String| Block::from(Row::new(Glyph::None, name).side(value));
        let mut blocks = vec![
            fact("shed-ui", env!("CARGO_PKG_VERSION").to_owned()),
            fact("shed", shed.unwrap_or_else(|| "not reachable".into())),
            fact("Threads", format!("{threads}, {busy} working")),
            Row::new(Glyph::None, "Data")
                .about(self.config.data.display().to_string())
                .into(),
        ];
        blocks.extend(self.health_blocks());
        blocks.extend(Self::health_links());
        blocks.push(section("Checks", "What shed says of itself"));
        blocks.extend(checks(&self.shed())?.iter().map(|c| verdict(c).into()));
        Ok(Page {
            title: "Diagnostics".into(),
            blocks,
            refresh: 30,
            ..Page::default()
        })
    }

    pub(super) fn source_page(&self) -> Page {
        let home = std::env::var("HOME").unwrap_or_default();
        let home = Path::new(&home);
        let gh = self.config.gh.display().to_string();
        let logins = self.gh().logins();
        let mut blocks: Vec<Block> = vec![
            tool("Git", git::run(home, "git", &["--version"])).into(),
            tool("GitHub command line", git::run(home, &gh, &["--version"])).into(),
        ];
        blocks.extend(self.account_rows(&logins));
        blocks.extend(self.site_rows());
        blocks.extend(self.tracker_rows());
        blocks.extend(self.guide_rows());
        blocks.extend(self.writer_rows());
        blocks.push(section("Projects", "Where each one is pushed"));
        for project in &self.world().projects {
            let remote = git::remote(Path::new(&project.path));
            let tone = if remote.is_some() { Tone::Good } else { Tone::Plain };
            blocks.push(
                Row::new(Glyph::Folder, &project.name)
                    .about(remote.map_or_else(|| "No remote".to_owned(), |r| git::plain(&r)))
                    .tone(tone)
                    .to(format!("project/{}", project.id))
                    .into(),
            );
        }
        let mut actions = vec![super::sites::add(), super::trackers::connect()];
        actions.extend(self.account_form(logins));
        Page {
            title: "Source control".into(),
            about: "Threads push with git. Pull requests and issues come from the GitHub command line and your sites."
                .into(),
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
