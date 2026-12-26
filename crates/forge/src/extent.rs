use std::path::Path;

use shed_ui_core::shared::{Extent, Modules};

use crate::git::{add_worktree, git, knows, prune};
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

fn narrow(at: &Path, parts: &[String]) -> Result<(), Error> {
    if parts.iter().any(|p| p.starts_with('-')) {
        return fail("A pattern for the files of a worktree cannot start with -");
    }
    let set = ["sparse-checkout", "set", "--no-cone"].into_iter();
    let args: Vec<&str> = set.chain(parts.iter().map(String::as_str)).collect();
    git(at, &args)?;
    git(at, &["read-tree", "-mu", "HEAD"]).map(drop)
}

/// Make a worktree on a new branch, with the files that `extent` names. What is missing of its submodules comes back.
pub fn add(repo: &Path, at: &Path, branch: &str, base: Option<&str>, extent: &Extent) -> Result<Option<String>, Error> {
    let whole = extent.parts.is_empty();
    add_worktree(repo, at, branch, base, whole)?;
    if !whole && let Err(e) = narrow(at, &extent.parts) {
        crate::git::drop_worktree(repo, at).ok();
        git(repo, &["branch", "-D", branch]).ok();
        return Err(e);
    }
    Ok(fill_modules(at, extent.modules).err().map(|e| e.0))
}

/// Make a worktree for a branch that is there already.
pub fn put_back(repo: &Path, at: &Path, branch: &str, extent: &Extent) -> Result<(), Error> {
    if !knows(repo, &format!("refs/heads/{branch}")) {
        return fail("That branch is gone");
    }
    prune(repo);
    let place = at.display().to_string();
    if extent.parts.is_empty() {
        git(repo, &["worktree", "add", &place, branch])?;
    } else {
        git(repo, &["worktree", "add", "--no-checkout", &place, branch])?;
        narrow(at, &extent.parts)?;
    }
    fill_modules(at, extent.modules)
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
}
