use std::collections::BTreeMap;
use std::path::Path;

use shed_ui_core::{
    Access, Action, Block, Defaults, Glyph, Input, InputKind, Outcome, Page, Project, Reply, Row, Script, fmt,
};

use super::{
    Args, Doors, details, done, empty, extents, fact, go, line, long, pick, publish, scripts, section, sure, switch,
    text, unknown,
};
use crate::hub::Hub;
use crate::repos::{Found, Kind, of_project, workspace};
use crate::{Error, fail};
use shed_ui_forge::git;

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("projects", |hub, rest| {
            if rest == "earlier" {
                hub.before_page()
            } else {
                Ok(hub.projects_page())
            }
        }),
        ("project", |hub, rest| hub.project_page(rest)),
    ],
    acts: &[("project", |hub, verb, args| hub.project_act(verb, args))],
};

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

fn repositories(project: &Project) -> Vec<Block> {
    let act = |name: &str, verb: &str| Action::new(name, format!("project.{verb}")).arg("id", &project.id);
    let row = |f: Found| {
        let path = f.path.display().to_string();
        let name = f.name.clone().unwrap_or_else(|| project.name.clone());
        let row = Row::new(Glyph::Folder, &name).side(git::branch(&f.path).unwrap_or_default());
        let listed = project.folders.iter().find(|p| **p == path);
        match (f.kind, listed) {
            (Kind::Own, _) => row,
            (Kind::Beside, Some(path)) => row.act(act("Remove", "unfolder").arg("path", path)),
            _ => row.act(act("Leave out", "ignore").arg("name", name)),
        }
    };
    let found: Vec<Row> = of_project(project).into_iter().map(row).collect();
    if found.len() < 2 && project.ignored.is_empty() && project.folders.is_empty() {
        return Vec::new();
    }
    let ignored = project.ignored.iter().map(|name| {
        let back = act("Bring back", "unignore").arg("name", name);
        Row::new(Glyph::Folder, name).about("Left out").act(back)
    });
    let title = section(
        "Repositories",
        "Found in the folder, one or two steps in, and added from elsewhere. Threads can work in all of them",
    );
    let rows = found.into_iter().chain(ignored).map(Block::from);
    std::iter::once(title).chain(rows).collect()
}

fn placed(project: &Project, all: &[&Project], at: usize) -> Vec<Action> {
    let act = |name: &str, verb: &str| Action::new(name, format!("project.{verb}")).arg("id", &project.id);
    let fits = |other: &&&Project| other.pinned == project.pinned;
    let near = |step: usize| all.get(at + step).filter(fits);
    let up = at.checked_sub(1).and_then(|i| all.get(i)).filter(fits);
    let down = near(1).map(|_| near(2).map_or("", |p| p.id.as_str()));
    let pin = act(if project.pinned { "Unpin" } else { "Pin" }, "pin");
    let up = up.map(|other| act("Move up", "place").arg("above", &other.id));
    let down = down.map(|above| act("Move down", "place").arg("above", above));
    let archive = act("Archive", "archive");
    [Some(pin), up, down, Some(archive)].into_iter().flatten().collect()
}

impl Hub {
    fn add_folder(&self, id: &str, path: &Path) -> Result<Outcome, Error> {
        let listed = if path.extension().is_some_and(|e| e == "code-workspace") {
            workspace(path)?
        } else {
            vec![path.to_owned()]
        };
        let own = self.world().project(id)?.path.clone();
        let real = listed.iter().filter_map(|p| p.canonicalize().ok());
        let mut new: Vec<String> = real
            .filter(|p| !p.starts_with(&own) && git::is_repo(p))
            .map(|p| p.display().to_string())
            .collect();
        if new.is_empty() {
            return fail("There is no git repository outside the project's folder");
        }
        self.edit_project(id, |p| {
            new.retain(|n| !p.folders.contains(n));
            p.folders.append(&mut new);
        })
    }

    pub(super) fn projects_page(&self) -> Page {
        let world = self.world();
        let twins = |p: &Project| world.projects.iter().filter(|o| o.name == p.name).count() > 1;
        let row = |p: &Project| {
            let count = world
                .threads
                .values()
                .filter(|l| l.record.thread.project.as_ref() == Some(&p.id))
                .count();
            Row::new(Glyph::Folder, &p.name)
                .about(if twins(p) { &p.path } else { "" })
                .side(if count == 1 {
                    "1 thread".to_owned()
                } else {
                    format!("{count} threads")
                })
                .to(format!("project/{}", p.id))
        };
        let (gone, open): (Vec<&Project>, Vec<&Project>) = world.projects.iter().partition(|p| p.archived);
        let mut blocks: Vec<Block> = Vec::new();
        for (at, project) in open.iter().enumerate() {
            let row = placed(project, &open, at).into_iter().fold(row(project), Row::act);
            blocks.push(row.into());
        }
        if blocks.is_empty() {
            blocks.push(empty("Add a folder to start working in it"));
        }
        if !gone.is_empty() {
            blocks.push(section(
                "Archived",
                "Not offered for new threads. Their threads and files stay",
            ));
            let back = |p: &&Project| row(p).act(Action::new("Bring back", "project.archive").arg("id", &p.id));
            blocks.extend(gone.iter().map(back).map(Block::from));
        }
        blocks.push(section("From other apps", ""));
        let earlier = Row::new(Glyph::Chat, "Earlier conversations")
            .about("Take over what you said to Claude and Codex elsewhere")
            .to("projects/earlier");
        blocks.push(earlier.into());
        Page {
            title: "Projects".into(),
            about: "The folders your agents work in.".into(),
            actions: vec![
                Action::new("Add a folder", "project.add").input(line("path", "Folder").hint("~/code/app")),
                publish::new(),
                Action::new("Clone", "project.clone")
                    .input(line("url", "Repository address"))
                    .input(line("parent", "Into this folder").value("~/Projects")),
            ],
            blocks,
            ..Page::default()
        }
    }

    pub(super) fn project_page(&self, id: &str) -> Result<Page, Error> {
        self.learn_shared(id);
        let project = self.world().project(id)?.clone();
        let dir = Path::new(&project.path);
        let remote = git::remote(dir).map(|r| git::plain(&r));
        let agent = project.defaults.as_ref().and_then(|d| d.agent.clone());
        let mut blocks = vec![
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
        blocks.extend(repositories(&project));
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
        blocks.extend(extents::rows(&project));
        blocks.extend(scripts::listed(&project));
        blocks.extend(scripts::shared(&project));
        blocks.extend(self.environment(id)?);
        blocks.extend(self.not_awaited(id));
        let mut more = vec![
            long("Folder", &project.path),
            long("Remote", remote.as_deref().unwrap_or("none")),
            fact("Branch", git::branch(dir).as_deref().unwrap_or("not a git repository")),
        ];
        let others = of_project(&project).into_iter().filter(|f| f.kind != Kind::Own);
        more.extend(others.map(|f| long(f.name.as_deref().unwrap_or_default(), f.path.display().to_string())));
        blocks.extend(details(more));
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

    fn not_awaited(&self, id: &str) -> Vec<Block> {
        let commands = self.world().spared_in(id);
        let row = |command: &String| {
            let back = Action::new("Wait again", "project.await")
                .arg("id", id)
                .arg("command", command);
            Block::from(Row::new(Glyph::None, fmt::plain(command, 80)).act(back))
        };
        let title = section(
            "Commands nobody waits for",
            "A thread is done although one of these still runs",
        );
        let rows: Vec<Block> = commands.iter().map(row).collect();
        let title = (!rows.is_empty()).then_some(title);
        title.into_iter().chain(rows).collect()
    }

    fn project_actions(&self, project: &Project) -> Vec<Action> {
        let act = |name: &str, verb: &str| Action::new(name, format!("project.{verb}")).arg("id", &project.id);
        let defaults = project.defaults.clone().unwrap_or_default();
        let agents = self.agent_choices();
        let publish = self.publish_form(project);
        let mut all = vec![
            act("Rename", "rename").input(line("name", "Name").value(&project.name)),
            act("Change the folder", "move").input(line("path", "Where it is now").value(&project.path)),
            act("Add a folder", "folder").input(
                line("path", "A repository elsewhere, or a workspace file")
                    .hint("~/code/web or ~/code/shop.code-workspace"),
            ),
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
            extents::form(project),
            scripts::form("Add a script", &project.id, &Script::default()),
            self.guide_wishes(&project.id),
            act("Set a value", "set")
                .input(line("name", "Name").hint("API_KEY"))
                .input(Input::new("value", "Value", InputKind::Secret).hint("Or op://vault/item/field from 1Password")),
            sure(
                "Remove",
                "project.remove",
                "Take this project off the list? Its folder and threads stay.",
            )
            .arg("id", &project.id),
        ];
        if let Some(publish) = publish {
            all.insert(0, publish);
        }
        all
    }

    pub(super) fn edit_project(&self, id: &str, change: impl FnOnce(&mut Project)) -> Result<Outcome, Error> {
        self.change_project(id, change).map(|_| done("Saved"))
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
            "add" => return added(self.take_project(&crate::calls::expand(args.need("path")?))?),
            "clone" => {
                let at = git::clone(args.need("url")?, &crate::calls::expand(args.need("parent")?))?;
                return added(self.take_project(&at)?);
            }
            "new" => {
                let parent = crate::calls::expand(args.need("parent")?);
                return added(self.new_project(args.need("name")?, &parent, args.on("publish"))?);
            }
            "takeover" => return self.take_before(args),
            _ => {}
        }
        let id = args.need("id")?;
        match verb {
            "rename" => self.rename_project(id, args.need("name")?).map(|_| done("Saved")),
            "move" => self
                .move_project(id, &crate::calls::expand(args.need("path")?))
                .map(|_| done("Saved")),
            "await" => self.wait_again_for(id, args.need("command")?).map(|()| done("Saved")),
            "remove" => self.remove_project(id).map(|_| go("projects")),
            "pin" => self.edit_project(id, |p| p.pinned = !p.pinned),
            "archive" => self.edit_project(id, |p| p.archived = !p.archived),
            "place" => self
                .place_project(id, args.some("above").as_deref())
                .map(|_| done("Moved")),
            "setup" => self.edit_project(id, |p| args.get("setup").clone_into(&mut p.setup)),
            "files" => self.set_files(id, args),
            "defaults" => self.edit_project(id, |p| {
                p.defaults = args.some("agent").map(|agent| Defaults {
                    agent: Some(agent),
                    model: args.some("model"),
                    effort: None,
                    access: access_of(args),
                    worktree: args.on("worktree"),
                });
            }),
            "folder" => self.add_folder(id, &crate::calls::expand(args.need("path")?)),
            "unfolder" => self.edit_project(id, |p| p.folders.retain(|f| f != args.get("path"))),
            "ignore" => self.edit_project(id, |p| p.ignored.push(args.get("name").to_owned())),
            "unignore" => self.edit_project(id, |p| p.ignored.retain(|n| n != args.get("name"))),
            "script" => self.set_script(id, args),
            "set" => {
                let name = args.need("name")?.to_owned();
                if !valid(&name) {
                    return fail("A name has letters, digits and _ only, and does not start with a digit");
                }
                let value = args.need("value")?.to_owned();
                self.change_values(id, |v| drop(v.insert(name, value)))
            }
            "publish" => self.publish_as(id, args),
            "unset" => self.change_values(id, |v| drop(v.remove(args.get("name")))),
            "trust" => self.trust_shared(id, args),
            "unscript" => self.edit_project(id, |p| p.scripts.retain(|s| s.name != args.get("name"))),
            _ => unknown(),
        }
    }
}
