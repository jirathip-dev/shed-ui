use std::path::Path;

use shed_ui_core::{Action, Block, Glyph, Input, InputKind, Outcome, Page, Row, Tone, fmt};

use super::computers::OWN_HAND;
use super::{Args, Doors, details, done, empty, joined, long, section, sure, unknown};
use crate::hub::Hub;
use crate::outside::{Level, Outsider};
use crate::{Error, fail, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("outside", |hub, _| Ok(hub.outside_page()))],
    acts: &[("outside", |hub, verb, args| hub.outside_act(verb, args))],
};

const COMMAND: &str = "shed-ui";

fn hand(who: &Outsider) -> Option<Action> {
    if who.computer.is_none() || who.level == Level::Full {
        return None;
    }
    let name = if who.trusted {
        "Do not let me answer from there"
    } else {
        "Let me answer from there…"
    };
    let change = Action::new(name, "outside.trust")
        .arg("id", &who.id)
        .arg("on", (!who.trusted).to_string());
    let ask = format!("Let what you do on {} count as yours here? {OWN_HAND}.", who.name);
    Some(if who.trusted { change } else { change.confirm(ask) })
}

impl Hub {
    fn command(&self) -> std::path::PathBuf {
        self.config.home.join(".local/bin").join(COMMAND)
    }

    fn ways(&self) -> Vec<Block> {
        let Some(port) = self.config.port else {
            return vec![empty("The service has no address")];
        };
        let at = format!("http://127.0.0.1:{port}/mcp");
        let code = |text: String| Block::Code { text };
        let there = std::fs::read_link(self.command()).is_ok();
        let command = Row::new(Glyph::Terminal, "In a terminal");
        let command = if there {
            command
                .about("shed-ui thread start . \"Find why the tests are slow\" --wait")
                .tone(Tone::Good)
        } else {
            command
                .about("Start, message and follow threads from a script")
                .act(Action::new("Add the command", "outside.command"))
        };
        vec![
            long(
                "How an app connects",
                "It opens a page that asks for a code. Make one here first",
            ),
            Row::new(Glyph::Terminal, "Claude Code")
                .about("Then claude mcp login shed-ui")
                .into(),
            code(format!("claude mcp add --transport http shed-ui {at}")),
            Row::new(Glyph::Terminal, "Codex")
                .about("Then codex mcp login shed-ui")
                .into(),
            code(format!("codex mcp add shed-ui --url {at}")),
            Row::new(Glyph::Terminal, "Another app")
                .about("From another computer, with the https address your phone uses and /mcp after it")
                .into(),
            code(at),
            command.into(),
        ]
    }

    fn calls(&self) -> Vec<Block> {
        let add = Action::new("Allow a host…", "outside.near").input(Input::new(
            "host",
            "Its name, such as hooks.example.ts.net",
            InputKind::Line,
        ));
        let row = |host: &String| {
            Row::new(Glyph::Machine, host)
                .about("May be called, also when it is not public or has no https")
                .act(Action::new("Remove", "outside.far").arg("host", host))
                .into()
        };
        let mut out = vec![
            section(
                "News for apps",
                "They can follow when a thread stops, needs you or hears of a pull request",
            ),
            Row::new(Glyph::Flow, "Web hooks")
                .about("An app may ask to be called at a public https address, for an hour at a time")
                .act(add)
                .into(),
        ];
        out.extend(self.near().0.iter().map(row));
        out
    }

    fn change_near(&self, change: impl FnOnce(&mut Vec<String>)) -> Result<(), Error> {
        let mut all = self.near().0;
        change(&mut all);
        self.world().db.set("outside.hosts", &all)
    }

    fn outsider_row(&self, o: &Outsider) -> Block {
        let left = fmt::duration(o.until().saturating_sub(now()));
        let tone = if o.level == Level::Full { Tone::Info } else { Tone::Good };
        let glyph = if o.computer.is_some() {
            Glyph::Machine
        } else {
            Glyph::Agent
        };
        let row = Row::new(glyph, &o.name)
            .about(joined([
                format!("used {}", fmt::since(now(), o.seen)),
                format!("{left} left"),
                if o.trusted {
                    "you may answer from there".into()
                } else {
                    String::new()
                },
                match self.gate.log.posts.of(&o.id) {
                    0 => String::new(),
                    1 => "1 web hook".into(),
                    count => format!("{count} web hooks"),
                },
                match o.computer.as_ref().map_or(0, |c| self.held_for(c).len()) {
                    0 => String::new(),
                    1 => "1 call held for it".into(),
                    count => format!("{count} calls held for it"),
                },
            ]))
            .tag(o.level.name(), tone);
        let row = match hand(o) {
            Some(change) => row.act(change),
            None => row,
        };
        row.act(sure("Remove", "outside.remove", "Stop this app from using shed-ui?").arg("id", &o.id))
            .into()
    }

    pub(super) fn outside_page(&self) -> Page {
        let mut blocks = Vec::new();
        let open = self.gate.codes.shown(now());
        if let Some((code, until)) = &open {
            let left = fmt::duration(until.saturating_sub(now()));
            blocks.push(
                Row::new(Glyph::Key, code)
                    .about(format!(
                        "Enter this on the page the app opened, or on the computer you link. It works once, for {left}"
                    ))
                    .tone(Tone::Good)
                    .into(),
            );
        }
        let all = self.outsiders();
        blocks.push(section("Apps", ""));
        blocks.extend(all.iter().map(|o| self.outsider_row(o)));
        if all.is_empty() {
            blocks.push(empty("No app uses shed-ui yet"));
        }
        blocks.extend(self.calls());
        blocks.extend(details(self.ways()));
        Page {
            title: "Other apps".into(),
            about: "Let another app or an agent in your terminal read and run threads here. Make a code, and enter it there."
                .into(),
            actions: vec![Action::new("Make a code", "outside.code")],
            blocks,
            refresh: if open.is_some() { 2 } else { 30 },
            ..Page::default()
        }
    }

    pub(super) fn outside_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "code" => {
                self.gate.codes.open()?;
                Ok(Outcome::default())
            }
            "remove" => {
                self.drop_outsider(args.need("id")?)?;
                Ok(done("Removed"))
            }
            "trust" => {
                self.trust(args.need("id")?, args.on("on"))?;
                Ok(done("Saved"))
            }
            "near" => {
                let host = args.need("host")?.trim().to_ascii_lowercase();
                let whole = reqwest::Url::parse(&format!("http://{host}/"));
                if whole.ok().as_ref().and_then(reqwest::Url::host_str) != Some(host.as_str()) {
                    return fail("Give only the name of the computer, without https:// and without a path");
                }
                self.change_near(|all| {
                    all.retain(|h| *h != host);
                    all.push(host);
                })?;
                Ok(done("Apps may have this host called now"))
            }
            "far" => {
                let host = args.need("host")?;
                self.change_near(|all| all.retain(|h| h != host))?;
                Ok(done("Removed"))
            }
            "command" => {
                let Some(program) = &self.config.relay else {
                    return fail("The service does not know where its program is");
                };
                link(program, &self.command())?;
                Ok(done(
                    "Added as ~/.local/bin/shed-ui. That folder has to be on your PATH",
                ))
            }
            _ => unknown(),
        }
    }
}

fn link(program: &Path, at: &Path) -> Result<(), Error> {
    if std::fs::read_link(at).is_ok() {
        std::fs::remove_file(at)?;
    } else if at.exists() {
        return fail(format!("There is another program at {}", at.display()));
    }
    if let Some(folder) = at.parent() {
        std::fs::create_dir_all(folder)?;
    }
    Ok(std::os::unix::fs::symlink(program, at)?)
}
