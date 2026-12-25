use std::path::{Path, PathBuf};

use shed_ui_core::place::{parted, within};
use shed_ui_core::{Git, Project, Reply, Repo};
use shed_ui_forge::git;

use super::find::{Found, Kind, discover, of_project};
use crate::db::Record;
use crate::hub::Hub;
use crate::marks::Marks;
use crate::{Error, fail};

/// A repository as one thread has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    pub name: Option<String>,
    pub path: PathBuf,
    pub kind: Kind,
    /// Where the project has it.
    pub source: PathBuf,
    /// The thread's worktree does not have it.
    pub missing: bool,
}

impl From<Found> for Checkout {
    fn from(found: Found) -> Self {
        Self {
            name: found.name,
            source: found.path.clone(),
            path: found.path,
            kind: found.kind,
            missing: false,
        }
    }
}

impl Checkout {
    /// Where a worktree at `cwd` has this repository.
    pub fn moved(found: Found, cwd: &Path) -> Self {
        let name = found.name.clone().unwrap_or_default();
        let path = match found.kind {
            Kind::Own => cwd.to_owned(),
            Kind::Inside | Kind::Module => cwd.join(name),
            Kind::Beside => beside(cwd).join(name),
        };
        Self {
            missing: !path.join(".git").exists(),
            path,
            ..Self::from(found)
        }
    }
}

/// Where a worktree keeps the repositories from outside the project's folder.
pub fn beside(cwd: &Path) -> PathBuf {
    let mut name = cwd.as_os_str().to_owned();
    name.push("+");
    PathBuf::from(name)
}

/// The names of repositories inside another one, which it must not take in.
pub fn inner(all: &[Checkout], of: &Checkout) -> Vec<String> {
    let nested = all.iter().filter(|c| of.kind == Kind::Own && c.kind == Kind::Inside);
    nested.filter_map(|c| c.name.clone()).collect()
}

impl Hub {
    /// Every repository of a thread, or of a project.
    pub fn checkouts(&self, id: &str) -> Result<Vec<Checkout>, Error> {
        let (id, _) = parted(id);
        let mut world = self.world();
        if let Ok(project) = world.project(id).cloned() {
            drop(world);
            return Ok(of_project(&project).into_iter().map(Checkout::from).collect());
        }
        let record = world.live(id)?.record.clone();
        let project = record.thread.project.as_deref().and_then(|p| world.project(p).ok());
        let project = project.cloned();
        drop(world);
        Ok(of_record(&record, project.as_ref()))
    }

    /// One repository of a thread or project: the one its id names, its own, or the first that changed.
    pub fn checkout(&self, id: &str) -> Result<Checkout, Error> {
        let all = self.checkouts(id)?;
        if let (_, Some(name)) = parted(id) {
            let found = all.into_iter().find(|c| c.name.as_ref() == Some(&name));
            return match found {
                Some(found) if !found.missing => Ok(found),
                Some(_) => fail(format!("This thread's worktree does not have {name} yet")),
                None => fail(format!("{name} is not in this project any more")),
            };
        }
        let mut there: Vec<Checkout> = all.into_iter().filter(|c| !c.missing).collect();
        let own = there.iter().position(|c| c.kind == Kind::Own);
        let picked = own.or_else(|| there.iter().position(|c| git::changed(&c.path) > 0));
        if there.is_empty() {
            let path = self.folder(id)?;
            return Ok(Checkout {
                name: None,
                source: path.clone(),
                path,
                kind: Kind::Own,
                missing: false,
            });
        }
        Ok(there.swap_remove(picked.unwrap_or(0)))
    }

    /// The project of an id, with the name and folder of the repository that the id names.
    pub fn project_at(&self, id: &str) -> Result<Project, Error> {
        let (base, name) = parted(id);
        let project = self.world().project(base)?.clone();
        let Some(name) = name else { return Ok(project) };
        Ok(Project {
            path: self.checkout(id)?.path.display().to_string(),
            name: format!("{} / {name}", project.name),
            id: id.to_owned(),
            ..project
        })
    }

    /// Every repository of every project, each as a project of its own.
    pub fn places(&self) -> Vec<Project> {
        let projects = self.world().projects.clone();
        let each = |p: &Project| {
            let found = of_project(p).into_iter().filter(|f| f.kind != Kind::Module);
            let place = |f: Found| match f.name {
                Some(name) => Project {
                    id: within(&p.id, Some(&name)),
                    name: format!("{} / {name}", p.name),
                    path: f.path.display().to_string(),
                    ..p.clone()
                },
                None => p.clone(),
            };
            found.map(place).collect::<Vec<_>>()
        };
        projects.iter().flat_map(each).collect()
    }

    /// Where the pull request of a thread belongs.
    pub fn pull_dir(&self, record: &Record) -> PathBuf {
        let link = record.thread.pull_request.as_ref();
        let name = record.pulls.iter().find(|(_, l)| Some(*l) == link).map(|(n, _)| n);
        let name = name.filter(|n| !n.is_empty()).map(String::as_str);
        let found = self.checkout(&within(&record.thread.id, name));
        found.map_or_else(|_| PathBuf::from(&record.thread.cwd), |c| c.path)
    }

    pub(crate) fn git(&self, id: &str) -> Result<Reply, Error> {
        let (thread, named) = parted(id);
        let at = self.checkout(id)?;
        let mut git = git::status(&at.path);
        let branch = Some(git.branch.clone()).filter(|b| !b.is_empty());
        if named.is_none() && self.world().thread(thread)?.branch != branch {
            self.edit(thread, |r| r.thread.branch = branch)?;
        }
        git.repos = self.listed(thread)?;
        if git.repos.len() < 2 {
            git.repos.clear();
        }
        Ok(Reply::Git {
            git: Git { at: at.name, ..git },
        })
    }

    fn listed(&self, id: &str) -> Result<Vec<Repo>, Error> {
        let record = self.world().live(id)?.record.clone();
        let repo = |c: Checkout| {
            let changed = if c.missing { 0 } else { git::changed(&c.path) };
            let pull = record.pulls.get(c.name.as_deref().unwrap_or_default()).cloned();
            Repo {
                branch: git::branch(&c.path).filter(|_| !c.missing).unwrap_or_default(),
                changed: u32::try_from(changed).unwrap_or(u32::MAX),
                missing: c.missing,
                pull_request: pull.or_else(|| record.thread.pull_request.clone().filter(|_| c.name.is_none())),
                name: c.name,
            }
        };
        let quiet = |c: &Checkout| c.kind == Kind::Module && (c.missing || git::changed(&c.path) == 0);
        let all = self.checkouts(id)?.into_iter().filter(|c| !quiet(c));
        Ok(all.map(repo).collect())
    }

    /// Do something with the kept copies of every repository of a thread. Fails when it worked in none.
    pub fn each_mark<T>(
        &self,
        id: &str,
        act: impl Fn(&Marks, Option<&str>) -> Result<T, Error>,
    ) -> Result<Vec<T>, Error> {
        let all = self.checkouts(id)?;
        let mut done = Vec::new();
        let mut last = fail("This folder is not a git repository, so no copy of its files is kept");
        for at in all.iter().filter(|c| !c.missing) {
            let marks = Marks::of(&at.path, id).map(|m| m.without(inner(&all, at)));
            match marks.and_then(|m| act(&m, at.name.as_deref())) {
                Ok(did) => done.push(did),
                Err(e) => last = Err(e),
            }
        }
        if done.is_empty() { last } else { Ok(done) }
    }

    /// The files of every repository in a thread's folder.
    pub fn files_of(&self, id: &str) -> Result<Vec<String>, Error> {
        let here = self.checkouts(id)?.into_iter();
        let here = here.filter(|c| !c.missing && c.kind != Kind::Beside);
        let files = |c: Checkout| {
            let name = c.name.map_or_else(String::new, |n| format!("{n}/"));
            git::files(&c.path).into_iter().map(move |f| format!("{name}{f}"))
        };
        Ok(here.flat_map(files).collect())
    }

    /// What an agent has to know about the folders that are not in its own.
    pub fn told_beside(&self, id: &str) -> Option<String> {
        let all = self.checkouts(id).ok()?;
        let more = all.iter().filter(|c| c.kind == Kind::Beside && !c.missing);
        let more: Vec<String> = more.map(|c| format!("- {}", c.path.display())).collect();
        (!more.is_empty()).then(|| format!("This project also has these repositories:\n{}", more.join("\n")))
    }
}

pub fn of_record(record: &Record, project: Option<&Project>) -> Vec<Checkout> {
    let cwd = Path::new(&record.thread.cwd);
    match (project, &record.repo) {
        (Some(p), Some(repo)) if *repo == p.path => {
            let all = of_project(p).into_iter();
            all.map(|f| Checkout::moved(f, cwd)).collect()
        }
        (Some(p), None) if record.thread.cwd == p.path => of_project(p).into_iter().map(Checkout::from).collect(),
        _ => discover(cwd).into_iter().map(Checkout::from).collect(),
    }
}
