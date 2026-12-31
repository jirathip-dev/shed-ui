use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_core::{Action, Block, Glyph, Input, Outcome, Page, Row, Tone};
use shed_ui_forge::text as at;

use super::afar::thread_row;
use super::{Args, Doors, details, done, empty, go, line, long, section, sure, switch, text, unknown};
use crate::far::{Computer, Weight, repository};
use crate::hub::Hub;
use crate::outside::Level;
use crate::own::CARD;
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("computer", |hub, rest| hub.computer_page(rest))],
    acts: &[("computer", Hub::computer_act)],
};

const MANY: usize = 60;
const BOTH: &str = "What you choose above then counts here for that computer too. Unless it is Read only, you can write and \
                    answer in every thread of both, in the app. Agents can not. You can turn that off on either one";
pub(super) const OWN_HAND: &str = "Only you, in the app: write, answer, stop and settle, also where an agent acts without asking. Agents do not get this";

fn computer_projects(computer: &Computer) -> Option<Vec<Value>> {
    let told = computer.call(Level::Read, "threads", &json!({})).ok()?;
    told.pointer("/structuredContent/projects")?.as_array().cloned()
}

fn level() -> Input {
    let levels = Level::ALL.map(|(_, id, name, _)| (id.to_owned(), name.to_owned()));
    Input::choice("level", "What this computer may do there", levels).value("ask")
}

fn build() -> Input {
    line("build", "A shed-ui-service built for it, when it runs another system").hint("Empty to copy this one")
}

impl Hub {
    /// The form that links another computer. `both`: whether it starts with a link in both directions. In both, what the person does on one of them counts on the other too, unless it only reads.
    pub fn link_form(&self, address: &str, both: bool) -> Action {
        let form = Action::new("Link…", "computer.link")
            .input(line("address", "Its address").hint("mac.example.ts.net").value(address))
            .input(line("code", "Code from there, under Settings, Devices and other apps"))
            .input(level())
            .arg("hand", "true");
        match self.own_address() {
            Some(own) => {
                form.input(switch("both", "Link both ways", both).hint(format!("This computer is at {own}. {BOTH}")))
            }
            None => form.input(
                line("back", "This computer's address, to link both ways").hint(format!("Empty for one way. {BOTH}")),
            ),
        }
    }

    fn linked_now(&self, new: &Computer) -> String {
        let told = computer_projects(new).map(|told| self.lacking(&told));
        let lacking: Vec<String> = told.into_iter().flatten().map(|(_, name)| name).collect();
        let lacks = match lacking.as_slice() {
            [] => String::new(),
            all => format!(" It does not have {} yet", all.join(", ")),
        };
        format!("{} is linked. Its threads are in your list now.{lacks}", new.name)
    }

    pub(super) fn computer_blocks(&self) -> Vec<Block> {
        let row = |c: &Computer| {
            let tone = if c.level == Level::Full { Tone::Info } else { Tone::Good };
            let row = Row::new(Glyph::Machine, &c.name);
            let row = row.tag(c.level.name(), tone).to(format!("computer/{}", c.id));
            self.marked(row, &c.id).into()
        };
        let link = Row::new(Glyph::Machine, "Another computer with shed-ui")
            .about("Agents here can then start and follow threads there, and you see them here")
            .act(self.link_form("", true));
        let over = Row::new(Glyph::Terminal, "A computer you reach over SSH")
            .about("Copies shed-ui there, starts it and links it. shed must be installed on it")
            .act(
                Action::new("Set up…", "computer.ssh")
                    .input(line("host", "SSH address").hint("user@host"))
                    .input(level())
                    .input(build()),
            );
        let all = self.computers();
        let mut out = Vec::new();
        if !all.is_empty() {
            out.push(section("Linked computers", ""));
            out.extend(all.iter().map(row));
        }
        out.extend([section("Ways to add one", ""), link.into(), over.into()]);
        if all.iter().any(|c| c.level > Level::Read) {
            out.extend(self.spread_blocks(&all));
        }
        out
    }

    fn spread_blocks(&self, all: &[Computer]) -> Vec<Block> {
        let spread = self.spread();
        let turn = if spread.on { "Turn off" } else { "Turn on" };
        let head = Row::new(Glyph::Flow, "Start new threads where there is room")
            .about(
                "The computer with the most free processor and memory, of the ones that have the project and the agent",
            )
            .side(if spread.on { "On" } else { "Off" })
            .act(Action::new(turn, "computer.spread").arg("on", (!spread.on).to_string()));
        let mut out = vec![section("New threads", ""), head.into()];
        if spread.on {
            let here = (String::new(), format!("{} (this computer)", self.config.called()));
            let fits = all.iter().filter(|c| c.level > Level::Read);
            let all = std::iter::once(here).chain(fits.map(|c| (c.id.clone(), c.name.clone())));
            out.extend(all.map(|(id, name)| {
                let now = spread.weight(&id);
                let known = Weight::ALL.map(|(_, id, name, _)| (id.to_owned(), name.to_owned()));
                let choice = Input::choice("weight", "New threads go here", known).value(now.id());
                let change = Action::new("Change…", "computer.weigh").arg("id", id).input(choice);
                Row::new(Glyph::Machine, name).side(now.name()).act(change).into()
            }));
        }
        out
    }

    fn lacking(&self, there: &[Value]) -> Vec<(String, String)> {
        let has = |repo: &String| there.iter().any(|p| at(p, "/repo") == *repo);
        let own = self.world().projects.clone();
        let own = own.into_iter().filter(|p| !p.archived);
        let missing = own.filter(|p| repository(Path::new(&p.path)).is_some_and(|r| !has(&r)));
        missing.map(|p| (p.id, p.name)).collect()
    }

    fn add_there(&self, args: &Args) -> Result<Outcome, Error> {
        let computer = self.computer(args.need("id")?)?;
        let project = self.world().project(args.need("project")?)?.clone();
        let Some(address) = shed_ui_forge::git::remote(Path::new(&project.path)) else {
            return fail("This project has no remote repository");
        };
        let given = json!({"address": shed_ui_forge::git::plain(&address)});
        computer.call(computer.level, "project_add", &given)?;
        Ok(done(format!("{} is on {} now", project.name, computer.name)))
    }

    fn hand_action(&self, computer: &Computer) -> Option<Action> {
        let turn = |name: &str, on: &str| {
            let turn = Action::new(name, "computer.hand");
            turn.arg("id", &computer.id).arg("on", on)
        };
        if computer.level == Level::Full {
            return None;
        }
        if computer.off {
            return Some(turn("Let me answer there again", "true"));
        }
        self.answers_there(computer)
            .then(|| turn("Do not let me answer there", "false"))
    }

    pub(super) fn computer_page(&self, id: &str) -> Result<Page, Error> {
        let computer = self.computer(id)?;
        let forget = "Forget this computer? What runs there goes on.";
        let mut actions = vec![sure("Forget", "computer.forget", forget).arg("id", id)];
        if computer.ssh.is_some() {
            let renew = Action::new("Update shed-ui there…", "computer.renew").arg("id", id);
            let ask = "This restarts shed-ui there. Agents at work go on.";
            actions.insert(0, renew.input(build()).confirm(ask));
        }
        actions.extend(self.hand_action(&computer));
        let mut blocks = self.wrong_with(&computer.id);
        match computer.call(computer.level, "threads", &json!({})) {
            Err(e) => blocks.push(empty(e.0)),
            Ok(told) => {
                let list = |key: &str| {
                    let all = told.pointer(&format!("/structuredContent/{key}"));
                    all.and_then(Value::as_array).cloned().unwrap_or_default()
                };
                let projects: Vec<_> = list("projects")
                    .iter()
                    .map(|p| (at(p, "/id"), at(p, "/name")))
                    .collect();
                if computer.level > Level::Read {
                    let start = Action::new("New thread…", "far.start")
                        .arg("computer", id)
                        .input(text("text", "Message"))
                        .input(super::pick("project", "Project", Some("None"), projects, None))
                        .input(switch("worktree", "In a worktree of its own", false));
                    actions.insert(0, start.tone(Tone::Good));
                }
                let lacking = self.lacking(&list("projects"));
                if computer.level == Level::Full && !lacking.is_empty() {
                    let add = Action::new("Add a project…", "computer.add").arg("id", id);
                    actions.insert(1, add.input(Input::choice("project", "Clone it there", lacking)));
                }
                let threads = list("threads");
                let open = |t: &&Value| t.get("settled") != Some(&json!(true));
                let rows = threads
                    .iter()
                    .filter(open)
                    .take(MANY)
                    .map(|t| thread_row(&computer, t).into());
                blocks.push(section("Threads", ""));
                let before = blocks.len();
                blocks.extend(rows);
                if blocks.len() == before {
                    blocks.push(empty("No open thread there"));
                }
            }
        }
        blocks.extend(details(vec![long("Address", computer.way())]));
        Ok(Page {
            title: computer.name.clone(),
            about: computer.level.name().to_owned(),
            back: Some("machines".into()),
            actions,
            blocks,
            refresh: 5,
            ..Page::default()
        })
    }

    fn computers_told(&self) -> Outcome {
        let known = |c: Computer| json!({"id": c.id, "name": c.name, "address": c.way()});
        let all: Vec<Value> = self.computers().into_iter().map(known).collect();
        Outcome {
            text: Some(json!(all).to_string()),
            ..Outcome::default()
        }
    }

    fn links(self: &Arc<Self>, args: &Args) -> Result<Outcome, Error> {
        let level = Level::named(args.need("level")?).unwrap_or(Level::Read);
        let own = || self.own_address().filter(|_| args.on("both"));
        let back = args.some("back").or_else(own);
        let may = (level, args.on("hand") && back.is_some());
        let (new, trouble) = self.link_computer(args.need("address")?, args.need("code")?, may, back.as_deref())?;
        if let Some(thread) = args.some("thread") {
            self.settle_offer(&thread, CARD)?;
            let told = format!(
                "{} is linked now, as computer {}. {} there.",
                new.name,
                new.id,
                new.level.name()
            );
            self.send(&thread, &told, Vec::new())?;
        }
        Ok(Outcome {
            text: Some(match trouble {
                Some(why) => format!("Linked one way only. {why}"),
                None => self.linked_now(&new),
            }),
            ..if args.some("thread").is_some() {
                Outcome::default()
            } else {
                go(format!("computer/{}", new.id))
            }
        })
    }

    pub(super) fn computer_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "list" => Ok(self.computers_told()),
            "link" => self.links(args),
            "ssh" => {
                let level = Level::named(args.need("level")?).unwrap_or(Level::Read);
                let new = self.link_over_ssh(args.need("host")?, level, args.some("build").as_deref())?;
                Ok(Outcome {
                    text: Some(format!("{} is set up and linked", new.name)),
                    ..go(format!("computer/{}", new.id))
                })
            }
            "renew" => {
                let told = self.renew_computer(args.need("id")?, args.some("build").as_deref())?;
                Ok(done(told))
            }
            "add" => self.add_there(args),
            "spread" => {
                self.spread_out(args.on("on"))?;
                Ok(Outcome::default())
            }
            "weigh" => {
                let weight = Weight::named(args.need("weight")?).unwrap_or_default();
                self.weigh(args.get("id"), weight)?;
                Ok(Outcome::default())
            }
            "hand" => {
                self.hand_there(args.need("id")?, args.on("on"))?;
                Ok(done("Saved"))
            }
            "forget" => {
                self.forget_computer(args.need("id")?)?;
                Ok(go("machines"))
            }
            _ => unknown(),
        }
    }
}
