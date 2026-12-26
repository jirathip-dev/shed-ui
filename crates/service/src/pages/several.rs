use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;
use shed_ui_core::{Action, Outcome, Project};
use shed_ui_forge::{Can, Move, number, text};

use super::{Args, Doors, done, switch};
use crate::hub::Hub;
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("several", |hub, verb, args| hub.several_act(verb, args))],
};

impl Hub {
    pub(super) fn close_several(&self, found: &[(Project, Value)]) -> Option<Action> {
        let folders: BTreeMap<&str, &str> = found.iter().map(|(p, _)| (p.id.as_str(), p.path.as_str())).collect();
        let closes = |(_, path): &(&str, &str)| {
            let forge = self.forge_of(Path::new(path));
            forge.is_some_and(|f| f.can().contains(&Can::Close))
        };
        let closing: BTreeSet<&str> = folders.into_iter().filter(closes).map(|(id, _)| id).collect();
        let fits = |(project, pull): &&(Project, Value)| {
            closing.contains(project.id.as_str()) && text(pull, "/state") == "OPEN"
        };
        let open: Vec<_> = found.iter().filter(fits).collect();
        if open.len() < 2 {
            return None;
        }
        let form = Action::new("Close several", "several.close")
            .confirm("Close the chosen pull requests without merging them?");
        let one = |(project, pull): &&(Project, Value)| {
            let number = number(pull, "/number");
            let name = format!("{} #{number} · {}", project.name, text(pull, "/title"));
            switch(&format!("{}/{number}", project.id), &name, false)
        };
        Some(open.iter().map(one).fold(form, Action::input))
    }

    pub(super) fn several_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        if verb != "close" {
            return super::unknown();
        }
        let chosen: Vec<(&str, u64)> = args
            .all_on()
            .filter_map(|key| key.rsplit_once('/'))
            .filter_map(|(project, number)| Some((project, number.parse().ok()?)))
            .collect();
        if chosen.is_empty() {
            return fail("Choose at least one");
        }
        let (mut closed, mut wrong) = (0_usize, Vec::new());
        for (project, number) in chosen {
            let (_, dir) = self.at_project(project)?;
            match self.forge_at(&dir)?.change(number, Move::Close) {
                Ok(()) => closed += 1,
                Err(e) => wrong.push(format!("#{number}: {e}")),
            }
        }
        if wrong.is_empty() {
            return Ok(done(if closed == 1 {
                "Closed one".to_owned()
            } else {
                format!("Closed {closed}")
            }));
        }
        fail(format!("Closed {closed}. These stayed open. {}", wrong.join(". ")))
    }
}
