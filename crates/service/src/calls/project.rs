use std::path::{Path, PathBuf};

use shed_ui_core::{Event, Project, ProjectCall, Reply, folders};

use crate::db::Record;
use crate::hub::{Hub, Live};
use crate::repos::{Limits, Search};
use crate::{Error, fail, now};
use shed_ui_forge::git;

fn exact(path: &str) -> PathBuf {
    if path.starts_with('/') {
        PathBuf::from(path)
    } else {
        expand(path)
    }
}

/// The folder that a person typed.
pub fn expand(path: &str) -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    match path.trim().strip_prefix('~') {
        Some(rest) => PathBuf::from(format!("{home}{rest}")),
        None => PathBuf::from(path.trim()),
    }
}

impl Hub {
    pub(super) fn project_call(&self, call: ProjectCall) -> Result<Reply, Error> {
        match call {
            ProjectCall::Find => Ok(Reply::Found {
                found: self.search()?.find(Limits::default()),
            }),
            ProjectCall::Look { path } => Ok(Reply::Inside {
                inside: self.search()?.look(path.as_deref())?,
            }),
            ProjectCall::Add { path } => self.take_project(&exact(&path)),
            ProjectCall::Clone { url, parent } => self.take_project(&git::clone(&url, &expand(&parent))?),
            ProjectCall::New { name, parent, publish } => self.new_project(&name, &expand(&parent), publish),
            ProjectCall::Rename { project, name } => self.rename_project(&project, &name),
            ProjectCall::Remove { project } => self.remove_project(&project),
            ProjectCall::Pin { project, pinned } => self.change_project(&project, |p| p.pinned = pinned),
            ProjectCall::Archive { project, archived } => self.change_project(&project, |p| p.archived = archived),
            ProjectCall::Place { project, above } => self.place_project(&project, above.as_deref()),
        }
    }

    fn search(&self) -> Result<Search, Error> {
        let projects = self.world().projects.clone();
        Search::new(&self.config.home, cfg!(target_os = "macos"), &projects)
    }

    pub fn change_project(&self, id: &str, change: impl FnOnce(&mut Project)) -> Result<Reply, Error> {
        let mut world = self.world();
        let Some(project) = world.projects.iter_mut().find(|p| p.id == id) else {
            return fail("That project is gone");
        };
        change(project);
        let project = project.clone();
        world.db.save_project(&project)?;
        folders::line_up(&mut world.projects);
        self.emit(Event::Project {
            project: Box::new(project.clone()),
        });
        Ok(Reply::Project {
            project: Box::new(project),
        })
    }

    /// Put a project above another one, or below all others.
    pub fn place_project(&self, id: &str, above: Option<&str>) -> Result<Reply, Error> {
        let mut world = self.world();
        world.project(id)?;
        folders::place(&mut world.projects, id, above);
        for project in world.projects.clone() {
            world.db.save_project(&project)?;
            let project = Box::new(project);
            self.emit(Event::Project { project });
        }
        Ok(Reply::Done)
    }

    /// Add a folder as a project. One that was archived is back in the lists.
    pub fn take_project(&self, path: &Path) -> Result<Reply, Error> {
        match self.add_project(path)? {
            Reply::Project { project } if project.archived => self.change_project(&project.id, |p| p.archived = false),
            reply => Ok(reply),
        }
    }

    pub fn add_project(&self, path: &Path) -> Result<Reply, Error> {
        let Ok(path) = path.canonicalize() else {
            return fail(format!("{} does not exist", path.display()));
        };
        if !path.is_dir() {
            return fail(format!("{} is not a folder", path.display()));
        }
        let text = path.display().to_string();
        let mut world = self.world();
        if let Some(project) = world.projects.iter().find(|p| p.path == text) {
            return Ok(Reply::Project {
                project: Box::new(project.clone()),
            });
        }
        let name = path
            .file_name()
            .map_or_else(|| text.clone(), |n| n.to_string_lossy().into_owned());
        let project = Project {
            id: crate::auth::new_id()?,
            name,
            path: text,
            created: now(),
            ..Project::default()
        };
        world.db.save_project(&project)?;
        world.projects.push(project.clone());
        folders::line_up(&mut world.projects);
        self.emit(Event::Project {
            project: Box::new(project.clone()),
        });
        let emit = |e| self.emit(e);
        let loose: Vec<String> = world
            .threads
            .iter()
            .filter(|(_, l)| l.record.thread.project.is_none() && Path::new(&l.record.thread.cwd).starts_with(&path))
            .map(|(id, _)| id.clone())
            .collect();
        for id in loose {
            world.edit(&id, &emit, |r| r.thread.project = Some(project.id.clone()))?;
        }
        Ok(Reply::Project {
            project: Box::new(project),
        })
    }

    pub fn rename_project(&self, id: &str, name: &str) -> Result<Reply, Error> {
        self.change_project(id, |p| {
            if !name.trim().is_empty() {
                name.trim().clone_into(&mut p.name);
            }
        })
    }

    /// Point a project at the folder it is in now. Its threads go on there.
    pub fn move_project(&self, id: &str, path: &Path) -> Result<Reply, Error> {
        let Ok(path) = path.canonicalize() else {
            return fail(format!("{} does not exist", path.display()));
        };
        let text = path.display().to_string();
        let mut world = self.world();
        if world.projects.iter().any(|p| p.path == text) {
            return fail("A project has that folder already");
        }
        let own = world.threads.values().map(|l| &l.record);
        let own: Vec<Record> = own
            .filter(|r| r.thread.project.as_deref() == Some(id))
            .cloned()
            .collect();
        if own.iter().any(|r| r.thread.status.busy()) {
            return fail("Stop its agents first, then change the folder");
        }
        let Some(project) = world.projects.iter_mut().find(|p| p.id == id).filter(|_| path.is_dir()) else {
            return fail("That is not a folder, or the project is gone");
        };
        let old = std::mem::replace(&mut project.path, text.clone());
        let project = project.clone();
        world.db.save_project(&project)?;
        self.emit(Event::Project {
            project: Box::new(project.clone()),
        });
        drop(world);
        self.follow_project(&own, Path::new(&old), &path)?;
        Ok(Reply::Project {
            project: Box::new(project),
        })
    }

    fn follow_project(&self, own: &[Record], old: &Path, new: &Path) -> Result<(), Error> {
        let gone = !git::is_repo(old);
        let mut trees = Vec::new();
        for record in own {
            let (id, cwd) = (&record.thread.id, Path::new(&record.thread.cwd));
            if gone && record.repo.as_deref().map(Path::new) == Some(old) {
                self.edit(id, |r| r.repo = Some(new.display().to_string()))?;
                trees.push(record.thread.cwd.clone());
            } else if let Ok(rest) = cwd.strip_prefix(old) {
                let at: PathBuf = new.join(rest).components().collect();
                let at = if at.is_dir() { at } else { new.to_owned() };
                let text = format!("The project's folder is now {}", new.display());
                self.reseat(id, record.thread.project.as_deref(), &at, text)?;
            }
        }
        if trees.is_empty() {
            Ok(())
        } else {
            Ok(git::mend(new, &trees)?)
        }
    }

    pub fn remove_project(&self, id: &str) -> Result<Reply, Error> {
        let mut world = self.world();
        world.db.remove_project(id)?;
        world.projects.retain(|p| p.id != id);
        let emit = |e| self.emit(e);
        let held = |l: &&Live| l.record.thread.project.as_deref() == Some(id);
        let threads: Vec<String> = world
            .threads
            .values()
            .filter(held)
            .map(|l| l.record.thread.id.clone())
            .collect();
        for thread in threads {
            world.edit(&thread, &emit, |r| r.thread.project = None)?;
        }
        world.db.remove(&format!("values/{id}"))?;
        self.emit(Event::ProjectRemoved { id: id.to_owned() });
        Ok(Reply::Done)
    }
}
