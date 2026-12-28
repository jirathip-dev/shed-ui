use std::collections::BTreeMap;

use shed_client::Calls as _;
use shed_client::proto::{AgentInfo, AgentsInstall, LsParams, Method, ReadParams};
use shed_ui_core::{Action, Block, Glyph, InputKind, Outcome, Page, Row, Tone, fmt};

use super::{Args, Doors, details, done, empty, fact, section, unknown};
use crate::hub::Hub;
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("agents", |hub, _| hub.agents_page()),
        ("agent", |hub, rest| hub.agent_page(rest)),
        ("secrets", |hub, _| hub.secrets_page()),
    ],
    acts: &[
        ("agent", |hub, verb, args| hub.agent_act(verb, args)),
        ("secret", |hub, verb, args| hub.secret_act(verb, args)),
    ],
};

/// The terminal an agent is installed in.
pub fn install(id: &str) -> String {
    format!("agents-install-{id}")
}

fn name(agent: &AgentInfo) -> String {
    agent.name.clone().unwrap_or_else(|| fmt::agent_name(&agent.id))
}

fn listed(agent: &AgentInfo, installing: bool, first: Option<&String>) -> Row {
    let mut row = Row::new(Glyph::Agent, name(agent)).to(format!("agent/{}", agent.id));
    row = match &agent.installed {
        Some(at) => row.about(format!("Version {}", at.version)).tone(Tone::Good),
        None => row.about("Not installed"),
    };
    if installing {
        row = row.tag("Installing", Tone::Info);
    }
    if first == Some(&agent.id) {
        row = row.tag("Default", Tone::Info);
    }
    let verb = if agent.installed.is_some() { "Update" } else { "Install" };
    if installing {
        row
    } else {
        row.act(Action::new(verb, "agent.install").arg("id", &agent.id))
    }
}

fn speed(medians: &shed_client::proto::Medians) -> Vec<Block> {
    let about = format!("Over its last {} sessions", medians.sessions);
    let row = |name: &str, ms: u64| {
        Row::new(Glyph::Clock, name)
            .about(&about)
            .side(format!("{}.{} s", ms / 1_000, ms % 1_000 / 100))
            .into()
    };
    vec![
        row("Ready in", medians.ready_ms),
        row("First words after", medians.first_token_ms),
    ]
}

impl Hub {
    pub(super) fn installing(&self) -> Vec<String> {
        let running = self.shed().ls(&LsParams {
            labels: BTreeMap::new(),
            ..LsParams::default()
        });
        let running = running.unwrap_or_default().into_iter();
        running.filter(|t| t.exit.is_none()).map(|t| t.name).collect()
    }

    pub(super) fn agents_page(&self) -> Result<Page, Error> {
        let mut agents = self.shed().agents()?;
        agents.sort_by_key(|a| (a.installed.is_none(), name(a).to_lowercase()));
        let running = self.installing();
        let first = self.world().defaults.agent.clone();
        let mut blocks: Vec<Block> = Vec::new();
        let ready = agents.iter().filter(|a| a.installed.is_some()).count();
        for (index, agent) in agents.iter().enumerate() {
            if index == ready {
                blocks.push(section("Available", "You can install these here"));
            }
            let busy = running.contains(&install(&agent.id));
            blocks.push(listed(agent, busy, first.as_ref()).into());
        }
        if ready == 0 {
            blocks.insert(0, empty("Install an agent to start your first thread"));
        }
        let other = Action::new("Install another one", "agent.install")
            .input(super::line("id", "Agent id").hint("An id from the Agent Client Protocol registry"));
        Ok(Page {
            title: "Agents".into(),
            about: "Who works in your threads. One is enough to start. Sign them in under Accounts.".into(),
            actions: vec![other],
            blocks,
            refresh: 5,
            ..Page::default()
        })
    }

    pub(super) fn agent_page(&self, id: &str) -> Result<Page, Error> {
        let agents = self.shed().agents()?;
        let Some(agent) = agents.iter().find(|a| a.id == id) else {
            return fail("shed does not know that agent");
        };
        let busy = self.installing().contains(&install(id));
        let first = self.world().defaults.agent.clone();
        let mut row = listed(agent, busy, first.as_ref());
        row.place = None;
        let mut blocks: Vec<Block> = vec![row.into()];
        blocks.extend(agent.medians.as_ref().map_or_default(speed));
        let mut more: Vec<Block> = Vec::new();
        more.extend(
            agent
                .installed
                .as_ref()
                .map(|at| fact("Installed as", &at.distribution)),
        );
        let read = self.shed().read(&ReadParams {
            name: install(id),
            ..ReadParams::default()
        });
        if let Ok(read) = read
            && !read.text.trim().is_empty()
        {
            more.push(section("Last installation", ""));
            more.push(Block::Code { text: read.text });
        }
        let known = self.world().agents.iter().find(|a| a.id == id).cloned();
        let known = known.unwrap_or_default();
        if !known.models.is_empty() {
            blocks.push(section("Models", ""));
            let model = |m: &shed_ui_core::Named| Row::new(Glyph::None, &m.name).side(&m.id).into();
            blocks.extend(known.models.iter().map(model));
        }
        blocks.extend(if busy { more } else { details(more) });
        let mut actions = Vec::new();
        if known.installed {
            let models = known.models.into_iter().map(|m| (m.id, m.name)).collect();
            let efforts = known.efforts.into_iter().map(|e| (e.clone(), e)).collect();
            actions.push(
                Action::new("Use by default", "agent.default")
                    .arg("id", id)
                    .input(super::pick("model", "Model", Some("The agent's own"), models, None))
                    .input(super::pick("effort", "Effort", Some("The agent's own"), efforts, None)),
            );
        }
        Ok(Page {
            title: name(agent),
            back: Some("agents".into()),
            actions,
            blocks,
            refresh: if busy { 2 } else { 0 },
            ..Page::default()
        })
    }

    pub(super) fn agent_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let id = args.need("id")?.to_owned();
        match verb {
            "install" => {
                let params = AgentsInstall {
                    id: id.clone(),
                    ..AgentsInstall::default()
                };
                self.shed()
                    .call_raw(Method::AgentsInstall, serde_json::to_value(params)?)?;
                Ok(super::go(format!("agent/{id}")))
            }
            "default" => {
                let mut world = self.world();
                let mut defaults = world.defaults.clone();
                (defaults.agent, defaults.model, defaults.effort) = (Some(id), args.some("model"), args.some("effort"));
                world.db.set("defaults", &defaults)?;
                world.defaults = defaults.clone();
                self.emit(shed_ui_core::Event::Defaults { defaults });
                Ok(done("New threads now start with it"))
            }
            _ => unknown(),
        }
    }

    pub(super) fn secrets_page(&self) -> Result<Page, Error> {
        let secrets = self.shed().secrets()?;
        let row = |s: &shed_client::proto::SavedSecret| {
            let at = s
                .saved_at
                .map_or_default(|at| format!("saved {}", fmt::since(crate::now(), at)));
            Row::new(Glyph::Key, &s.name)
                .side(at)
                .act(super::sure("Remove", "secret.remove", "Remove this secret?").arg("name", &s.name))
                .into()
        };
        let mut blocks: Vec<Block> = secrets.iter().map(row).collect();
        if blocks.is_empty() {
            blocks.push(empty("No secrets are saved"));
        }
        blocks.extend(self.vault_blocks());
        let add = Action::new("Save a secret", "secret.save")
            .input(super::line("name", "Name"))
            .input(shed_ui_core::Input::new("value", "Value", InputKind::Secret));
        Ok(Page {
            title: "Secrets".into(),
            about: "Keys your tools and sites need. They stay in this computer's keychain, and a value is never shown again.".into(),
            actions: vec![add],
            blocks,
            ..Page::default()
        })
    }

    pub(super) fn secret_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let name = args.need("name")?;
        let (scope, name) = match name.split_once('/') {
            Some((scope, name)) => (Some(scope), name),
            None => (None, name),
        };
        match verb {
            "save" => self.give_shed(scope, name, args.need("value")?.to_owned())?,
            "remove" => self.shed().secret_rm(scope, name)?,
            _ => return unknown(),
        }
        Ok(done("Done"))
    }
}
