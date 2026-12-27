use std::path::{Path, PathBuf};

use shed_ui_core::place::parted;
use shed_ui_core::{Body, Project, Reply, Thread};
use shed_ui_forge::{extent, git};

use super::back::{held, straight};
use super::checkout::{Checkout, beside, of_record};
use super::find::{Kind, of_project, strangers};
use crate::db::Record;
use crate::hub::Hub;
use crate::{Error, fail};

const FEW: usize = 8;

/// Who wants a worktree gone.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Rule,
    Person,
    Anyway,
}

pub(super) fn mirror(from: &Path, to: &Path, repos: &[Checkout]) -> Result<(), Error> {
    if to.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
        return fail(format!("There is a link at {}", to.display()));
    }
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)?.flatten() {
        let (path, at) = (entry.path(), to.join(entry.file_name()));
        let there = at.symlink_metadata().is_ok();
        if repos.iter().any(|r| r.source == path) {
        } else if repos.iter().any(|r| r.source.starts_with(&path)) {
            mirror(&path, &at, repos)?;
        } else if !there {
            std::os::unix::fs::symlink(path, at)?;
        }
    }
    Ok(())
}

fn loose(at: &Path) -> usize {
    let entries = std::fs::read_dir(at).into_iter().flatten().flatten();
    entries
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => loose(&e.path()),
            Ok(t) if t.is_symlink() => 0,
            _ => 1,
        })
        .sum()
}

fn base_in(repo: &Path, base: Option<&str>) -> Option<String> {
    base.filter(|b| git::knows(repo, b)).map(str::to_owned)
}

impl Hub {
    pub(super) fn lay_out(
        &self,
        thread: &Thread,
        project: &Project,
        base: Option<&str>,
        chosen: Option<&[String]>,
    ) -> Result<(), Error> {
        let (cwd, branch) = (Path::new(&thread.cwd), thread.branch.clone().unwrap_or_default());
        let all = of_project(project).into_iter().map(|f| Checkout::moved(f, cwd));
        let all: Vec<Checkout> = all.filter(|c| c.kind != Kind::Module).collect();
        let own = all.iter().find(|c| c.kind == Kind::Own);
        let count = all.len() - usize::from(own.is_some());
        if let Some(own) = own {
            if let Some(why) = extent::add(&own.source, cwd, &branch, base, &project.extent())? {
                let text = format!("The submodules are not there: {why}");
                self.world().say(&thread.id, &|e| self.emit(e), Body::Note { text })?;
            }
        } else {
            mirror(Path::new(&project.path), cwd, &all)?;
        }
        let wanted = |c: &&Checkout| match (chosen, &c.name) {
            (_, None) => false,
            (Some(chosen), Some(name)) => chosen.contains(name),
            (None, _) => count <= FEW,
        };
        let more = all.iter().filter(wanted).filter(|c| git::knows(&c.source, "HEAD"));
        let mut added = usize::from(own.is_some());
        for at in more {
            let base = base_in(&at.source, base);
            git::add_worktree(&at.source, &at.path, &branch, base.as_deref(), true)?;
            added += 1;
        }
        if added == 0 {
            return fail("Choose the repositories this thread's worktree has");
        }
        Ok(())
    }

    pub(crate) fn add_repo(&self, id: &str) -> Result<Reply, Error> {
        let (thread, name) = parted(id);
        let branch = self.world().thread(thread)?.branch.clone().unwrap_or_default();
        let found = self.checkouts(id)?.into_iter().find(|c| c.missing && c.name == name);
        let Some(at) = found else {
            return fail("That repository is there already, or gone from the project");
        };
        if git::knows(&at.source, &format!("refs/heads/{branch}")) {
            return fail(format!("{} has a branch {branch} already", name.unwrap_or_default()));
        }
        git::add_worktree(&at.source, &at.path, &branch, None, true)?;
        self.git(id)
    }

    /// How many files a thread's worktree holds that no commit has.
    pub fn unsaved(&self, id: &str) -> Result<usize, Error> {
        let record = self.world().live(id)?.record.clone();
        let there = self.trees_of(&record);
        let plain = !there.iter().any(|c| c.kind == Kind::Own);
        let known: Vec<PathBuf> = there.iter().map(|c| c.path.clone()).collect();
        let own = if plain {
            loose_beside(Path::new(&record.thread.cwd), &there)
        } else {
            0
        };
        let lost = |at: &PathBuf| git::unkept(at, &[]).unwrap_or(1);
        let own = own
            + strangers(Path::new(&record.thread.cwd), &known)
                .iter()
                .map(lost)
                .sum::<usize>();
        there
            .iter()
            .try_fold(own, |sum, c| Ok(sum + git::unkept(&c.path, &known)?))
    }

    fn trees_of(&self, record: &Record) -> Vec<Checkout> {
        let project = record.thread.project.as_deref();
        let project = project.and_then(|p| self.world().project(p).cloned().ok());
        let all = of_record(record, project.as_ref()).into_iter();
        all.filter(|c| !c.missing && c.kind != Kind::Module).collect()
    }

    /// Refuse to let a worktree go that holds something only it has.
    pub fn may_go(&self, record: &Record) -> Result<(), Error> {
        if !record.unmade && Path::new(&record.thread.cwd).exists() && self.unsaved(&record.thread.id)? > 0 {
            return fail("The worktree still has files that are not committed, or commits that are on no branch");
        }
        Ok(())
    }

    /// Remove a thread's worktree. Nothing goes that no commit has, unless the person wants that anyway.
    pub fn take_down(&self, record: &Record, wish: Wish) -> Result<(), Error> {
        let (cwd, Some(repo)) = (Path::new(&record.thread.cwd), &record.repo) else {
            return Ok(());
        };
        if record.unmade || !cwd.exists() {
            return Ok(());
        }
        if wish != Wish::Anyway {
            self.may_go(record)?;
        }
        if wish == Wish::Rule && self.busy_in(&record.thread.cwd) {
            return fail("An agent works in that folder");
        }
        self.note_trees(record, wish)?;
        self.leave_worktree(&record.thread)?;
        if !cwd.exists() {
            return Ok(());
        }
        self.note_trees(record, wish)?;
        let done = self.clear_away(record, repo, wish);
        if done.is_err() && wish != Wish::Anyway && cwd.exists() {
            self.bring_back(&record.thread.id).ok();
        }
        done
    }

    fn busy_in(&self, cwd: &str) -> bool {
        let world = self.world();
        let mut all = world.threads.values().map(|l| &l.record.thread);
        all.any(|t| t.cwd == cwd && t.status.busy())
    }

    fn note_trees(&self, record: &Record, wish: Wish) -> Result<(), Error> {
        let there = self.trees_of(record);
        let cwd = Path::new(&record.thread.cwd);
        let paths = there.iter().map(|c| c.path.as_path());
        if let Some(at) = paths.chain([cwd]).find(|at| !straight(at, cwd)) {
            return fail(format!("There is a link at {}, so nothing was removed", at.display()));
        }
        let held = held(&there);
        if wish == Wish::Rule {
            self.may_return(record, &held)?;
        }
        self.world().keep(&record.thread.id, |r| r.trees.extend(held))
    }

    fn clear_away(&self, record: &Record, repo: &str, wish: Wish) -> Result<(), Error> {
        let (cwd, force) = (Path::new(&record.thread.cwd), wish == Wish::Anyway);
        let _still = crate::files::still();
        if !force {
            self.may_go(record)?;
        }
        let there = self.trees_of(record);
        let known: Vec<PathBuf> = there.iter().map(|c| c.path.clone()).collect();
        let gone = |source: &Path, at: &Path| -> Result<(), Error> {
            if wish == Wish::Rule || (!force && !at.join(".gitmodules").exists()) {
                return Ok(git::remove_worktree(source, at)?);
            }
            if !force && git::unkept(at, &known)? > 0 {
                return fail("The worktree still has files that are not committed, or commits that are on no branch");
            }
            Ok(git::drop_worktree(source, at)?)
        };
        for at in there.iter().filter(|c| c.kind != Kind::Own) {
            gone(&at.source, &at.path)?;
        }
        if there.is_empty() || there.iter().any(|c| c.kind == Kind::Own) {
            gone(Path::new(repo), cwd)?;
        } else if !force && loose(cwd) > 0 {
            return fail("The worktree still has files of its own");
        } else {
            std::fs::remove_dir_all(cwd)?;
        }
        std::fs::remove_dir(beside(cwd)).ok();
        Ok(())
    }
}

pub(super) fn loose_beside(cwd: &Path, there: &[Checkout]) -> usize {
    let held: usize = there
        .iter()
        .filter(|c| !c.missing && c.path.starts_with(cwd))
        .map(|c| loose(&c.path))
        .sum();
    loose(cwd).saturating_sub(held)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_folder_is_mirrored_with_links_around_its_repositories() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("shop");
        std::fs::create_dir_all(from.join("apps/web/.git")).unwrap();
        std::fs::create_dir_all(from.join("docs")).unwrap();
        std::fs::write(from.join("notes"), "n").unwrap();
        std::fs::write(from.join("apps/readme"), "r").unwrap();
        let to = dir.path().join("tree");
        let project = Project {
            path: from.display().to_string(),
            ..Project::default()
        };
        let repos: Vec<_> = of_project(&project)
            .into_iter()
            .map(|f| Checkout::moved(f, &to))
            .collect();
        mirror(&from, &to, &repos).unwrap();
        let link = |name: &str| std::fs::read_link(to.join(name)).ok();
        assert_eq!(link("docs"), Some(from.join("docs")));
        assert_eq!(link("apps/readme"), Some(from.join("apps/readme")));
        assert!(to.join("apps").is_dir() && !to.join("apps/web").exists());
        assert_eq!(loose(&to), 0);
        std::fs::write(to.join("apps/new"), "x").unwrap();
        assert_eq!(loose(&to), 1);
        std::fs::remove_dir_all(&to).unwrap();
        assert_eq!(std::fs::read_to_string(from.join("notes")).unwrap(), "n");
    }
}
