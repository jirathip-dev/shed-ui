use shed_client::Calls as _;
use shed_client::proto::{Account, AgentInfo, AgentsInstall, Method};
use shed_ui_core::{Action, Block, Glyph, Outcome, Page, Row, Tone, fmt};

use super::accounts::signed_out;
use super::agents::install;
use super::{Args, Doors, done, empty, go, line, section, unknown};
use crate::hub::Hub;
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("welcome", |hub, _| Ok(hub.welcome_page()))],
    acts: &[("welcome", |hub, verb, args| hub.welcome_act(verb, args))],
};

const USUAL: [&str; 2] = ["claude-acp", "codex-acp"];
const FOLDERS: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lacks {
    Program,
    Rest,
    Account,
    Nothing,
}

fn lacks(agent: &AgentInfo, accounts: &[Account], installing: bool) -> Lacks {
    if installing {
        return Lacks::Rest;
    }
    if agent.installed.is_none() {
        return Lacks::Program;
    }
    if signed_out(agent, accounts) {
        Lacks::Account
    } else {
        Lacks::Nothing
    }
}

fn step(agent: &AgentInfo, lacks: Lacks) -> Row {
    let name = agent.name.clone().unwrap_or_else(|| fmt::agent_name(&agent.id));
    let row = Row::new(Glyph::Agent, name).to(format!("agent/{}", agent.id));
    match lacks {
        Lacks::Program => row
            .about("Not installed")
            .act(Action::new("Install", "welcome.install").arg("id", &agent.id)),
        Lacks::Rest => row.about("Installing…").tone(Tone::Info),
        Lacks::Account => {
            let provider = agent.provider.as_ref().map_or("", |p| p.agent.as_str());
            row.about("Installed. Sign in to use it").tone(Tone::Warn).act(
                Action::new("Sign in", "account.login")
                    .arg("provider", provider)
                    .arg("name", "default"),
            )
        }
        Lacks::Nothing => row.tone(Tone::Good).tag("Ready", Tone::Good),
    }
}

impl Hub {
    fn steps(&self) -> Result<Vec<(AgentInfo, Lacks)>, Error> {
        let mut agents = self.shed().agents()?;
        agents.retain(|a| USUAL.contains(&a.id.as_str()) || a.installed.is_some());
        agents.sort_by_key(|a| USUAL.iter().position(|u| *u == a.id).unwrap_or(USUAL.len()));
        let (running, accounts) = (self.installing(), self.shed().accounts(None).unwrap_or_default());
        let known = |a: AgentInfo| {
            let lacks = lacks(&a, &accounts, running.contains(&install(&a.id)));
            (a, lacks)
        };
        Ok(agents.into_iter().map(known).collect())
    }

    fn outdated(&self, steps: &[(AgentInfo, Lacks)]) -> bool {
        let known = &self.world().agents;
        let usable = |id: &str| known.iter().any(|a| a.id == id && a.installed && !a.signed_out);
        steps.iter().any(|(a, l)| usable(&a.id) != (*l == Lacks::Nothing))
    }

    fn first_projects(&self) -> Vec<Block> {
        let add = Action::new("Add a folder", "welcome.folder").input(line("path", "Folder").hint("~/code/app"));
        let count = self.world().projects.len();
        let row = Row::new(Glyph::Folder, "Projects").to("projects").act(add);
        let mut out: Vec<Block> = vec![match count {
            0 => row.about("A project is a folder your agents work in").into(),
            1 => row.about("1 project").tone(Tone::Good).into(),
            n => row.about(format!("{n} projects")).tone(Tone::Good).into(),
        }];
        let before = self.places_before().unwrap_or_default();
        let lively: Vec<_> = before.iter().filter(|p| p.lively()).take(FOLDERS).collect();
        out.extend(lively.iter().map(|p| super::old::row(p)));
        if !before.is_empty() {
            out.push(
                Row::new(Glyph::Clock, "Earlier conversations")
                    .about("Go on with what you said to Claude and Codex elsewhere in the last 30 days")
                    .to("projects/earlier")
                    .into(),
            );
        }
        out
    }

    pub(super) fn welcome_page(&self) -> Page {
        let steps = self.steps();
        let steps = steps.as_deref().unwrap_or_default();
        let ready = steps.iter().any(|(_, l)| *l == Lacks::Nothing);
        if self.outdated(steps) {
            self.refresh_agents().ok();
        }
        let missing = steps.iter().filter(|(_, l)| *l == Lacks::Program).count();
        let mut blocks = vec![section("1. An agent", "One is enough to start")];
        blocks.extend(steps.iter().map(|(a, l)| step(a, *l).into()));
        if steps.is_empty() {
            blocks.push(empty("shed is not running. It is what runs your agents"));
        }
        if missing > 1 {
            let all = Action::new("Install all", "welcome.install");
            blocks.push(
                Row::new(Glyph::None, "Both")
                    .about("Then sign in to each")
                    .act(all)
                    .into(),
            );
        }
        blocks.push(
            Row::new(Glyph::Agent, "Other agents")
                .about("From the public registry")
                .to("agents")
                .into(),
        );
        blocks.push(section("2. Your projects", ""));
        if ready {
            blocks.extend(self.first_projects());
        } else {
            blocks.push(empty("Once an agent is ready"));
        }
        blocks.push(section("3. Your phone", ""));
        blocks.push(
            Row::new(Glyph::Phone, "Pair a phone")
                .about("Follow your threads and answer your agents from anywhere")
                .to("app/devices")
                .into(),
        );
        let start = if ready { "Start" } else { "Start without an agent" };
        Page {
            title: "Welcome".into(),
            about: "Your agents work in threads on this computer. Three steps, and only the first one is needed."
                .into(),
            actions: vec![Action::new(start, "welcome.start")],
            blocks,
            refresh: if ready { 0 } else { 3 },
            ..Page::default()
        }
    }

    pub(super) fn welcome_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "install" => {
                let wanted = args.some("id");
                let lacking = self.steps()?.into_iter().filter(|(_, l)| *l == Lacks::Program);
                let lacking = lacking.filter(|(a, _)| wanted.as_ref().is_none_or(|w| *w == a.id));
                let mut count = 0_u32;
                for (agent, _) in lacking {
                    let params = AgentsInstall {
                        id: agent.id,
                        ..AgentsInstall::default()
                    };
                    self.shed()
                        .call_raw(Method::AgentsInstall, serde_json::to_value(params)?)?;
                    count += 1;
                }
                if count == 0 {
                    return fail("That is installed already");
                }
                Ok(done("Installing. This takes a moment"))
            }
            "folder" => {
                self.add_project(&crate::calls::expand(args.need("path")?))?;
                Ok(done("Added"))
            }
            "start" => Ok(go("new")),
            _ => unknown(),
        }
    }
}
