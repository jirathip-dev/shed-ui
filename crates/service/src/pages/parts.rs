use std::sync::Arc;

use shed_ui_core::call::StartThread;
use shed_ui_core::page::Part;
use shed_ui_core::{Action, Arg, Block, Glyph, Input, InputKind, Outcome, Page, Project, Row, Tab, menu};

use super::ENTRIES;
use crate::hub::Hub;
use crate::own::OVER;
use crate::{Error, fail};

type Show = fn(&Arc<Hub>, &str) -> Result<Page, Error>;
type Act = fn(&Arc<Hub>, &str, &Args) -> Result<Outcome, Error>;

/// What one file answers: the places it shows and the actions it does, each by its first word.
pub struct Doors {
    pub shows: &'static [(&'static str, Show)],
    pub acts: &'static [(&'static str, Act)],
}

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

    /// The number of the asking that is answered. None when nobody says it.
    pub fn asking(&self) -> Result<Option<u64>, Error> {
        match self.get("asking") {
            "" => Ok(None),
            number => number.parse().map(Some).map_err(|_| Error(OVER.into())),
        }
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

/// What only some people need to know, such as an address or a folder, at the end of a page.
pub fn details(blocks: Vec<Block>) -> Vec<Block> {
    let title = (!blocks.is_empty()).then(|| section("Details", ""));
    title.into_iter().chain(blocks).collect()
}

pub fn fact(name: &str, value: impl Into<String>) -> Block {
    Row::new(Glyph::None, name).side(value).into()
}

/// A fact that may be long, such as a folder or an address.
pub fn long(name: &str, value: impl Into<String>) -> Block {
    Row::new(Glyph::None, name).about(value).into()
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

pub(super) fn halves(rest: &str) -> (&str, &str) {
    rest.split_once('/').unwrap_or((rest, ""))
}

impl Hub {
    /// Describe a screen.
    pub fn page(self: &Arc<Self>, place: &str) -> Result<Page, Error> {
        let (head, rest) = halves(place);
        let known = ENTRIES.iter().flat_map(|e| e.shows).find(|(name, _)| *name == head);
        let Some((_, show)) = known else {
            return fail("There is no such page");
        };
        let mut page = show(self, rest)?;
        place.clone_into(&mut page.place);
        if page.tabs.is_empty() {
            let tab = |part: &Part| Tab {
                name: part.name.to_owned(),
                place: part.place.to_owned(),
                on: part.place == place,
            };
            page.tabs = menu::beside(place).iter().map(tab).collect();
        }
        page.back = page.back.or_else(|| menu::above(place).map(str::to_owned));
        Ok(page)
    }

    /// Do what a page offered.
    pub fn act(self: &Arc<Self>, act: &str, args: Vec<Arg>) -> Result<Outcome, Error> {
        let args = Args(args);
        crate::gone::refuse_act(act, &args)?;
        let (head, verb) = act.split_once('.').unwrap_or((act, ""));
        if head == "ask" {
            let (thread, ask) = (args.need("thread")?, args.need("ask")?);
            let of_tool = self.world().is_of_tool(thread, ask);
            let asking = if of_tool { None } else { args.asking()? };
            self.fill_ask(thread, (ask, asking), args.0.clone())?;
            return Ok(done("Given to the agent"));
        }
        let known = ENTRIES.iter().flat_map(|e| e.acts).find(|(name, _)| *name == head);
        known.map_or_else(unknown, |(_, run)| run(self, verb, &args))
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
            return fail("Install an agent first, under Settings, Agents and accounts");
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::ENTRIES;

    #[test]
    fn a_page_or_an_action_belongs_to_one_file() {
        let (mut shows, mut acts) = (BTreeSet::new(), BTreeSet::from(["ask"]));
        for entry in ENTRIES {
            assert!(!entry.shows.is_empty() || !entry.acts.is_empty());
            assert!(entry.shows.iter().all(|(name, _)| shows.insert(name)), "{shows:?}");
            assert!(entry.acts.iter().all(|(name, _)| acts.insert(name)), "{acts:?}");
        }
    }
}
