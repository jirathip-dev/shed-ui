use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use shed_ui_core::shared::{Extent, Modules};
use shed_ui_core::{Body, Project};
use shed_ui_forge::{extent, git, history};

use super::checkout::{Checkout, beside};
use super::find::{Kind, of_project};
use super::layout::mirror;
use crate::db::{Record, Tree};
use crate::hub::Hub;
use crate::{Error, fail};

type Trees = BTreeMap<String, Tree>;

struct Part {
    own: bool,
    cwd: PathBuf,
    source: PathBuf,
    at: PathBuf,
    tree: Tree,
}

impl Part {
    fn there(&self) -> bool {
        let home = git::main_folder(&self.at);
        self.at.join(".git").exists()
            && straight(&self.at, &self.cwd)
            && home.is_some()
            && home == git::main_folder(&self.source)
            && git::branch(&self.at).as_ref() == Some(&self.tree.branch)
    }

    fn free(&self) -> Result<(), Error> {
        let (place, tree) = (self.source.display(), &self.tree);
        if !tree.root.is_empty() && !git::knows(&self.source, &tree.root) {
            return fail(format!("{place} is another repository now"));
        }
        if !has(&self.source, &tree.branch) {
            return fail(format!("{place} has no branch {}", tree.branch));
        }
        if extent::elsewhere(&self.source, &tree.branch, &self.at) {
            return fail(format!("The branch {} of {place} is in use elsewhere", tree.branch));
        }
        Ok(())
    }

    fn place(&self, extent: &Extent) -> Result<Option<String>, Error> {
        let whole = Extent {
            modules: Modules::Skip,
            ..Extent::default()
        };
        let extent = if self.own { extent } else { &whole };
        if self.there() {
            return Ok(extent::finish(&self.at, extent)?);
        }
        self.free()?;
        if self.at.join(".git").exists() || !straight(&self.at, &self.cwd) {
            return fail(format!("There is something else at {}", self.at.display()));
        }
        Ok(extent::put_back(&self.source, &self.at, &self.tree.branch, extent)?)
    }
}

pub(super) fn straight(at: &Path, cwd: &Path) -> bool {
    let is_link = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_symlink());
    !at.ancestors().take_while(|p| Some(*p) != cwd.parent()).any(is_link)
}

pub(super) fn held(there: &[Checkout]) -> Trees {
    let tree = |c: &Checkout| {
        let tree = Tree {
            branch: git::branch(&c.path).unwrap_or_default(),
            root: history::root(&c.path).unwrap_or_default(),
        };
        (c.name.clone().unwrap_or_default(), tree)
    };
    there.iter().map(tree).collect()
}

fn copies(project: &Project, cwd: &Path) -> Vec<Checkout> {
    let all = of_project(project).into_iter().map(|f| Checkout::moved(f, cwd));
    all.filter(|c| c.kind != Kind::Module).collect()
}

fn has(repo: &Path, branch: &str) -> bool {
    !branch.is_empty() && git::knows(repo, &format!("refs/heads/{branch}"))
}

fn guessed(record: &Record, all: &[Checkout]) -> Trees {
    let tree = Tree {
        branch: record.thread.branch.clone().unwrap_or_default(),
        ..Tree::default()
    };
    let known = all
        .iter()
        .filter(|c| c.kind == Kind::Own || has(&c.source, &tree.branch));
    let mut out: Trees = known
        .map(|c| (c.name.clone().unwrap_or_default(), tree.clone()))
        .collect();
    if out.is_empty() {
        out.insert(String::new(), tree);
    }
    out
}

fn part(record: &Record, all: &[Checkout], (name, tree): (&String, &Tree)) -> Result<Part, Error> {
    let found = all.iter().find(|c| c.name.as_ref() == Some(name));
    let own = name.is_empty();
    let (source, at) = match (found, &record.repo) {
        (_, Some(repo)) if own => (PathBuf::from(repo), PathBuf::from(&record.thread.cwd)),
        (Some(c), _) => (c.source.clone(), c.path.clone()),
        _ => return fail(format!("{name} is not in this project any more")),
    };
    Ok(Part {
        own,
        cwd: PathBuf::from(&record.thread.cwd),
        source,
        at,
        tree: tree.clone(),
    })
}

fn parts(record: &Record, all: &[Checkout], trees: &Trees) -> Result<Vec<Part>, Error> {
    if !trees.contains_key("") && (all.is_empty() || all.iter().any(|c| c.kind == Kind::Own)) {
        return fail("The project's own repository is not in it");
    }
    trees.iter().map(|tree| part(record, all, tree)).collect()
}

impl Hub {
    fn settings_of(&self, record: &Record) -> Option<Project> {
        let project = record.thread.project.as_deref()?;
        self.world().project(project).cloned().ok()
    }

    pub(super) fn may_return(&self, record: &Record, trees: &Trees) -> Result<(), Error> {
        let project = self.settings_of(record);
        let whole = project.as_ref().filter(|p| record.repo.as_ref() == Some(&p.path));
        let all = whole.map_or_default(|p| copies(p, Path::new(&record.thread.cwd)));
        let parts = parts(record, &all, trees)?;
        extent::fits(&project.as_ref().map_or_default(Project::extent))?;
        parts.iter().try_for_each(Part::free)
    }

    /// Make the worktree of a thread whole again after it was removed, or partly so. Nothing that is there changes.
    pub fn bring_back(&self, id: &str) -> Result<(), Error> {
        let record = self.world().live(id)?.record.clone();
        let cwd = Path::new(&record.thread.cwd);
        if !record.thread.worktree || record.repo.is_none() {
            return fail("It was not a worktree");
        }
        let _moves = self.moving.begin(&record.thread.cwd);
        let (sure, begun) = (!record.trees.is_empty(), cwd.symlink_metadata().is_ok());
        if !straight(cwd, cwd) || !straight(&beside(cwd), cwd) || (begun && !sure) {
            return fail("There is something else in its place");
        }
        let project = self.settings_of(&record);
        let extent = project.as_ref().map_or_default(Project::extent);
        let project = project.filter(|p| record.repo.as_ref() == Some(&p.path));
        let all = project.as_ref().map_or_default(|p| copies(p, cwd));
        let trees = if sure {
            record.trees.clone()
        } else {
            guessed(&record, &all)
        };
        if !begun {
            let parts = parts(&record, &all, &trees)?;
            extent::fits(&extent)?;
            let mut away = parts.iter().filter(|p| (sure || p.own) && !p.there());
            away.try_for_each(Part::free)?;
        }
        self.world().keep(id, |r| r.trees.clone_from(&trees))?;
        if let Some(project) = project.filter(|_| !trees.contains_key("")) {
            mirror(Path::new(&project.path), cwd, &all)?;
        }
        let (mut stands, mut failed) = (0, None);
        for tree in &trees {
            let part = part(&record, &all, tree);
            let done = part.and_then(|p| p.place(&extent));
            match done {
                Ok(why) => {
                    stands += 1;
                    self.say_modules(id, why)?;
                }
                Err(why) if tree.0.is_empty() => return Err(why),
                Err(why) if sure => failed = failed.or(Some(why)),
                Err(_) => {}
            }
        }
        if let Some(why) = failed {
            return Err(why);
        }
        if stands == 0 {
            return fail("Its branch is in use elsewhere");
        }
        self.world().keep(id, |r| r.trees.clear())
    }

    pub(super) fn stays_whole(&self, id: &str) -> Result<(), Error> {
        let record = self.world().live(id)?.record.clone();
        let project = self
            .settings_of(&record)
            .filter(|p| record.repo.as_ref() == Some(&p.path));
        let all = project.map_or_default(|p| copies(&p, Path::new(&record.thread.cwd)));
        let whole = |p: &Part| p.there() && extent::filled(&p.at);
        if parts(&record, &all, &record.trees)?.iter().all(whole) {
            self.world().keep(id, |r| r.trees.clear())?;
        }
        Ok(())
    }

    fn say_modules(&self, id: &str, why: Option<String>) -> Result<(), Error> {
        let Some(why) = why else { return Ok(()) };
        let text = format!("The submodules are not there: {why}");
        self.world().say(id, &|e| self.emit(e), Body::Note { text }).map(drop)
    }
}
