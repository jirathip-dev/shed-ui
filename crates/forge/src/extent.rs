use std::path::{Path, PathBuf};

use shed_ui_core::shared::{Extent, Modules};

use crate::git::{add_worktree, git, git_with, knows, line};
use crate::{Error, fail};

fn fill_modules(at: &Path, modules: Modules) -> Result<(), Error> {
    let args: &[&str] = match modules {
        Modules::Skip => return Ok(()),
        Modules::Top => &["submodule", "update", "--init"],
        Modules::All => &["submodule", "update", "--init", "--recursive"],
    };
    if at.join(".gitmodules").exists() {
        git(at, args)?;
    }
    Ok(())
}

/// Refuse what no worktree can be made with.
pub fn fits(extent: &Extent) -> Result<(), Error> {
    if extent.parts.iter().any(|p| p.starts_with('-')) {
        return fail("A pattern for the files of a worktree cannot start with -");
    }
    Ok(())
}

fn same(one: &Path, other: &Path) -> bool {
    let whole = |p: &Path| Some(p.parent()?.canonicalize().ok()?.join(p.file_name()?));
    one == other || whole(one).is_some_and(|one| whole(other) == Some(one))
}

/// Whether a branch is checked out in another folder than `at`.
#[must_use]
pub fn elsewhere(repo: &Path, branch: &str, at: &Path) -> bool {
    let (all, full) = (
        git(repo, &["worktree", "list", "--porcelain"]),
        format!("branch refs/heads/{branch}"),
    );
    all.unwrap_or_default().split("\n\n").any(|tree| {
        let place = tree.lines().find_map(|l| l.strip_prefix("worktree "));
        tree.lines().any(|l| l == full) && !place.is_some_and(|p| same(Path::new(p), at))
    })
}

fn index(at: &Path) -> Option<PathBuf> {
    line(at, &["rev-parse", "--path-format=absolute", "--git-path", "index"]).map(PathBuf::from)
}

/// Whether the files of a worktree were all written once.
#[must_use]
pub fn filled(at: &Path) -> bool {
    index(at).is_some_and(|i| i.exists())
}

/// Write the files that a worktree still misses, when making it was interrupted. What is there stays as it is.
pub fn finish(at: &Path, extent: &Extent) -> Result<Option<String>, Error> {
    let Some(index) = index(at).filter(|i| !i.exists()) else {
        return Ok(None);
    };
    let part = index.with_file_name("index.part").display().to_string();
    let env = [("GIT_INDEX_FILE", part.as_str())];
    git_with(at, &["read-tree", "HEAD"], &env)?;
    git_with(at, &["checkout-index", "-a", "-q"], &env).ok();
    let missing = git_with(at, &["ls-files", "--deleted", "-z"], &env)?;
    std::fs::remove_file(&part).ok();
    if let Some(path) = missing.split('\0').find(|p| !p.is_empty()) {
        return fail(format!("git could not write {path}"));
    }
    if !extent.parts.is_empty() {
        choose(at, &extent.parts)?;
    }
    git(at, &["read-tree", "-m", "HEAD"])?;
    git(at, &["update-index", "-q", "--refresh"]).ok();
    if !extent.parts.is_empty() {
        git(at, &["sparse-checkout", "reapply"])?;
    }
    Ok(fill_modules(at, extent.modules).err().map(|e| e.0))
}

fn choose(at: &Path, parts: &[String]) -> Result<(), Error> {
    let set = ["sparse-checkout", "set", "--no-cone"].into_iter();
    let args: Vec<&str> = set.chain(parts.iter().map(String::as_str)).collect();
    git(at, &args).map(drop)
}

fn narrow(at: &Path, parts: &[String]) -> Result<(), Error> {
    choose(at, parts)?;
    git(at, &["read-tree", "-mu", "HEAD"]).map(drop)
}

/// Make a worktree on a new branch, with the files that `extent` names. What is missing of its submodules comes back.
pub fn add(repo: &Path, at: &Path, branch: &str, base: Option<&str>, extent: &Extent) -> Result<Option<String>, Error> {
    fits(extent)?;
    let whole = extent.parts.is_empty();
    add_worktree(repo, at, branch, base, whole)?;
    if !whole && let Err(e) = narrow(at, &extent.parts) {
        crate::git::drop_worktree(repo, at).ok();
        git(repo, &["branch", "-D", branch]).ok();
        return Err(e);
    }
    Ok(fill_modules(at, extent.modules).err().map(|e| e.0))
}

/// Make a worktree for a branch that is there already. What is missing of its submodules comes back.
pub fn put_back(repo: &Path, at: &Path, branch: &str, extent: &Extent) -> Result<Option<String>, Error> {
    if !knows(repo, &format!("refs/heads/{branch}")) {
        return fail("That branch is gone");
    }
    fits(extent)?;
    let place = at.display().to_string();
    if !at.exists() {
        git(repo, &["worktree", "remove", "--force", &place]).ok();
    }
    if extent.parts.is_empty() {
        git(repo, &["worktree", "add", &place, branch])?;
    } else {
        git(repo, &["worktree", "add", "--no-checkout", &place, branch])?;
        narrow(at, &extent.parts)?;
    }
    Ok(fill_modules(at, extent.modules).err().map(|e| e.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{branch, commit, status, unkept};

    fn repo(at: &Path) {
        std::fs::create_dir_all(at.join("web")).unwrap();
        std::fs::create_dir_all(at.join("api")).unwrap();
        for file in ["web/a", "api/b", "c"] {
            std::fs::write(at.join(file), file).unwrap();
        }
        git(at, &["init", "-q", "-b", "main"]).unwrap();
        git(at, &["config", "user.email", "t@example.com"]).unwrap();
        git(at, &["config", "user.name", "t"]).unwrap();
        commit(at, "first", &[]).unwrap();
    }

    #[test]
    fn a_worktree_can_have_a_part_of_the_files() {
        let dir = tempfile::tempdir().unwrap();
        let (from, at) = (dir.path().join("shop"), dir.path().join("trees/one"));
        repo(&from);
        let extent = |parts: &[&str]| Extent {
            parts: parts.iter().map(|p| (*p).to_owned()).collect(),
            ..Extent::default()
        };
        add(&from, &at, "ui/x", None, &extent(&["/*", "!/api/"])).unwrap();
        let has = |at: &Path| ["web/a", "api/b", "c"].map(|f| at.join(f).exists());
        assert_eq!((has(&at), has(&from)), ([true, false, true], [true; 3]));
        assert_eq!(status(&at).files, []);
        std::fs::write(at.join("c"), "more").unwrap();
        commit(&at, "second", &[]).unwrap();
        assert_eq!(git(&at, &["ls-files"]).unwrap().lines().count(), 3);
        crate::git::drop_worktree(&from, &at).unwrap();
        put_back(&from, &at, "ui/x", &extent(&["/web/"])).unwrap();
        assert_eq!((has(&at), branch(&at).as_deref()), ([true, false, false], Some("ui/x")));
        let other = dir.path().join("trees/two");
        assert!(add(&from, &other, "ui/y", None, &extent(&["--stdin"])).is_err());
        assert!(!other.exists() && !knows(&from, "refs/heads/ui/y"));
    }

    #[test]
    fn work_in_a_submodule_counts_although_git_is_told_to_overlook_it() {
        let dir = tempfile::tempdir().unwrap();
        let [inner, outer] = ["inner", "outer"].map(|n| dir.path().join(n));
        for at in [&inner, &outer] {
            repo(at);
        }
        let local = ["-c", "protocol.file.allow=always", "submodule"];
        let from = inner.display().to_string();
        git(&outer, &[&local[..], &["add", "-q", &from, "lib"]].concat()).unwrap();
        git(&outer, &["config", "-f", ".gitmodules", "submodule.lib.ignore", "all"]).unwrap();
        commit(&outer, "lib", &[]).unwrap();
        let at = dir.path().join("tree");
        add_worktree(&outer, &at, "x", None, true).unwrap();
        assert_eq!(unkept(&at, &[]).unwrap(), 0);
        git(&at, &[&local[..], &["update", "-q", "--init"]].concat()).unwrap();
        assert_eq!(unkept(&at, &[]).unwrap(), 0);
        let lib = at.join("lib");
        std::fs::write(lib.join("c"), "edited").unwrap();
        assert!(unkept(&at, &[]).unwrap() > 0);
        for (key, value) in [("user.email", "t@example.com"), ("user.name", "t")] {
            git(&lib, &["config", key, value]).unwrap();
        }
        commit(&lib, "only here", &[]).unwrap();
        git(&lib, &["branch", "kept"]).unwrap();
        git(&lib, &["checkout", "-q", "HEAD~1"]).unwrap();
        assert!(unkept(&at, &[]).unwrap() > 0);
        git(&lib, &["push", "-q", "origin", "kept"]).unwrap();
        assert_eq!(unkept(&at, &[]).unwrap(), 0);
        repo(&at.join("extra"));
        assert_eq!(unkept(&at, &[]).unwrap(), 1);
        assert_eq!(unkept(&at, &[at.join("extra")]).unwrap(), 0);
        std::fs::write(lib.join(".git"), "gitdir: nowhere").unwrap();
        assert!(unkept(&at, &[]).is_err());
    }

    #[test]
    fn submodules_go_as_deep_as_asked() {
        let dir = tempfile::tempdir().unwrap();
        let [inner, middle, outer] = ["inner", "middle", "outer"].map(|n| dir.path().join(n));
        for (at, holds) in [(&inner, None), (&middle, Some(&inner)), (&outer, Some(&middle))] {
            repo(at);
            if let Some(holds) = holds {
                let holds = holds.display().to_string();
                let local = ["-c", "protocol.file.allow=always"];
                git(at, &[&local[..], &["submodule", "add", "-q", &holds, "lib"]].concat()).unwrap();
                commit(at, "lib", &[]).unwrap();
            }
        }
        let made = |name: &str, modules| {
            let at = dir.path().join(name);
            let extent = Extent {
                modules,
                ..Extent::default()
            };
            let missing = add(&outer, &at, name, None, &extent).unwrap();
            (at.join("lib/c").exists(), missing.is_some())
        };
        assert_eq!(made("skip", Modules::Skip), (false, false));
        for (name, modules) in [("top", Modules::Top), ("all", Modules::All)] {
            let (there, refused) = made(name, modules);
            assert_eq!(there, !refused);
        }
    }

    #[test]
    fn a_worktree_comes_back_without_touching_one_that_is_away_for_now() {
        let dir = tempfile::tempdir().unwrap();
        let [from, one, two, away] = ["shop", "one", "two", "away"].map(|n| dir.path().join(n));
        repo(&from);
        for (at, name) in [(&one, "x"), (&two, "y")] {
            add(&from, at, name, None, &Extent::default()).unwrap();
        }
        std::fs::write(two.join("c"), "staged").unwrap();
        git(&two, &["add", "c"]).unwrap();
        std::fs::rename(&two, &away).unwrap();
        std::fs::remove_dir_all(&one).unwrap();
        let used = |name: &str, at: &Path| elsewhere(&from, name, at);
        assert_eq!(
            [used("x", &one), used("x", &two), used("z", &one)],
            [false, true, false]
        );
        put_back(&from, &one, "x", &Extent::default()).unwrap();
        std::fs::rename(&away, &two).unwrap();
        let staged = git(&two, &["diff", "--cached", "--name-only"]).unwrap();
        assert_eq!((branch(&one).as_deref(), staged.trim()), (Some("x"), "c"));
    }

    #[test]
    fn a_checkout_that_was_interrupted_is_finished_and_an_edit_in_it_stays() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("shop");
        repo(&from);
        let part = Extent {
            parts: vec!["/web/".into(), "/c".into()],
            ..Extent::default()
        };
        for (name, extent, whole) in [("all", Extent::default(), true), ("some", part, false)] {
            let at = dir.path().join(name);
            add_worktree(&from, &at, name, None, false).unwrap();
            assert!(!filled(&at) && at.join(".git").exists());
            std::fs::write(at.join("c"), "mine").unwrap();
            finish(&at, &extent).unwrap();
            assert_eq!((filled(&at), at.join("api/b").exists()), (true, whole));
            assert_eq!(std::fs::read_to_string(at.join("web/a")).unwrap(), "web/a");
            let changed = status(&at).files.into_iter().map(|f| (f.path, f.code));
            assert_eq!(changed.collect::<Vec<_>>(), [("c".to_owned(), "M".to_owned())]);
            assert_eq!(std::fs::read_to_string(at.join("c")).unwrap(), "mine");
        }
    }

    #[test]
    fn a_checkout_is_not_finished_while_a_file_of_it_cannot_be_written() {
        let dir = tempfile::tempdir().unwrap();
        let (from, at) = (dir.path().join("shop"), dir.path().join("tree"));
        repo(&from);
        let blob = git(&from, &["rev-parse", "HEAD:web/a"]).unwrap();
        let (folder, name) = blob.trim().split_at(2);
        let blob = from.join(".git/objects").join(folder).join(name);
        let away = dir.path().join("blob");
        std::fs::rename(&blob, &away).unwrap();
        add_worktree(&from, &at, "x", None, false).unwrap();
        let extent = Extent {
            parts: vec!["/web/".into()],
            ..Extent::default()
        };
        for _ in 0..2 {
            let why = finish(&at, &extent).unwrap_err().0;
            assert!(why.contains("web/a") && !filled(&at), "{why}");
        }
        std::fs::rename(&away, &blob).unwrap();
        finish(&at, &extent).unwrap();
        assert!(filled(&at) && at.join("web/a").exists() && status(&at).files.is_empty());
        let other = dir.path().join("other");
        add_worktree(&from, &other, "y", None, false).unwrap();
        std::fs::write(other.join("api"), "in the way").unwrap();
        assert!(finish(&other, &Extent::default()).unwrap_err().0.contains("api/b"));
        assert_eq!(std::fs::read_to_string(other.join("api")).unwrap(), "in the way");
    }
}
