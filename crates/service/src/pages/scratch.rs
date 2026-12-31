use std::path::{Path, PathBuf};

use shed_ui_core::{Block, Glyph, Page, Row, Thread, Tone, fmt};

use super::work::weigh;
use super::{Doors, empty, sure};
use crate::hub::Hub;
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("scratch", |hub, _| Ok(hub.scratch_page()))],
    acts: &[],
};

struct Folder {
    path: PathBuf,
    thread: Option<Thread>,
    project: bool,
}

impl Hub {
    fn scratches(&self) -> Vec<Folder> {
        let found = std::fs::read_dir(self.scratch()).into_iter().flatten().flatten();
        let mut paths: Vec<PathBuf> = found.map(|e| e.path()).filter(|p| p.is_dir()).collect();
        paths.sort_by(|a, b| b.cmp(a));
        let world = self.world();
        let folder = |path: PathBuf| {
            let own = |t: &&Thread| Path::new(&t.cwd).starts_with(&path);
            let thread = world.threads.values().map(|l| &l.record.thread).find(own).cloned();
            let project = world.projects.iter().any(|p| Path::new(&p.path).starts_with(&path));
            Folder { path, thread, project }
        };
        paths.into_iter().map(folder).collect()
    }

    pub(super) fn scratch_page(&self) -> Page {
        let mut blocks: Vec<Block> = Vec::new();
        for folder in self.scratches() {
            let name = folder.path.file_name();
            let name = name.map_or_default(|n| n.to_string_lossy().into_owned());
            let title = folder.thread.as_ref().map_or_else(|| name.clone(), |t| t.title.clone());
            let mut row = Row::new(Glyph::Folder, title)
                .about(name)
                .side(fmt::size(weigh(&folder.path)));
            row.thread = folder.thread.as_ref().map(|t| t.id.clone());
            if folder.project {
                blocks.push(row.tag("Project", Tone::Good).into());
                continue;
            }
            if folder.thread.is_none() {
                row = row.tag("No thread", Tone::Plain);
            }
            let question = "Delete this folder and every file in it? This cannot be undone.";
            let remove = sure("Delete", "storage.scratch", question).arg("path", folder.path.display().to_string());
            let busy = folder.thread.as_ref().is_some_and(shed_ui_core::Thread::active);
            blocks.push(if busy { row } else { row.act(remove) }.into());
        }
        if blocks.is_empty() {
            blocks.push(empty("Every thread has a project"));
        }
        Page {
            title: "Folders without a project".into(),
            about: "Each thread without a project works in a folder of its own. Deleting the thread keeps it.".into(),
            blocks,
            ..Page::default()
        }
    }

    pub(super) fn delete_scratch(&self, path: &str) -> Result<(), Error> {
        let all = self.scratches();
        let Some(folder) = all.iter().find(|f| f.path == Path::new(path)) else {
            return fail("That folder is gone");
        };
        if folder.project {
            return fail("That folder is a project. Remove the project first");
        }
        if folder.thread.as_ref().is_some_and(shed_ui_core::Thread::active) {
            return fail("Its thread is still working");
        }
        Ok(std::fs::remove_dir_all(&folder.path)?)
    }
}
