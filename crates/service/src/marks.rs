use std::path::{Path, PathBuf};

use crate::{Error, fail};
use shed_ui_forge::git::{add_all, git_with, is_repo};

/// Copies of a thread's files, one from before each of its messages, kept as trees inside its repository.
pub struct Marks<'a> {
    dir: &'a Path,
    thread: &'a str,
    index: String,
    leave: Vec<String>,
}

impl<'a> Marks<'a> {
    pub fn of(dir: &'a Path, thread: &'a str) -> Result<Self, Error> {
        if !is_repo(dir) {
            return fail("This folder is not a git repository, so no copy of its files is kept");
        }
        let own = git_with(dir, &["rev-parse", "--absolute-git-dir"], &[])?;
        let index = PathBuf::from(own.trim()).join(format!("shed-ui-{thread}.index"));
        Ok(Self {
            dir,
            thread,
            index: index.display().to_string(),
            leave: Vec::new(),
        })
    }

    /// Leave the repositories inside this one alone.
    pub fn without(self, leave: Vec<String>) -> Self {
        Self { leave, ..self }
    }

    fn git(&self, args: &[&str]) -> Result<String, Error> {
        Ok(git_with(self.dir, args, &[("GIT_INDEX_FILE", &self.index)])?
            .trim()
            .to_owned())
    }

    fn name(&self, mark: &str) -> String {
        format!("refs/shed-ui/{}/{mark}", self.thread)
    }

    fn now(&self) -> Result<String, Error> {
        let index = Path::new(&self.index);
        let usual = index.with_file_name("index");
        if usual.is_file() && !index.is_file() {
            std::fs::copy(usual, index)?;
        }
        add_all(self.dir, &self.leave, &[("GIT_INDEX_FILE", &self.index)])?;
        self.git(&["write-tree"])
    }

    pub fn keep(&self, item: u64) -> Result<(), Error> {
        let tree = self.now()?;
        self.git(&["update-ref", &self.name(&item.to_string()), &tree])
            .map(drop)
    }

    fn known(&self) -> Result<Vec<u64>, Error> {
        let all = self.git(&["for-each-ref", "--format=%(refname:lstrip=3)", &self.name("")])?;
        let mut items: Vec<u64> = all.lines().filter_map(|n| n.parse().ok()).collect();
        items.sort_unstable();
        Ok(items)
    }

    fn find(&self, item: u64) -> Result<String, Error> {
        if self.known()?.contains(&item) {
            Ok(self.name(&item.to_string()))
        } else {
            fail("No copy of the files was kept for that message")
        }
    }

    /// What changed between a message and the next one, or now, with `name` before each path.
    pub fn diff(&self, item: u64, name: Option<&str>) -> Result<String, Error> {
        let from = self.find(item)?;
        let next = self.known()?.into_iter().find(|i| *i > item);
        let to = match next {
            Some(next) => self.name(&next.to_string()),
            None => self.now()?,
        };
        let before = |side| name.map_or_else(|| format!("{side}/"), |n| format!("{side}/{n}/"));
        let (old, new) = (
            format!("--src-prefix={}", before("a")),
            format!("--dst-prefix={}", before("b")),
        );
        self.git(&["diff", "--no-color", "--no-ext-diff", &old, &new, &from, &to])
    }

    /// Bring the files back to how they were before a message. What they held is kept as `undo`.
    pub fn rewind(&self, item: u64) -> Result<(), Error> {
        let to = self.find(item)?;
        let from = self.now()?;
        self.git(&["update-ref", &self.name("undo"), &from])?;
        self.git(&["read-tree", "-m", "-u", &from, &to]).map(drop)
    }

    /// Let go of every copy.
    pub fn forget(&self) -> Result<(), Error> {
        let all = self.git(&["for-each-ref", "--format=%(refname)", &self.name("")])?;
        for name in all.lines() {
            self.git(&["update-ref", "-d", name])?;
        }
        std::fs::remove_file(&self.index).ok();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_go_back_and_a_turn_shows_only_its_own_changes() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path();
        let put = |name: &str, text: &str| std::fs::write(at.join(name), text).unwrap();
        let read = |name: &str| std::fs::read_to_string(at.join(name)).ok();
        assert!(Marks::of(at, "t").is_err());
        git_with(at, &["init", "-q", "-b", "main"], &[]).unwrap();
        put(".gitignore", "secret\n");
        put("secret", "stays");
        put("a", "one\n");
        let marks = Marks::of(at, "t").unwrap();
        marks.keep(1).unwrap();
        put("a", "two\n");
        put("b", "new\n");
        marks.keep(5).unwrap();
        put("a", "three\n");
        let first = marks.diff(1, None).unwrap();
        assert!(
            first.contains("+two") && first.contains("+new") && !first.contains("three"),
            "{first}"
        );
        assert!(marks.diff(5, None).unwrap().contains("+three"));
        assert!(marks.diff(4, None).is_err());
        marks.rewind(1).unwrap();
        assert_eq!((read("a").as_deref(), read("b")), (Some("one\n"), None));
        assert_eq!(read("secret").as_deref(), Some("stays"));
        assert_eq!(git_with(at, &["ls-files"], &[]).unwrap(), "");
        marks.forget().unwrap();
        assert!(marks.diff(1, None).is_err());
    }
}
