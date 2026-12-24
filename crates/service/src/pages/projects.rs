use std::collections::BTreeMap;
use std::path::Path;

use shed_ui_core::{
    Access, Action, Block, Defaults, Event, Glyph, Input, InputKind, Outcome, Page, Project, Reply, Row, Script,
};

use super::{Args, done, empty, go, line, pick, section, sure, switch, text, unknown};
use crate::hub::Hub;
use crate::{Error, fail};
use shed_ui_forge::git;

/// The choice between asking first and full access.
pub fn access(now: Access) -> shed_ui_core::Input {
    let ways = [("ask", "Ask first"), ("full", "Full access")];
    let now = if now == Access::Full { "full" } else { "ask" };
    pick(
        "access",
        "Access",
        None,
        ways.map(|(id, name)| (id.to_owned(), name.to_owned())).to_vec(),
        Some(now),
    )
}

pub fn access_of(args: &Args) -> Access {
    if args.get("access") == "full" {
        Access::Full
    } else {
        Access::Ask
    }
}

fn valid(name: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    !name.is_empty() && name.chars().all(word) && !name.starts_with(|c: char| c.is_ascii_digit())
}

impl Hub {
    pub(super) fn projects_page(&self) -> Page {
        let world = self.world();
        let row = |p: &Project| {
            let count = world
                .threads
                .values()
                .filter(|l| l.record.thread.project.as_ref() == Some(&p.id))
                .count();
            Row::new(Glyph::Folder, &p.name)
                .about(&p.path)
                .side(if count == 1 {
                    "1 thread".to_owned()
                } else {
                    format!("{count} threads")
                })
                .to(format!("project/{}", p.id))
                .into()
        };
        let mut blocks: Vec<Block> = world.projects.iter().map(row).collect();
        if blocks.is_empty() {
            blocks.push(empty("Add a folder to start working in it"));
        }
        Page {
            title: "Projects".into(),
            actions: vec![
                Action::new("Add a folder", "project.add").input(line("path", "Folder").hint("~/code/app")),
                Action::new("Clone", "project.clone")
                    .input(line("url", "Repository address"))
                    .input(line("parent", "Into this folder").value("~/Projects")),
            ],
            blocks,
            ..Page::default()
        }
    }

    pub(super) fn project_page(&self, id: &str) -> Result<Page, Error> {
        let project = self.world().project(id)?.clone();
        let dir = Path::new(&project.path);
        let remote = git::remote(dir).map(|r| git::plain(&r));
        let fact = |name: &str, value: &str| Block::from(Row::new(Glyph::None, name).side(value));
        let agent = project.defaults.as_ref().and_then(|d| d.agent.clone());
        let mut blocks = vec![
            fact("Folder", &project.path),
            fact("Remote", remote.as_deref().unwrap_or("none")),
            fact("Branch", git::branch(dir).as_deref().unwrap_or("not a git repository")),
            section("New threads", "What they start with here"),
            fact("Agent", agent.as_deref().unwrap_or("the same as everywhere")),
        ];
        if let Some(defaults) = &project.defaults {
            blocks.push(fact("Model", defaults.model.as_deref().unwrap_or("the agent's own")));
            let access = if defaults.access == Access::Full {
                "Full access"
            } else {
                "Ask first"
            };
            blocks.push(fact("Access", access));
            blocks.push(fact("Own worktree", if defaults.worktree { "Yes" } else { "No" }));
        }
        blocks.push(section(
            "Prepare a worktree",
            "Runs in every new worktree before the agent starts",
        ));
        blocks.push(if project.setup.is_empty() {
            empty("Nothing runs")
        } else {
            Block::Code {
                text: project.setup.clone(),
            }
        });
        blocks.push(section("Scripts", "One click in a thread's terminal"));
        blocks.extend(project.scripts.iter().map(|s| {
            let drop_it = sure("Remove", "project.unscript", "Remove this script?")
                .arg("id", id)
                .arg("name", &s.name);
            Row::new(Glyph::Terminal, &s.name).about(&s.command).act(drop_it).into()
        }));
        if project.scripts.is_empty() {
            blocks.push(empty("No scripts yet"));
        }
        blocks.extend(self.environment(id)?);
        Ok(Page {
            title: project.name.clone(),
            back: Some("projects".into()),
            actions: self.project_actions(&project),
            blocks,
            ..Page::default()
        })
    }

    fn environment(&self, id: &str) -> Result<Vec<Block>, Error> {
        let mut blocks = vec![section(
            "Environment",
            "Values for agents, terminals and the preparation, kept on this computer and never shown again",
        )];
        let values = self.world().values_of(Some(id))?;
        blocks.extend(values.keys().map(|name| {
            let drop_it = sure("Remove", "project.unset", "Remove this value?")
                .arg("id", id)
                .arg("name", name);
            Row::new(Glyph::Key, name).act(drop_it).into()
        }));
        if values.is_empty() {
            blocks.push(empty("No values yet"));
        }
        Ok(blocks)
    }

    fn project_actions(&self, project: &Project) -> Vec<Action> {
        let act = |name: &str, verb: &str| Action::new(name, format!("project.{verb}")).arg("id", &project.id);
        let defaults = project.defaults.clone().unwrap_or_default();
        let agents = self.agent_choices();
        vec![
            act("Rename", "rename").input(line("name", "Name").value(&project.name)),
            act("New thread defaults", "defaults")
                .input(pick(
                    "agent",
                    "Agent",
                    Some("The same as everywhere"),
                    agents,
                    defaults.agent.as_deref(),
                ))
                .input(
                    line("model", "Model id")
                        .hint("Empty for the agent's own")
                        .value(defaults.model.unwrap_or_default()),
                )
                .input(access(defaults.access))
                .input(switch("worktree", "In its own worktree", defaults.worktree)),
            act("Preparation", "setup").input(text("setup", "Shell command").value(&project.setup)),
            act("Add a script", "script")
                .input(line("name", "Name").hint("Test"))
                .input(line("command", "Command").hint("cargo test")),
            act("Set a value", "set")
                .input(line("name", "Name").hint("API_KEY"))
                .input(Input::new("value", "Value", InputKind::Secret)),
            sure(
                "Remove",
                "project.remove",
                "Take this project off the list? Its folder and threads stay.",
            )
            .arg("id", &project.id),
        ]
    }

    fn change_project(&self, id: &str, change: impl FnOnce(&mut Project)) -> Result<Outcome, Error> {
        let mut world = self.world();
        let Some(project) = world.projects.iter_mut().find(|p| p.id == id) else {
            return fail("That project is gone");
        };
        change(project);
        let project = project.clone();
        world.db.save_project(&project)?;
        self.emit(Event::Project { project });
        Ok(done("Saved"))
    }

    fn change_values(&self, id: &str, change: impl FnOnce(&mut BTreeMap<String, String>)) -> Result<Outcome, Error> {
        let world = self.world();
        world.project(id)?;
        let mut values = world.values_of(Some(id))?;
        change(&mut values);
        world.db.set(&format!("values/{id}"), &values)?;
        Ok(done("Saved. Terminals and agents started from now on have it"))
    }

    pub(super) fn project_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let added = |reply| match reply {
            Reply::Project { project } => Ok(go(format!("project/{}", project.id))),
            _ => unknown(),
        };
        match verb {
            "add" => return added(self.add_project(&crate::calls::expand(args.need("path")?))?),
            "clone" => {
                let at = git::clone(args.need("url")?, &crate::calls::expand(args.need("parent")?))?;
                return added(self.add_project(&at)?);
            }
            _ => {}
        }
        let id = args.need("id")?;
        match verb {
            "rename" => self.rename_project(id, args.need("name")?).map(|_| done("Saved")),
            "remove" => self.remove_project(id).map(|_| go("projects")),
            "setup" => self.change_project(id, |p| args.get("setup").clone_into(&mut p.setup)),
            "defaults" => self.change_project(id, |p| {
                p.defaults = args.some("agent").map(|agent| Defaults {
                    agent: Some(agent),
                    model: args.some("model"),
                    effort: None,
                    access: access_of(args),
                    worktree: args.on("worktree"),
                });
            }),
            "script" => {
                let script = Script {
                    name: args.need("name")?.to_owned(),
                    command: args.need("command")?.to_owned(),
                };
                self.change_project(id, |p| {
                    p.scripts.retain(|s| s.name != script.name);
                    p.scripts.push(script);
                })
            }
            "set" => {
                let name = args.need("name")?.to_owned();
                if !valid(&name) {
                    return fail("A name has letters, digits and _ only, and does not start with a digit");
                }
                let value = args.need("value")?.to_owned();
                self.change_values(id, |v| drop(v.insert(name, value)))
            }
            "unset" => self.change_values(id, |v| drop(v.remove(args.get("name")))),
            "unscript" => self.change_project(id, |p| p.scripts.retain(|s| s.name != args.get("name"))),
            _ => unknown(),
        }
    }
}
