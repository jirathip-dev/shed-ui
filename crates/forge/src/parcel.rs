use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::git::{add_all, branch, changed, git, git_with, has_commit, knows, line};
use crate::{Error, fail};

/// The most that travels with a thread.
pub const MOST: usize = 50 << 20;
const MANY: usize = 10_000;
/// Where the unfinished work of other agents goes.
pub const MOVED: &str = "shed-ui/moved/";
const LEFT: &str = "node_modules/\n.env\n.env.*\n*.env\n.DS_Store\n";
pub(crate) const WHO: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "shed-ui"),
    ("GIT_AUTHOR_EMAIL", "shed-ui@localhost"),
    ("GIT_COMMITTER_NAME", "shed-ui"),
    ("GIT_COMMITTER_EMAIL", "shed-ui@localhost"),
];

/// The code of a thread, with its changes, ready to go to another copy of its repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parcel {
    pub head: String,
    pub branch: Option<String>,
    pub bundle: PathBuf,
    /// The branches of other agents that go along.
    pub more: Vec<String>,
}

/// What a branch of an arriving thread finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Berth {
    New,
    There,
    Taken,
}

fn place(key: &str, name: &str) -> String {
    format!("refs/shed-ui/parcel/{key}/{name}")
}

/// Forget what was only needed on the way.
pub fn tidy(repo: &Path, key: &str) {
    let all = git(repo, &["for-each-ref", "--format=%(refname)", &place(key, "")]).unwrap_or_default();
    for name in all.lines() {
        git(repo, &["update-ref", "-d", name]).ok();
    }
}

fn kept(dir: &Path, tree: &str) -> Result<String, Error> {
    let args = ["commit-tree", "-p", "HEAD", "-m", "Work that moves", tree];
    Ok(git_with(dir, &args, &WHO)?.trim().to_owned())
}

fn snapshot(dir: &Path, key: &str, leave: &[String]) -> Result<String, Error> {
    let own = git(dir, &["rev-parse", "--absolute-git-dir"])?;
    let usual = Path::new(own.trim()).join("index");
    let index = usual.with_file_name(format!("shed-ui-parcel-{key}.index"));
    if usual.is_file() {
        std::fs::copy(&usual, &index)?;
    }
    let text = index.display().to_string();
    let env = [("GIT_INDEX_FILE", text.as_str())];
    let tree = add_all(dir, leave, &env).and_then(|()| git_with(dir, &["write-tree"], &env));
    std::fs::remove_file(&index).ok();
    kept(dir, tree?.trim())
}

fn calm(dir: &Path) -> Result<(), Error> {
    if !has_commit(dir) {
        return fail("This repository has no commit yet. Commit first");
    }
    let own = git(dir, &["rev-parse", "--absolute-git-dir"])?;
    let own = Path::new(own.trim());
    let open = [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-merge",
        "rebase-apply",
    ];
    if open.iter().any(|n| own.join(n).exists()) {
        return fail("A merge or a rebase is not finished in this folder. Finish it first");
    }
    let state = git(dir, &["status", "--porcelain=v2", "--ignore-submodules=none"])?;
    for entry in state.lines() {
        let mut words = entry.split(' ');
        let module = words.nth(2).filter(|w| w.starts_with('S'));
        let Some(module) = module.filter(|_| entry.starts_with("1 ")) else {
            continue;
        };
        let path = entry.splitn(9, ' ').last().unwrap_or_default();
        if module.contains('M') || module.contains('U') {
            return fail(format!(
                "The submodule {path} has changes. Commit and push them there first"
            ));
        }
        if git(&dir.join(path), &["branch", "-r", "--contains", "HEAD"])?
            .trim()
            .is_empty()
        {
            return fail(format!("The submodule {path} has a commit that was not pushed"));
        }
    }
    Ok(())
}

fn large(dir: &Path, work: &str) -> Result<(), Error> {
    if line(dir, &["config", "--get", "filter.lfs.clean"]).is_none() {
        return Ok(());
    }
    let new = git(
        dir,
        &["log", "-m", "--name-only", "--format=", work, "--not", "--remotes"],
    )?;
    let new: Vec<&str> = new
        .lines()
        .filter(|n| !n.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    for names in new.chunks(500) {
        let args = [&["check-attr", "filter", "--"][..], names].concat();
        let said = git(dir, &args)?;
        if let Some(name) = said.lines().find_map(|l| l.strip_suffix(": filter: lfs")) {
            return fail(format!(
                "{name} is kept with Git LFS and is new here. Commit and push it first"
            ));
        }
    }
    Ok(())
}

fn bundled(dir: &Path, key: &str, at: &Path, whole: bool) -> Result<(), Error> {
    let all = format!("--glob={}*", place(key, ""));
    let to = at.display().to_string();
    let mut args = vec!["bundle", "create", "-q", &to, &all];
    if !whole {
        args.extend(["--not", "--remotes"]);
    }
    git(dir, &args)?;
    let size = usize::try_from(std::fs::metadata(at)?.len()).unwrap_or(usize::MAX);
    if size > MOST {
        std::fs::remove_file(at).ok();
        return fail("What was not pushed is larger than 50 MB. Push the branch first");
    }
    Ok(())
}

fn others(dir: &Path, key: &str, tasks: &[(String, PathBuf)]) -> Result<Vec<String>, Error> {
    let mut out = Vec::new();
    for (name, at) in tasks.iter().filter(|(_, at)| has_commit(at)) {
        let clean = changed(at) == 0;
        let work = if clean {
            git(at, &["rev-parse", "HEAD"])?.trim().to_owned()
        } else {
            snapshot(at, key, &[])?
        };
        let mine = place(key, "head");
        let new = git(at, &["rev-list", "-n1", &work, "--not", &mine, "--remotes"])?;
        if !new.trim().is_empty() {
            git(dir, &["update-ref", &place(key, &format!("more/{name}")), &work])?;
            out.push(name.clone());
        }
    }
    Ok(out)
}

pub fn pack(
    dir: &Path,
    key: &str,
    to: &Path,
    (tasks, leave): (&[(String, PathBuf)], &[String]),
    whole: bool,
) -> Result<Parcel, Error> {
    let top = PathBuf::from(git(dir, &["rev-parse", "--show-toplevel"])?.trim());
    let dir = top.as_path();
    calm(dir)?;
    tidy(dir, key);
    let done = (|| {
        let head = git(dir, &["rev-parse", "HEAD"])?.trim().to_owned();
        let staged = git(dir, &["write-tree"])?;
        let work = snapshot(dir, key, leave)?;
        large(dir, &work)?;
        for (name, commit) in [("head", &head), ("work", &work), ("index", &kept(dir, staged.trim())?)] {
            git(dir, &["update-ref", &place(key, name), commit])?;
        }
        let more = others(dir, key, tasks)?;
        bundled(dir, key, to, whole)?;
        Ok(Parcel {
            head,
            branch: branch(dir),
            bundle: to.to_owned(),
            more,
        })
    })();
    tidy(dir, key);
    done
}

/// Take a bundle into a repository. False: it builds on commits that are not here.
pub fn open(repo: &Path, key: &str, bundle: &Path) -> Result<bool, Error> {
    let (bundle, all) = (bundle.display().to_string(), place(key, "*"));
    let refs = format!("+{all}:{all}");
    let args = ["fetch", "-q", "--no-tags", "--no-write-fetch-head", &bundle, &refs];
    if git(repo, &args).is_ok() {
        return Ok(true);
    }
    git(repo, &["fetch", "-q", "origin"]).ok();
    match git(repo, &args) {
        Ok(_) => Ok(true),
        Err(e) if e.0.contains("prerequisite") => Ok(false),
        Err(e) => Err(e),
    }
}

/// What the branch finds here. A branch that has commits of its own refuses.
pub fn berth(repo: &Path, name: &str, head: &str) -> Result<Berth, Error> {
    git(repo, &["check-ref-format", "--branch", name])?;
    let full = format!("refs/heads/{name}");
    if !knows(repo, &full) {
        return Ok(Berth::New);
    }
    let trees = git(repo, &["worktree", "list", "--porcelain"])?;
    if trees.lines().any(|l| l.strip_prefix("branch ") == Some(&full)) {
        return Ok(Berth::Taken);
    }
    if git(repo, &["merge-base", "--is-ancestor", &full, head]).is_err() {
        return fail(format!(
            "The branch {name} there has commits that this one does not. Bring them together first"
        ));
    }
    git(repo, &["update-ref", &full, head])?;
    Ok(Berth::There)
}

/// Give a new worktree the changes that came along.
pub fn fill(at: &Path, key: &str) -> Result<(), Error> {
    git(at, &["read-tree", "-m", "-u", "HEAD", &place(key, "work")])?;
    git(at, &["read-tree", "-m", &place(key, "index")]).map(drop)
}

/// Keep the work of the other agents as branches. Returns the ones that are new here.
#[must_use]
pub fn keep_more(repo: &Path, key: &str, more: &[String]) -> Vec<String> {
    let kept = |name: &&String| {
        let full = format!("refs/heads/{MOVED}{name}");
        git(repo, &["update-ref", &full, &place(key, &format!("more/{name}")), ""]).is_ok()
    };
    more.iter().filter(kept).map(|n| format!("{MOVED}{n}")).collect()
}

fn aside<'a>(store: &'a str, tree: &'a str) -> [&'a str; 4] {
    ["--git-dir", store, "--work-tree", tree]
}

fn portable(listed: &str) -> Result<(), Error> {
    let mut seen = BTreeSet::new();
    let mut count = 0;
    for entry in listed.split('\0').filter(|e| !e.is_empty()) {
        let (about, name) = entry.split_once('\t').unwrap_or(("", entry));
        count += 1;
        let why = if about.starts_with("120000") {
            "is a link"
        } else if about.starts_with("160000") {
            "is a repository of its own"
        } else if name.contains([':', '\\']) {
            "has a name that other computers do not take"
        } else if !seen.insert(name.to_lowercase()) {
            "has the name of another file, but for capitals"
        } else {
            continue;
        };
        return fail(format!("{name} {why}, so this folder cannot move"));
    }
    if count > MANY {
        return fail("This folder has more than 10,000 files, so it cannot move");
    }
    Ok(())
}

/// Pack a folder that is no repository. `store` is an empty folder to work in.
pub fn pack_folder(dir: &Path, key: &str, store: &Path, to: &Path) -> Result<(), Error> {
    if dir.join(".git").exists() {
        return fail("This folder became a repository. Add it as a project first");
    }
    let (here, tree) = (store.display().to_string(), dir.display().to_string());
    git(dir, &["init", "-q", "--bare", &here])?;
    std::fs::create_dir_all(store.join("info"))?;
    std::fs::write(store.join("info/exclude"), LEFT)?;
    let run = |args: &[&str]| git_with(dir, &[&aside(&here, &tree)[..], args].concat(), &WHO);
    run(&["add", "-A", "--", "."])?;
    portable(&run(&["ls-files", "-s", "-z"])?)?;
    let made = run(&["write-tree"])?;
    let commit = run(&["commit-tree", "-m", "Work that moves", made.trim()])?;
    run(&["update-ref", &place(key, "work"), commit.trim()])?;
    bundled(store, key, to, true)
}

/// Fill an empty folder with one that was packed.
pub fn open_folder(at: &Path, key: &str, store: &Path, bundle: &Path) -> Result<(), Error> {
    let (here, tree) = (store.display().to_string(), at.display().to_string());
    git(at, &["init", "-q", "--bare", &here])?;
    if !open(store, key, bundle)? {
        return fail("The files did not arrive whole");
    }
    let run = |args: &[&str]| git(at, &[&aside(&here, &tree)[..], args].concat());
    portable(&run(&["ls-tree", "-r", "-z", &place(key, "work")])?)?;
    run(&["read-tree", "--reset", "-u", &place(key, "work")]).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::commit;
    use crate::git::tests::repo;

    fn put(at: &Path, name: &str, text: &str) {
        std::fs::write(at.join(name), text).unwrap();
    }

    fn read(at: &Path, name: &str) -> Option<String> {
        std::fs::read_to_string(at.join(name)).ok()
    }

    fn pair() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let from = repo();
        put(from.path(), ".gitignore", "secret\n");
        commit(from.path(), "first", &[]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let [bare, here, there] = ["o.git", "here", "there"].map(|n| dir.path().join(n));
        let source = from.path().display().to_string();
        let bare = bare.display().to_string();
        git(dir.path(), &["clone", "-q", "--bare", &source, &bare]).unwrap();
        for at in [&here, &there] {
            git(dir.path(), &["clone", "-q", &bare, &at.display().to_string()]).unwrap();
            git(at, &["config", "user.email", "t@example.com"]).unwrap();
            git(at, &["config", "user.name", "t"]).unwrap();
        }
        (dir, here, there)
    }

    #[test]
    fn commits_and_changes_arrive_as_they_were() {
        let (dir, here, there) = pair();
        git(&here, &["checkout", "-q", "-b", "ui/x"]).unwrap();
        put(&here, "b.txt", "made\n");
        commit(&here, "second", &[]).unwrap();
        put(&here, "a.txt", "staged\n");
        git(&here, &["add", "a.txt"]).unwrap();
        put(&here, "a.txt", "later\n");
        put(&here, "new.txt", "new\n");
        put(&here, "secret", "stays\n");
        std::fs::remove_file(here.join("b.txt")).unwrap();
        let before = git(&here, &["status", "--porcelain"]).unwrap();
        let load = pack(&here, "k1", &dir.path().join("p"), (&[], &[]), false).unwrap();
        assert_eq!(git(&here, &["status", "--porcelain"]).unwrap(), before);
        assert_eq!((load.branch.as_deref(), load.more.len()), (Some("ui/x"), 0));
        assert!(open(&there, "k1", &load.bundle).unwrap());
        assert_eq!(berth(&there, "ui/x", &load.head).unwrap(), Berth::New);
        let at = dir.path().join("tree");
        crate::git::add_worktree(&there, &at, "ui/x", Some(&load.head), true).unwrap();
        fill(&at, "k1").unwrap();
        tidy(&there, "k1");
        assert_eq!(git(&at, &["status", "--porcelain"]).unwrap(), before);
        assert_eq!(read(&at, "a.txt").as_deref(), Some("later\n"));
        assert_eq!(git(&at, &["show", ":a.txt"]).unwrap(), "staged\n");
        assert_eq!((read(&at, "b.txt"), read(&at, "secret")), (None, None));
        for repo in [&here, &there] {
            assert_eq!(git(repo, &["for-each-ref", "refs/shed-ui"]).unwrap(), "");
        }
        assert_eq!(berth(&there, "ui/x", &load.head).unwrap(), Berth::Taken);
    }

    #[test]
    fn a_branch_with_other_commits_is_left_alone() {
        let (dir, here, there) = pair();
        git(&there, &["branch", "ui/x"]).unwrap();
        git(&here, &["checkout", "-q", "-b", "ui/x"]).unwrap();
        put(&here, "b.txt", "b");
        commit(&here, "second", &[]).unwrap();
        let load = pack(&here, "k1", &dir.path().join("p"), (&[], &[]), false).unwrap();
        assert!(open(&there, "k1", &load.bundle).unwrap());
        assert_eq!(berth(&there, "ui/x", &load.head).unwrap(), Berth::There);
        git(&there, &["checkout", "-q", "ui/x"]).unwrap();
        put(&there, "c.txt", "c");
        commit(&there, "third", &[]).unwrap();
        git(&there, &["checkout", "-q", "main"]).unwrap();
        assert!(berth(&there, "ui/x", &load.head).is_err());
        assert!(berth(&there, "--orphan", &load.head).is_err());
    }

    #[test]
    fn a_commit_that_only_this_copy_knows_is_asked_for() {
        let (dir, here, there) = pair();
        put(&here, "b.txt", "b");
        commit(&here, "second", &[]).unwrap();
        git(&here, &["update-ref", "refs/remotes/origin/gone", "HEAD"]).unwrap();
        let to = dir.path().join("p");
        let load = pack(&here, "k1", &to, (&[], &[]), false).unwrap();
        assert!(!open(&there, "k1", &load.bundle).unwrap());
        let load = pack(&here, "k1", &to, (&[], &[]), true).unwrap();
        assert!(open(&there, "k1", &load.bundle).unwrap());
    }

    #[test]
    fn work_of_other_agents_comes_along_as_branches() {
        let (dir, here, there) = pair();
        let [idle, busy] = ["idle", "busy"].map(|n| {
            let at = dir.path().join(n);
            crate::git::add_worktree(&here, &at, n, None, true).unwrap();
            (n.to_owned(), at)
        });
        put(&busy.1, "b.txt", "half done");
        let load = pack(&here, "k1", &dir.path().join("p"), (&[idle, busy], &[]), false).unwrap();
        assert_eq!(load.more, ["busy"]);
        assert!(open(&there, "k1", &load.bundle).unwrap());
        assert_eq!(keep_more(&there, "k1", &load.more), ["shed-ui/moved/busy"]);
        assert_eq!(git(&there, &["show", "shed-ui/moved/busy:b.txt"]).unwrap(), "half done");
        assert_eq!(keep_more(&there, "k1", &load.more), [""; 0]);
    }

    #[test]
    fn a_plain_folder_moves_without_what_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let [from, at] = ["from", "at"].map(|n| dir.path().join(n));
        for folder in [&from.join("sub"), &from.join("node_modules"), &at] {
            std::fs::create_dir_all(folder).unwrap();
        }
        for name in ["a", "sub/b", ".env", ".env.local", "node_modules/x"] {
            put(&from, name, name);
        }
        let to = dir.path().join("p");
        pack_folder(&from, "k1", &dir.path().join("s1"), &to).unwrap();
        open_folder(&at, "k1", &dir.path().join("s2"), &to).unwrap();
        let there = ["a", "sub/b", ".env", ".env.local", "node_modules/x"].map(|n| at.join(n).exists());
        assert_eq!(there, [true, true, false, false, false]);
        assert!(!at.join(".git").exists());
        std::os::unix::fs::symlink("/etc", from.join("out")).unwrap();
        let why = pack_folder(&from, "k1", &dir.path().join("s3"), &to).unwrap_err();
        assert!(why.0.contains("out is a link"), "{}", why.0);
    }

    #[test]
    fn a_merge_in_the_middle_does_not_move() {
        let (dir, here, _) = pair();
        put(&here, "a.txt", "b");
        git(&here, &["checkout", "-q", "-b", "other"]).unwrap();
        commit(&here, "other", &[]).unwrap();
        git(&here, &["checkout", "-q", "main"]).unwrap();
        put(&here, "a.txt", "c");
        commit(&here, "main", &[]).unwrap();
        assert!(git(&here, &["merge", "other"]).is_err());
        assert!(pack(&here, "k1", &dir.path().join("p"), (&[], &[]), false).is_err());
    }
}
