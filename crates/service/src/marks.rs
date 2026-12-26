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

    /// Keep the files as they are before a message. Later copies belong to a conversation that went back.
    pub fn keep(&self, item: u64) -> Result<(), Error> {
        for old in self.known()?.into_iter().filter(|i| *i >= item) {
            self.git(&["update-ref", "-d", &self.name(&old.to_string())])?;
        }
        let tree = self.now()?;
        self.git(&["update-ref", &self.name(&item.to_string()), &tree])
            .map(drop)
    }

    /// The messages that have a copy, the first one first.
    pub fn known(&self) -> Result<Vec<u64>, Error> {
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

    fn tree(&self, mark: &str) -> Result<String, Error> {
        self.git(&["rev-parse", &format!("{}^{{tree}}", self.name(mark))])
    }

    /// Keep what the files hold now, for [`Self::back`].
    pub fn hold(&self) -> Result<(), Error> {
        let now = self.now()?;
        self.git(&["update-ref", &self.name("undo"), &now]).map(drop)
    }

    /// Bring files back to before a message, unless they changed since [`Self::hold`]. `begins` hears when they will.
    pub fn rewind(&self, item: u64, begins: impl FnOnce()) -> Result<(), Error> {
        let (to, now) = (self.find(item)?, self.now()?);
        if self.tree("undo")? != now {
            return fail(format!(
                "The files in {} changed just now. Try again",
                self.dir.display()
            ));
        }
        begins();
        self.git(&["read-tree", "-m", "-u", &now, &to]).map(drop)
    }

    /// Bring the files back to what [`Self::hold`] kept, unless somebody changed them since [`Self::rewind`].
    pub fn back(&self, item: u64) -> Result<(), Error> {
        let (now, was) = (self.now()?, self.tree("undo")?);
        if now == was {
            return Ok(());
        }
        if self.tree(&item.to_string()).ok().as_ref() != Some(&now) {
            let (at, kept) = (self.dir.display(), self.name("undo"));
            return fail(format!(
                "The files in {at} changed meanwhile. What they were is kept as {kept}"
            ));
        }
        self.git(&["read-tree", "-m", "-u", &now, &was]).map(drop)
    }

    /// Where the copies are, to let go of them once the folder itself is gone.
    pub fn trace(&self) -> Result<Trace, Error> {
        let home = self.git(&["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
        Ok(Trace {
            home: home.into(),
            refs: self.name(""),
            index: PathBuf::from(&self.index),
        })
    }

    /// Let go of every copy.
    pub fn forget(&self) -> Result<(), Error> {
        self.trace()?.forget()
    }
}

/// The copies of a thread's files in one repository.
pub struct Trace {
    home: PathBuf,
    refs: String,
    index: PathBuf,
}

impl Trace {
    pub fn forget(&self) -> Result<(), Error> {
        let all = git_with(&self.home, &["for-each-ref", "--format=%(refname)", &self.refs], &[])?;
        for name in all.lines() {
            git_with(&self.home, &["update-ref", "-d", name], &[])?;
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
        marks.hold().unwrap();
        marks.rewind(1, || ()).unwrap();
        assert_eq!((read("a").as_deref(), read("b")), (Some("one\n"), None));
        marks.back(1).unwrap();
        assert_eq!(
            (read("a").as_deref(), read("b").as_deref()),
            (Some("three\n"), Some("new\n"))
        );
        marks.rewind(1, || ()).unwrap();
        put("a", "saved meanwhile\n");
        assert!(marks.back(1).unwrap_err().0.contains("changed meanwhile"));
        assert_eq!(read("a").as_deref(), Some("saved meanwhile\n"));
        assert_eq!(read("secret").as_deref(), Some("stays"));
        assert_eq!(git_with(at, &["ls-files"], &[]).unwrap(), "");
        marks.forget().unwrap();
        assert!(marks.diff(1, None).is_err());
    }

    #[test]
    fn what_an_editor_put_back_itself_is_not_taken_for_a_rewind() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path();
        let put = |text: &str| std::fs::write(at.join("a"), text).unwrap();
        git_with(at, &["init", "-q", "-b", "main"], &[]).unwrap();
        let marks = Marks::of(at, "t").unwrap();
        put("one\n");
        marks.keep(1).unwrap();
        put("two\n");
        marks.hold().unwrap();
        put("one\n");
        let mut begun = false;
        assert!(marks.rewind(1, || begun = true).is_err());
        assert!(!begun, "nothing has to be put back");
        assert_eq!(std::fs::read_to_string(at.join("a")).unwrap(), "one\n");
    }

    #[test]
    fn a_turn_after_going_back_is_not_compared_with_what_was_given_up() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path();
        let put = |text: &str| std::fs::write(at.join("a"), text).unwrap();
        git_with(at, &["init", "-q", "-b", "main"], &[]).unwrap();
        let marks = Marks::of(at, "t").unwrap();
        for (item, text) in [(1, "one\n"), (3, "two\n"), (5, "three\n")] {
            put(text);
            marks.keep(item).unwrap();
        }
        marks.hold().unwrap();
        put("four\n");
        assert!(marks.rewind(3, || ()).unwrap_err().0.contains("changed just now"));
        assert_eq!(std::fs::read_to_string(at.join("a")).unwrap(), "four\n");
        marks.hold().unwrap();
        marks.rewind(3, || ()).unwrap();
        marks.keep(3).unwrap();
        put("another\n");
        let new = marks.diff(3, None).unwrap();
        assert!(new.contains("+another") && !new.contains("three"), "{new}");
        assert_eq!(marks.known().unwrap(), [1, 3]);
    }
}
