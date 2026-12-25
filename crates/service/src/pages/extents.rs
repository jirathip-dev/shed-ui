use shed_ui_core::shared::{Extent, Modules};
use shed_ui_core::{Action, Block, Glyph, Outcome, Project, Row};

use super::{Args, pick, text};
use crate::Error;
use crate::hub::Hub;

const MODULES: [(&str, &str, Modules); 3] = [
    ("all", "All, also those inside others", Modules::All),
    ("top", "Only its own", Modules::Top),
    ("skip", "None", Modules::Skip),
];

pub fn form(project: &Project) -> Action {
    let known = MODULES
        .iter()
        .map(|(id, name, _)| ((*id).to_owned(), (*name).to_owned()));
    let own = project.files.as_ref();
    let now = own.and_then(|f| MODULES.iter().find(|(_, _, m)| *m == f.modules));
    Action::new("Worktree files", "project.files")
        .arg("id", &project.id)
        .input(pick(
            "modules",
            "Submodules",
            Some("As the project's file says"),
            known.collect(),
            now.map(|(id, ..)| *id),
        ))
        .input(
            text("parts", "Only these files, a git pattern on each line")
                .hint("Empty for all of them")
                .value(own.map_or_default(|f| f.parts.join("\n")))
                .only("modules", &["all", "top", "skip"]),
        )
}

pub fn rows(project: &Project) -> Vec<Block> {
    let extent = project.extent();
    let modules = MODULES.iter().find(|(_, _, m)| *m == extent.modules);
    let mut out = Vec::new();
    if extent.modules != Modules::All {
        out.extend(modules.map(|(_, name, _)| Row::new(Glyph::None, "Submodules").side(*name).into()));
    }
    if !extent.parts.is_empty() {
        out.push(
            Row::new(Glyph::None, "Only these files")
                .about(extent.parts.join(", "))
                .into(),
        );
    }
    out
}

impl Hub {
    pub(super) fn set_files(&self, id: &str, args: &Args) -> Result<Outcome, Error> {
        let parts = args.get("parts").lines().map(str::trim).filter(|l| !l.is_empty());
        let parts = parts.map(str::to_owned).collect();
        let chosen = MODULES.iter().find(|(name, ..)| *name == args.get("modules"));
        let files = chosen.map(|(_, _, modules)| Extent {
            modules: *modules,
            parts,
        });
        self.edit_project(id, |p| p.files = files)
    }
}
