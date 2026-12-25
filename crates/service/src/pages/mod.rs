mod accounts;
mod agents;
mod chrome;
mod computers;
mod edits;
mod extents;
mod flows;
mod github;
mod going;
mod guests;
mod guides;
mod health;
mod hooks;
mod issues;
mod linked;
mod machines;
mod models;
pub mod moves;
mod old;
mod outside;
mod patches;
mod pens;
mod phones;
mod projects;
mod publish;
mod pulls;
mod push;
mod schedules;
mod scratch;
mod scripts;
mod several;
mod sites;
mod skills;
mod speech;
mod stacks;
mod system;
mod tools;
mod trackers;
mod usage;
mod vault;
mod views;
mod welcome;
mod widgets;
mod work;
mod workflows;
mod writing;

use std::sync::Arc;

use shed_ui_core::call::StartThread;
use shed_ui_core::{Action, Arg, Block, Input, InputKind, Outcome, Page, Project, Tab};

use crate::hub::Hub;
use crate::{Error, fail};

pub use computers::link_form;

/// The values an action came back with.
pub struct Args(pub Vec<Arg>);

impl Args {
    pub fn get(&self, key: &str) -> &str {
        self.0.iter().rfind(|a| a.key == key).map_or("", |a| a.value.trim())
    }

    pub fn need(&self, key: &str) -> Result<&str, Error> {
        match self.get(key) {
            "" => fail(format!("Fill in “{key}” first")),
            value => Ok(value),
        }
    }

    pub fn some(&self, key: &str) -> Option<String> {
        Some(self.get(key).to_owned()).filter(|v| !v.is_empty())
    }

    pub fn on(&self, key: &str) -> bool {
        self.get(key) == "true"
    }

    /// The names of the switches that are on.
    pub fn all_on(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter(|a| a.value == "true").map(|a| a.key.as_str())
    }

    pub fn number(&self, key: &str) -> Result<u64, Error> {
        self.need(key)?
            .parse()
            .map_err(|_| Error(format!("“{key}” must be a whole number")))
    }
}

pub fn done(text: impl Into<String>) -> Outcome {
    Outcome {
        text: Some(text.into()),
        ..Outcome::default()
    }
}

pub fn go(place: impl Into<String>) -> Outcome {
    Outcome {
        place: Some(place.into()),
        ..Outcome::default()
    }
}

pub fn section(title: impl Into<String>, about: impl Into<String>) -> Block {
    Block::Section {
        title: title.into(),
        about: about.into(),
    }
}

pub fn empty(text: impl Into<String>) -> Block {
    Block::Empty { text: text.into() }
}

pub fn tabs(place: &str, on: &str, names: &[(&str, &str)]) -> Vec<Tab> {
    let tab = |(id, name): &(&str, &str)| Tab {
        name: (*name).to_owned(),
        place: format!("{place}/{id}"),
        on: *id == on,
    };
    names.iter().map(tab).collect()
}

pub fn switch(key: &str, label: &str, on: bool) -> Input {
    Input::new(key, label, InputKind::Switch).value(on.to_string())
}

pub fn line(key: &str, label: &str) -> Input {
    Input::new(key, label, InputKind::Line)
}

pub fn text(key: &str, label: &str) -> Input {
    Input::new(key, label, InputKind::Text)
}

/// One of `known`, or `none` when a blank choice is offered.
pub fn pick(key: &str, label: &str, blank: Option<&str>, known: Vec<(String, String)>, now: Option<&str>) -> Input {
    let first = blank.map(|name| (String::new(), name.to_owned()));
    let input = Input::choice(key, label, first.into_iter().chain(known));
    match now {
        Some(now) => input.value(now),
        None => input,
    }
}

/// Refuse a place whose number is not one, since it goes to a command line.
pub fn whole(number: &str) -> Result<u64, Error> {
    number.parse().map_err(|_| Error("There is no such page".into()))
}

/// What there is to say, with dots between.
pub fn joined<const N: usize>(parts: [String; N]) -> String {
    let said = parts.into_iter().filter(|p| !p.is_empty());
    said.collect::<Vec<_>>().join(" · ")
}

fn halves(rest: &str) -> (&str, &str) {
    rest.split_once('/').unwrap_or((rest, ""))
}

impl Hub {
    /// Describe a screen.
    pub fn page(self: &Arc<Self>, place: &str) -> Result<Page, Error> {
        let (head, rest) = halves(place);
        let mut page = match head {
            "pulls" => Ok(self.list_page(&pulls::LIST, rest)),
            "pull" => self.pull_page(rest),
            "issues" => Ok(self.issues_page(rest)),
            "issue" => self.issue_page(rest),
            "usage" => Ok(self.usage_page(rest)),
            "workflows" => Ok(self.workflows_page()),
            "workflow" => self.workflow_page(rest),
            "flow" => self.flow_page(rest),
            "flowrun" => self.flow_run_page(rest),
            "run" => self.run_page(rest),
            "schedules" => Ok(self.schedules_page()),
            "schedule" => self.schedule_page(rest),
            "threads" => Ok(self.threads_page(rest)),
            "projects" if rest == "earlier" => self.before_page(),
            "projects" => Ok(self.projects_page()),
            "project" => self.project_page(rest),
            "worktrees" => Ok(self.worktrees_page()),
            "storage" => self.storage_page(),
            "scratch" => Ok(self.scratch_page()),
            pens::PLACE => Ok(self.pens_page()),
            speech::PLACE => Ok(self.speech_page()),
            push::PLACE => self.push_page(),
            "source" => Ok(self.source_page()),
            "agents" => self.agents_page(),
            "agent" => self.agent_page(rest),
            "accounts" => self.accounts_page(),
            "account" => self.account_page(rest),
            "secrets" => self.secrets_page(),
            "tools" => Ok(self.tools_page()),
            "skills" => Ok(self.skills_page()),
            "tracker" => self.tracker_page(rest),
            "outside" => Ok(self.outside_page()),
            "guests" => Ok(self.guests_page()),
            chrome::PLACE => Ok(self.chrome_page()),
            "phones" => Ok(self.phones_page(rest)),
            "phone" => self.phone_page(rest),
            "guest" => self.guest_page(rest),
            "machines" => self.machines_page(),
            "machine" => self.machine_page(rest),
            "computer" => self.computer_page(rest),
            "far" => self.far_page(rest),
            "move" => self.going_page(rest),
            "tasks" => Self::tasks_page(),
            "log" => Ok(self.log_page(rest)),
            "diagnostics" => self.diagnostics_page(),
            "welcome" => Ok(self.welcome_page()),
            "widgets" => Ok(self.widgets_page()),
            "licences" => Ok(system::licences_page()),
            _ => fail("There is no such page"),
        }?;
        place.clone_into(&mut page.place);
        Ok(page)
    }

    /// Do what a page offered.
    pub fn act(self: &Arc<Self>, act: &str, args: Vec<Arg>) -> Result<Outcome, Error> {
        let args = Args(args);
        let (head, verb) = act.split_once('.').unwrap_or((act, ""));
        match head {
            "pull" => self.pull_act(verb, &args),
            "health" => self.health_act(verb, &args),
            "github" => self.github_act(verb, &args),
            "usage" => self.usage_act(verb, &args),
            "several" => self.several_act(verb, &args),
            "stack" => self.stack_act(verb, &args),
            "issue" => self.issue_act(verb, &args),
            "linked" => self.linked_act(verb, &args),
            "workflow" => self.workflow_act(verb, &args),
            "flow" => self.flow_act(verb, &args),
            "run" => self.run_act(verb, &args),
            "schedule" => self.schedule_act(verb, &args),
            "hooks" => self.hooks_act(verb, &args),
            "threads" => self.threads_act(verb, &args),
            "project" => self.project_act(verb, &args),
            "storage" => self.storage_act(verb, &args),
            "agent" => self.agent_act(verb, &args),
            "account" => self.account_act(verb, &args),
            "site" => self.site_act(verb, &args),
            "secret" => self.secret_act(verb, &args),
            "tool" => self.tool_act(verb, &args),
            "skill" => self.skill_act(verb, &args),
            "tracker" => self.tracker_act(verb, &args),
            "outside" => self.outside_act(verb, &args),
            "guest" => self.guest_act(verb, &args),
            chrome::PLACE => self.chrome_act(verb, &args),
            "phone" => self.phone_act(verb, &args),
            "machine" => self.machine_act(verb, &args),
            "computer" => self.computer_act(verb, &args),
            "far" => self.far_act(verb, &args),
            "move" => self.going_act(verb, &args),
            "review" => self.review_act(verb, &args),
            "guide" => self.guide_act(verb, &args),
            "view" => self.view_act(verb, &args),
            "welcome" => self.welcome_act(verb, &args),
            "widgets" => self.widgets_act(verb, &args),
            "writer" => self.writer_act(verb, &args),
            "speech" => self.speech_act(verb, &args),
            "pen" => self.pen_act(verb, &args),
            push::PLACE => self.push_act(verb, &args),
            "vault" => self.vault_act(verb, &args),
            "ask" => {
                self.fill_ask(args.need("thread")?, args.need("ask")?, args.0.clone())?;
                Ok(done("Given to the agent"))
            }
            _ => unknown(),
        }
    }

    pub(super) fn project_choices(&self) -> Vec<(String, String)> {
        let world = self.world();
        let name = |p: &Project| {
            if p.archived {
                format!("{} (archived)", p.name)
            } else {
                p.name.clone()
            }
        };
        world.projects.iter().map(|p| (p.id.clone(), name(p))).collect()
    }

    pub(super) fn place_choices(&self) -> Vec<(String, String)> {
        self.places().into_iter().map(|p| (p.id, p.name)).collect()
    }

    pub(super) fn agent_choices(&self) -> Vec<(String, String)> {
        let world = self.world();
        let ready = world.agents.iter().filter(|a| a.installed);
        ready.map(|a| (a.id.clone(), a.name.clone())).collect()
    }

    /// A thread with the project's defaults and no prompt yet.
    pub fn starting(&self, project: Option<&Project>) -> Result<StartThread, Error> {
        let world = self.world();
        let defaults = project.map_or_else(|| world.defaults.clone(), |p| p.starts(&world.defaults));
        let ready = |id: &String| world.agents.iter().any(|a| a.installed && a.id == *id);
        let first = world.agents.iter().find(|a| a.installed).map(|a| a.id.clone());
        let Some(agent) = defaults.agent.clone().filter(ready).or(first) else {
            return fail("Install an agent first, under Settings, Agents");
        };
        let same = defaults.agent.as_ref() == Some(&agent);
        Ok(StartThread {
            project: project.map(|p| p.id.clone()),
            agent,
            model: defaults.model.filter(|_| same),
            effort: defaults.effort.filter(|_| same),
            access: defaults.access,
            worktree: defaults.worktree,
            ..StartThread::default()
        })
    }
}

pub fn unknown() -> Result<Outcome, Error> {
    fail("The service does not know that action")
}

/// An action whose only question is whether you are sure.
pub fn sure(name: &str, act: &str, question: impl Into<String>) -> Action {
    Action::new(name, act).confirm(question).tone(shed_ui_core::Tone::Bad)
}
