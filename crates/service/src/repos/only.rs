use std::path::{Path, PathBuf};

use shed_ui_forge::git;
use shed_ui_forge::ignored::{self, Ignored};

use super::checkout::Checkout;
use super::find::{Kind, strangers};
use super::layout::loose;
use crate::auth::hash;
use crate::db::Record;
use crate::hub::Hub;
use crate::{Error, fail};

const NAMED: usize = 5;

/// What is lost when a worktree goes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Only {
    /// The files that are not committed, and commits on no branch.
    pub changed: Vec<String>,
    pub ignored: Ignored,
}

fn within(new: &[String], old: &[String]) -> bool {
    new.iter().all(|name| old.contains(name))
}

impl Only {
    /// What only this folder has, compared with the repository it belongs to.
    pub fn of(at: &Path, source: Option<&Path>, room: &mut u64) -> Result<Self, Error> {
        Ok(Self {
            changed: git::unkept_names(at, &[])?,
            ignored: ignored::look(at, source, &[], room)?,
        })
    }

    pub const fn count(&self) -> usize {
        self.changed.len() + self.ignored.only.len()
    }

    /// A short word for these names, to see whether a person was told of the same; empty when nothing is lost.
    pub fn digest(&self) -> String {
        if self.count() == 0 {
            return String::new();
        }
        let names: Vec<&str> = self
            .changed
            .iter()
            .chain(&self.ignored.only)
            .map(String::as_str)
            .collect();
        hash(&names.join("\0")).chars().take(16).collect()
    }

    /// The first ignored files by name, and how many more there are.
    pub fn named(&self) -> String {
        let all = &self.ignored.only;
        let first: Vec<&str> = all.iter().take(NAMED).map(String::as_str).collect();
        match all.len().saturating_sub(NAMED) {
            0 => first.join(", "),
            more => format!("{} and {more} more", first.join(", ")),
        }
    }

    /// Refuse when something would be lost that was not there `before`.
    pub fn refuse(&self, before: &Self) -> Result<(), Error> {
        if !within(&self.changed, &before.changed) {
            return fail("The worktree still has files that are not committed, or commits that are on no branch");
        }
        if !within(&self.ignored.only, &before.ignored.only) {
            return fail(format!(
                "Only the worktree has these files, which git ignores: {}. The Worktrees page can remove it with them",
                self.named()
            ));
        }
        Ok(())
    }

    /// Refuse when something is new or different since `before`, however it was compared.
    pub fn still(&self, before: &Self) -> Result<(), Error> {
        if within(&self.changed, &before.changed) && within(&self.ignored.stamps, &before.ignored.stamps) {
            return Ok(());
        }
        fail("Something changed in the worktree just now, so it was left alone. Try again")
    }
}

fn below(cwd: &Path, at: &Checkout) -> PathBuf {
    match (at.kind, &at.name) {
        (Kind::Own, _) | (_, None) => PathBuf::new(),
        (_, Some(name)) if !at.path.starts_with(cwd) => PathBuf::from(name),
        _ => at.path.strip_prefix(cwd).unwrap_or(&at.path).to_owned(),
    }
}

impl Hub {
    /// What a thread's worktree holds that nothing else has.
    pub fn only_in(&self, record: &Record) -> Result<Only, Error> {
        let mut room = ignored::ROOM;
        self.looked_in(record, &mut room)
    }

    /// Refuse when a worktree changed since `before`. It reads no file, so it is quick enough while nothing may be edited.
    pub fn as_before(&self, record: &Record, before: &Only) -> Result<(), Error> {
        self.looked_in(record, &mut 0)?.still(before)
    }

    fn looked_in(&self, record: &Record, room: &mut u64) -> Result<Only, Error> {
        let (cwd, there) = (Path::new(&record.thread.cwd), self.trees_of(record));
        let known: Vec<PathBuf> = there.iter().map(|c| c.path.clone()).collect();
        let mut only = Only::default();
        if !there.iter().any(|c| c.kind == Kind::Own) {
            only.changed.extend(loose(cwd, &known));
        }
        let mut apart = known.clone();
        for at in strangers(cwd, &known) {
            let lost = git::unkept_names(&at, &[]);
            only.changed
                .extend(lost.unwrap_or_else(|_| vec![at.display().to_string()]));
            if at.join(".git").is_file() {
                let home = git::main_folder(&at);
                let files = ignored::look(&at, home.as_deref().map(Path::new), &[], room)?;
                only.ignored.take(at.strip_prefix(cwd).unwrap_or(&at), files);
                apart.push(at);
            }
        }
        for at in &there {
            let own = record.repo.as_ref().filter(|_| at.kind == Kind::Own);
            let source = own.map_or(at.source.as_path(), Path::new);
            only.changed.extend(git::unkept_names(&at.path, &known)?);
            let files = ignored::look(&at.path, Some(source), &apart, room)?;
            only.ignored.take(&below(cwd, at), files);
        }
        Ok(only)
    }
}
