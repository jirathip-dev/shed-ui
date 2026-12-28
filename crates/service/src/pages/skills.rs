use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use shed_ui_core::{Action, Block, Glyph, Input, Outcome, Page, Row, Tone};

use super::{Args, Doors, details, done, empty, line, long, pick, section, unknown};
use crate::Error;
use crate::hub::Hub;
use crate::skills::{Hidden, within};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("skills", |hub, _| Ok(hub.skills_page()))],
    acts: &[("skill", |hub, verb, args| hub.skill_act(verb, args))],
};

const LONG: usize = 220;

#[derive(Default)]
struct Known {
    about: String,
    mine: bool,
    projects: BTreeSet<String>,
}

fn row(name: &str, known: &Known, hidden: &Hidden, projects: &[(String, String)]) -> Block {
    let act = |title: &str, verb: &str| Action::new(title, format!("skill.{verb}")).arg("name", name);
    let mut about: String = known.about.chars().take(LONG).collect();
    if about.len() < known.about.len() {
        about.push('…');
    }
    let mut row = Row::new(Glyph::Agent, name).about(about);
    if !known.mine {
        for project in &known.projects {
            row = row.tag(format!("In {project}"), Tone::Plain);
        }
    }
    let off = hidden.every.contains(name);
    row = if off {
        row.tag("Hidden", Tone::Plain).act(act("Show", "show"))
    } else {
        row.act(act("Hide", "hide"))
    };
    for (id, project) in projects {
        match hidden.projects.get(id).and_then(|own| own.get(name)) {
            Some(true) => row = row.tag(format!("Hidden in {project}"), Tone::Plain),
            Some(false) => row = row.tag(format!("Shown in {project}"), Tone::Good),
            None => {}
        }
    }
    if !projects.is_empty() {
        let ways = [("", "As everywhere"), ("hide", "Hidden"), ("show", "Shown")];
        let ways = ways.map(|(id, name)| (id.to_owned(), name.to_owned()));
        row = row.act(
            act("In a project", "project")
                .input(pick("project", "Project", None, projects.to_vec(), None))
                .input(Input::choice("way", "This skill is", ways)),
        );
    }
    row.into()
}

impl Hub {
    fn known_skills(&self, hidden: &Hidden) -> BTreeMap<String, Known> {
        let mut all: BTreeMap<String, Known> = BTreeMap::new();
        for skill in within(&self.config.home) {
            let known = all.entry(skill.name).or_default();
            (known.mine, known.about) = (true, skill.about);
        }
        let projects = self.world().projects.clone();
        for project in projects.iter().filter(|p| !p.archived) {
            for skill in within(Path::new(&project.path)) {
                let known = all.entry(skill.name).or_default();
                known.projects.insert(project.name.clone());
                if known.about.is_empty() {
                    known.about = skill.about;
                }
            }
        }
        let own = projects.iter().filter_map(|p| hidden.projects.get(&p.id));
        let own = own.flat_map(BTreeMap::keys);
        for name in hidden.every.iter().chain(own) {
            all.entry(name.clone()).or_default();
        }
        all
    }

    pub(super) fn skills_page(&self) -> Page {
        let hidden = self.world().hidden();
        let projects = self.project_choices();
        let known = self.known_skills(&hidden);
        let (off, on): (Vec<_>, Vec<_>) = known.iter().partition(|(name, _)| hidden.every.contains(*name));
        let mut blocks = Vec::new();
        for (title, some) in [("Hidden", off), ("Agents can use", on)] {
            if !some.is_empty() {
                blocks.push(section(title, ""));
                blocks.extend(some.into_iter().map(|(n, k)| row(n, k, &hidden, &projects)));
            }
        }
        if blocks.is_empty() {
            blocks.push(empty("No skills in your home or project folders"));
        }
        blocks.extend(details(vec![long(
            "Which agents follow this",
            "Claude and Codex. Others have no way to hide a skill, and Claude keeps those of its plugins. No file is \
             changed",
        )]));
        Page {
            title: "Skills".into(),
            about: "What your agents know how to do. Hide one you do not want, from their next start on.".into(),
            actions: vec![
                Action::new("Hide by name", "skill.hide").input(line("name", "Name").hint("One that is not listed")),
            ],
            blocks,
            ..Page::default()
        }
    }

    pub(super) fn skill_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let name = args.need("name")?.trim_start_matches(['/', '$']);
        let mut hidden = self.world().hidden();
        match verb {
            "hide" => drop(hidden.every.insert(name.to_owned())),
            "show" => drop(hidden.every.remove(name)),
            "project" => {
                let project = args.need("project")?;
                self.world().project(project)?;
                let off = args.some("way").map(|way| way == "hide");
                hidden.put(project, name, off);
            }
            _ => return unknown(),
        }
        self.hide(&hidden)?;
        Ok(done("Saved. Agents follow at their next start"))
    }
}
