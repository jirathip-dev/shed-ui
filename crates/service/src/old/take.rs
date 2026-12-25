use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use shed_ui_core::{Event, Reply, Thread};
use shed_ui_forge::git;

use super::{Old, recent};
use crate::calls::told;
use crate::db::Record;
use crate::hub::{Hub, Live, World};
use crate::{Error, fail, now};

const DAYS: u64 = 30;
const PASS: usize = 100;
const LIVELY: usize = 3;

/// A folder agents were used in outside this app.
pub struct Place {
    pub path: PathBuf,
    pub repo: bool,
    /// It is on the list of projects already.
    pub listed: bool,
    pub talks: Vec<Old>,
}

impl Place {
    /// Whether it is taken without being picked.
    pub fn lively(&self) -> bool {
        self.listed || (self.repo && self.talks.len() >= LIVELY)
    }
}

impl World {
    fn known(&self) -> Result<BTreeSet<String>, Error> {
        let hidden: Vec<String> = self.db.get("hidden")?.unwrap_or_default();
        let own = self.threads.values().filter_map(|l| l.record.thread.session.clone());
        Ok(own.chain(hidden).collect())
    }
}

impl Hub {
    fn folder_of(&self, cwd: &Path) -> Option<(PathBuf, bool)> {
        let data = self.config.data.canonicalize().ok()?;
        let Ok(cwd) = cwd.canonicalize() else {
            let world = self.world();
            let id = world.project_at(cwd)?;
            return Some((world.project(&id).ok()?.path.clone().into(), false));
        };
        if cwd.starts_with(data) {
            return None;
        }
        let main = git::main_folder(&cwd).map(PathBuf::from);
        let main = main.filter(|m| git::is_repo(m));
        let (at, repo) = main.map_or((cwd, false), |m| (m, true));
        let home = self.config.home.canonicalize().ok()?;
        let broad = [home.join("Downloads"), std::env::temp_dir(), "/tmp".into(), home];
        let broad = broad.iter().filter_map(|b| b.canonicalize().ok()).any(|b| b == at);
        (!broad && at.parent().is_some()).then_some((at, repo))
    }

    /// The folders with conversations that are not threads here yet, the busiest first.
    pub fn places_before(&self) -> Result<Vec<Place>, Error> {
        let known = self.world().known()?;
        let mut folders: BTreeMap<PathBuf, Option<(PathBuf, bool)>> = BTreeMap::new();
        let mut places: BTreeMap<PathBuf, Place> = BTreeMap::new();
        for old in recent(&self.config.home, now().saturating_sub(DAYS * 86_400)) {
            if known.contains(&old.session) {
                continue;
            }
            let folder = folders
                .entry(old.cwd.clone())
                .or_insert_with(|| self.folder_of(&old.cwd));
            let Some((path, repo)) = folder.clone() else { continue };
            let place = places.entry(path.clone()).or_insert_with(|| Place {
                listed: self.world().projects.iter().any(|p| Path::new(&p.path) == path),
                path,
                repo,
                talks: Vec::new(),
            });
            place.repo |= repo;
            place.talks.push(old);
        }
        let mut places: Vec<Place> = places.into_values().collect();
        places.sort_by_key(|p| std::cmp::Reverse((p.lively(), p.talks.len())));
        Ok(places)
    }

    /// Make threads of a folder's conversations, and say how many.
    pub fn take_over(&self, place: &Place) -> Result<usize, Error> {
        let Reply::Project { project } = self.add_project(&place.path)? else {
            return fail("The folder could not become a project");
        };
        let mut taken = 0;
        for old in place.talks.iter().take(PASS) {
            let talk = old.talk();
            let mut world = self.world();
            if world.known()?.contains(&old.session) {
                continue;
            }
            world.hide(Some(old.session.clone()))?;
            let Some(talk) = talk else { continue };
            let id = crate::auth::new_id()?;
            let cwd = if old.cwd.is_dir() { &old.cwd } else { &place.path };
            let began = talk.items.first().map_or(old.at, |i| i.at);
            let thread = Thread {
                id: id.clone(),
                project: Some(project.id.clone()),
                title: talk.title,
                agent: old.agent.into(),
                cwd: cwd.display().to_string(),
                created: began,
                updated: old.at,
                settled: true,
                ..Thread::default()
            };
            let record = Record {
                terminal: format!("ui-{id}"),
                carry: told(&talk.items),
                thread: thread.clone(),
                ..Record::default()
            };
            world.db.save(&record, &talk.items)?;
            let live = Live {
                record,
                ..Live::default()
            };
            world.threads.insert(id, live);
            self.emit(Event::Thread {
                thread: Box::new(thread),
            });
            taken += 1;
        }
        Ok(taken)
    }
}
