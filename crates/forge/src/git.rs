use std::path::{Path, PathBuf};
use std::process::Command;

use shed_ui_core::{Changed, Git};

use crate::{Error, fail};

const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

const OLDEST: (u32, u32) = (2, 31);

fn too_old(said: &str) -> Option<String> {
    let mut parts = said.split_whitespace().nth(2)?.split('.').map(str::parse::<u32>);
    let found = (parts.next()?.ok()?, parts.next()?.ok()?);
    let ((major, minor), (least, more)) = (found, OLDEST);
    (found < OLDEST).then(|| format!("Git {major}.{minor} is too old. Install {least}.{more} or newer"))
}

/// Why the git of this computer cannot be used, if so.
#[must_use]
pub fn unfit() -> Option<String> {
    match run(Path::new("/"), "git", &["--version"]) {
        Ok((true, said, _)) => too_old(&said),
        Ok((false, _, why)) => Some(why.trim().to_owned()),
        Err(why) => Some(why.0),
    }
}

pub(crate) fn path_var() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let have = std::env::var("PATH").unwrap_or_default();
    format!("{have}:/opt/homebrew/bin:/usr/local/bin:{home}/.local/bin:/usr/bin:/bin")
}

pub(crate) fn tool(dir: &Path, program: &str, args: &[&str]) -> Command {
    let mut tool = Command::new(program);
    tool.args(args)
        .current_dir(dir)
        .env("PATH", path_var())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(std::process::Stdio::null());
    tool
}

pub fn run(dir: &Path, program: &str, args: &[&str]) -> Result<(bool, String, String), Error> {
    run_with(dir, program, args, &[])
}

pub fn run_with(
    dir: &Path,
    program: &str,
    args: &[&str],
    env: &[(&str, &str)],
) -> Result<(bool, String, String), Error> {
    let out = tool(dir, program, args)
        .envs(env.iter().copied())
        .output()
        .map_err(|e| Error(format!("{program}: {e}")))?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    Ok((out.status.success(), text(&out.stdout), text(&out.stderr)))
}

pub(crate) fn git(dir: &Path, args: &[&str]) -> Result<String, Error> {
    git_with(dir, args, &[])
}

/// Run git with more in its environment.
pub fn git_with(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<String, Error> {
    let (ok, out, err) = run_with(dir, "git", args, env)?;
    if ok {
        return Ok(out);
    }
    let why = if err.trim().is_empty() { out } else { err };
    fail(format!("git: {}", why.trim()))
}

pub(crate) fn line(dir: &Path, args: &[&str]) -> Option<String> {
    git(dir, args)
        .ok()
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
}

#[must_use]
pub fn is_repo(dir: &Path) -> bool {
    line(dir, &["rev-parse", "--is-inside-work-tree"]).as_deref() == Some("true")
}

#[must_use]
pub fn remote(dir: &Path) -> Option<String> {
    line(dir, &["remote", "get-url", "origin"])
}

/// An address without the password it may carry.
#[must_use]
pub fn plain(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) => {
            let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
            let host = host.rsplit('@').next().unwrap_or(host);
            format!("{scheme}://{host}/{path}")
        }
        None => url.to_owned(),
    }
}

#[must_use]
pub fn has_commit(dir: &Path) -> bool {
    line(dir, &["rev-parse", "--verify", "-q", "HEAD"]).is_some()
}

/// The repository a worktree belongs to.
#[must_use]
pub fn main_folder(tree: &Path) -> Option<String> {
    let common = line(tree, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    Some(Path::new(&common).parent()?.display().to_string())
}

#[must_use]
pub fn branch(dir: &Path) -> Option<String> {
    line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]).or_else(|| line(dir, &["rev-parse", "--short", "HEAD"]))
}

/// The branch that others are made from, as `main` or `origin/main`, unless that is `current`.
#[must_use]
pub fn base(dir: &Path, current: &str) -> Option<String> {
    if let Some(head) = line(dir, &["symbolic-ref", "--short", "-q", "refs/remotes/origin/HEAD"]) {
        return Some(head);
    }
    ["origin/main", "origin/master", "main", "master"]
        .into_iter()
        .filter(|b| *b != current)
        .find(|b| line(dir, &["rev-parse", "--verify", "-q", b]).is_some())
        .map(str::to_owned)
}

pub(crate) fn head(dir: &Path) -> String {
    line(dir, &["rev-parse", "--verify", "-q", "HEAD"]).unwrap_or_else(|| EMPTY_TREE.to_owned())
}

fn untracked(dir: &Path) -> Vec<String> {
    let out = git(dir, &["ls-files", "--others", "--exclude-standard", "-z"]).unwrap_or_default();
    let own = |p: &&str| !p.is_empty() && !p.ends_with('/');
    out.split('\0').filter(own).map(str::to_owned).collect()
}

/// How many files differ from the last commit.
#[must_use]
pub fn changed(dir: &Path) -> usize {
    let args = ["status", "--porcelain", "-z", "--no-renames", "--untracked-files=all"];
    let out = git(dir, &args).unwrap_or_default();
    out.split('\0').filter(|l| !l.is_empty() && !l.ends_with('/')).count()
}

/// How much only this folder has, also inside submodules, the checkouts in `known` left out.
pub fn unkept(dir: &Path, known: &[PathBuf]) -> Result<usize, Error> {
    Ok(unkept_names(dir, known)?.len())
}

/// The same by name: files, and what else no branch or remote has.
pub fn unkept_names(dir: &Path, known: &[PathBuf]) -> Result<Vec<String>, Error> {
    let status = [
        "status",
        "--porcelain",
        "-z",
        "--no-renames",
        "--untracked-files=all",
        "--ignore-submodules=none",
    ];
    let names = |at: &Path| -> Result<Vec<String>, Error> {
        let out = git(at, &status)?;
        let elsewhere = |l: &str| l.ends_with('/') && l.get(3..).is_some_and(|p| known.contains(&at.join(p)));
        let own = out.split('\0').filter(|l| !l.is_empty() && !elsewhere(l));
        Ok(own
            .map(|l| at.join(l.get(3..).unwrap_or(l)).display().to_string())
            .collect())
    };
    let commits = |at: &Path, tip: &str| format!("{} at {}", at.display(), tip.trim());
    let adrift = ["rev-list", "-n1", "HEAD", "--not", "--branches", "--tags", "--remotes"];
    let mut files = names(dir)?;
    files.extend(line(dir, &adrift).map(|tip| commits(dir, &tip)));
    if dir.join(".gitmodules").exists() {
        for module in git(dir, &["submodule", "--quiet", "foreach", "--recursive", "pwd"])?.lines() {
            let module = Path::new(module);
            let only = git(module, &["rev-list", "-n1", "--all", "HEAD", "--not", "--remotes"])?;
            files.extend(names(module)?);
            files.extend((!only.trim().is_empty()).then(|| commits(module, &only)));
        }
    }
    Ok(files)
}

/// Whether a folder is on a commit that no remote has.
#[must_use]
pub fn ahead(dir: &Path) -> bool {
    line(dir, &["rev-list", "-n1", "HEAD", "--not", "--remotes"]).is_some()
}

/// The commit a branch or a name stands for.
#[must_use]
pub fn tip(dir: &Path, name: &str) -> Option<String> {
    let name = format!("{name}^{{commit}}");
    line(dir, &["rev-parse", "--verify", "-q", "--end-of-options", &name])
}

/// Whether a remote has a commit, as far as this repository knows.
#[must_use]
pub fn pushed(dir: &Path, commit: &str) -> bool {
    knows(dir, commit) && line(dir, &["rev-list", "-n1", commit, "--not", "--remotes"]).is_none()
}

/// Whether a repository has a branch or commit, once its remote was asked for it.
#[must_use]
pub fn finds(dir: &Path, name: &str) -> bool {
    knows(dir, name) || git(dir, &["fetch", "-q", "origin"]).is_ok() && knows(dir, name)
}

/// Whether a repository has this branch or commit.
#[must_use]
pub fn knows(dir: &Path, name: &str) -> bool {
    !name.starts_with('-') && line(dir, &["rev-parse", "--verify", "-q", &format!("{name}^{{commit}}")]).is_some()
}

fn counts(dir: &Path, against: &str) -> Vec<Changed> {
    let codes = git(dir, &["diff", "--name-status", "--no-renames", "-z", against]).unwrap_or_default();
    let mut words = codes.split('\0');
    let mut code_of = std::collections::BTreeMap::new();
    while let (Some(code), Some(path)) = (words.next(), words.next()) {
        code_of.insert(path.to_owned(), code.to_owned());
    }
    let stats = git(dir, &["diff", "--numstat", "--no-renames", "-z", against]).unwrap_or_default();
    stats
        .split('\0')
        .filter_map(|row| {
            let mut parts = row.splitn(3, '\t');
            let (add, del) = (parts.next()?.trim(), parts.next()?);
            let path = parts.next()?.to_owned();
            let code = code_of.get(&path).cloned().unwrap_or_else(|| "M".into());
            Some(Changed {
                path,
                code,
                additions: add.parse().unwrap_or(0),
                deletions: del.parse().unwrap_or(0),
            })
        })
        .collect()
}

pub fn status(dir: &Path) -> Git {
    if !is_repo(dir) {
        return Git::default();
    }
    let branch = branch(dir).unwrap_or_default();
    let mut files = counts(dir, &head(dir));
    files.extend(untracked(dir).into_iter().map(|path| {
        let lines = std::fs::read_to_string(dir.join(&path)).map_or(0, |t| t.lines().count());
        Changed {
            path,
            code: "?".into(),
            additions: u32::try_from(lines).unwrap_or(u32::MAX),
            deletions: 0,
        }
    }));
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let upstream = line(dir, &["rev-parse", "--abbrev-ref", "-q", "@{upstream}"]);
    let base = base(dir, &branch);
    let against = upstream.as_ref().or(base.as_ref());
    let range = against.map(|b| format!("{b}...HEAD"));
    let behind_ahead = range
        .and_then(|r| line(dir, &["rev-list", "--left-right", "--count", &r]))
        .unwrap_or_default();
    let commits = base
        .as_ref()
        .and_then(|b| line(dir, &["rev-list", "--count", &format!("{b}..HEAD")]))
        .map_or(0, |n| n.parse().unwrap_or(0));
    let mut numbers = behind_ahead.split_whitespace().map(|n| n.parse().unwrap_or(0));
    Git {
        repo: true,
        commits,
        behind: numbers.next().unwrap_or(0),
        ahead: numbers.next().unwrap_or(0),
        upstream: upstream.is_some(),
        remote: remote(dir).map(|r| plain(&r)),
        additions: files.iter().map(|f| f.additions).fold(0, u32::saturating_add),
        deletions: files.iter().map(|f| f.deletions).fold(0, u32::saturating_add),
        branch,
        base,
        files,
        ..Git::default()
    }
}

pub fn branches(dir: &Path) -> Result<Vec<String>, Error> {
    let out = git(
        dir,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            "refs/heads",
            "refs/remotes",
        ],
    )?;
    Ok(out
        .lines()
        .filter(|b| !b.ends_with("/HEAD") && *b != "origin")
        .take(300)
        .map(str::to_owned)
        .collect())
}

/// Make a worktree on a new branch, with its files when `filled`.
pub fn add_worktree(repo: &Path, at: &Path, branch: &str, base: Option<&str>, filled: bool) -> Result<(), Error> {
    if let Some(parent) = at.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let at = at.display().to_string();
    let base = base.unwrap_or("HEAD");
    if base.starts_with('-') {
        return fail("That base branch name is not valid");
    }
    let checkout = if filled { "--checkout" } else { "--no-checkout" };
    git(
        repo,
        &["worktree", "add", checkout, "--no-track", "-b", branch, &at, base],
    )
    .map(drop)
}

/// Give the branch a folder is on another name, unless it was pushed.
pub fn rename_branch(at: &Path, old: &str, new: &str) -> Result<(), Error> {
    let kept = git(at, &["config", "--get", &format!("branch.{old}.remote")]);
    if kept.is_ok() || branch(at).as_deref() != Some(old) {
        return fail("That branch is in use elsewhere");
    }
    git(at, &["branch", "-m", old, new]).map(drop)
}

/// Remove a clean worktree; git refuses one that still holds changes.
pub fn remove_worktree(repo: &Path, at: &Path) -> Result<(), Error> {
    git(repo, &["worktree", "remove", &at.display().to_string()]).map(drop)
}

/// Remove a worktree together with the changes it still holds.
pub fn drop_worktree(repo: &Path, at: &Path) -> Result<(), Error> {
    git(repo, &["worktree", "remove", "--force", &at.display().to_string()]).map(drop)
}

/// Make a worktree with no branch yet, for `gh pr checkout` to fill.
pub fn add_bare_worktree(repo: &Path, at: &Path) -> Result<(), Error> {
    if let Some(parent) = at.parent() {
        std::fs::create_dir_all(parent)?;
    }
    git(repo, &["worktree", "add", "--detach", &at.display().to_string()]).map(drop)
}

/// Fetch one ref from the origin and look at it, on no branch.
pub fn peek(at: &Path, from: &str) -> Result<(), Error> {
    git(at, &["fetch", "origin", from])?;
    git(at, &["checkout", "--detach", "FETCH_HEAD", "--"]).map(drop)
}

/// Tell worktrees where their repository moved to.
pub fn mend(repo: &Path, worktrees: &[String]) -> Result<(), Error> {
    let trees = worktrees.iter().map(String::as_str);
    let args: Vec<&str> = ["worktree", "repair"].into_iter().chain(trees).collect();
    git(repo, &args).map(drop)
}

/// Forget worktrees whose folders are gone.
pub fn prune(repo: &Path) {
    git(repo, &["worktree", "prune"]).ok();
}

/// What the last commits are called, newest first.
#[must_use]
pub fn subjects(dir: &Path) -> Vec<String> {
    let out = git(dir, &["log", "--no-merges", "--format=%s", "-12"]).unwrap_or_default();
    out.lines().map(str::to_owned).collect()
}

/// Commit everything but the folders in `leave`.
pub fn commit(dir: &Path, message: &str, leave: &[String]) -> Result<(), Error> {
    if message.trim().is_empty() {
        return fail("Write a commit message first");
    }
    add_all(dir, leave, &[])?;
    git(dir, &["commit", "-m", message.trim()]).map(drop)
}

pub(crate) fn apart(leave: &[String]) -> Vec<String> {
    leave.iter().map(|l| format!(":(exclude,literal){l}")).collect()
}

/// Stage everything but the folders in `leave`.
pub fn add_all(dir: &Path, leave: &[String], env: &[(&str, &str)]) -> Result<(), Error> {
    let leave = apart(leave);
    let leave = leave.iter().map(String::as_str);
    let args: Vec<&str> = ["add", "-A", "--", "."].into_iter().chain(leave).collect();
    git_with(dir, &args, env).map(drop)
}

pub fn push(dir: &Path) -> Result<(), Error> {
    let Some(branch) = line(dir, &["symbolic-ref", "--short", "-q", "HEAD"]) else {
        return fail("Check out a branch before pushing");
    };
    let own = line(dir, &["config", &format!("branch.{branch}.remote")]).filter(|r| r != ".");
    git(dir, &["push", "-u", own.as_deref().unwrap_or("origin"), &branch]).map(drop)
}

/// Fetch one ref from the origin and check it out as `branch`, keeping what a branch of that name already holds.
pub fn take(at: &Path, from: &str, branch: &str) -> Result<(), Error> {
    take_from(at, "origin", from, branch)?;
    let upstream = format!("origin/{branch}");
    git(at, &["branch", "--set-upstream-to", &upstream]).ok();
    Ok(())
}

pub(crate) fn beside(dir: &Path, repo: &str, other: &str, end: &str) -> Option<String> {
    let address = remote(dir)?;
    let at = address.to_lowercase().rfind(&repo.to_lowercase())?;
    let front = address.get(..at)?;
    Some(format!("{front}{other}{end}.git"))
}

pub(crate) fn take_from(at: &Path, place: &str, from: &str, branch: &str) -> Result<(), Error> {
    if branch.is_empty() || branch.starts_with('-') {
        return fail("That branch has no usable name");
    }
    git(at, &["fetch", "--", place, from])?;
    let known = line(at, &["rev-parse", "--verify", "-q", &format!("refs/heads/{branch}")]).is_some();
    if known {
        git(at, &["checkout", branch, "--"])?;
        git(at, &["merge", "--ff-only", "FETCH_HEAD"])?;
    } else {
        git(at, &["checkout", "--no-track", "-b", branch, "FETCH_HEAD"])?;
    }
    Ok(())
}

/// What a pull request changes, by the commits it goes from and to; `refs` are the branches that had them.
pub fn between(dir: &Path, ends: &[String; 2], refs: &[String; 2]) -> Result<String, Error> {
    let [base, head] = ends;
    let known = |sha: &String| {
        let whole = sha.len() >= 40 && sha.chars().all(|c| c.is_ascii_hexdigit());
        whole && line(dir, &["cat-file", "-t", sha]).as_deref() == Some("commit")
    };
    if !known(base) || !known(head) {
        let [into, from] = refs;
        let exact = git(
            dir,
            &["fetch", "--quiet", "--no-write-fetch-head", "--", "origin", base, head],
        );
        exact.or_else(|_| {
            git(
                dir,
                &["fetch", "--quiet", "--no-write-fetch-head", "--", "origin", into, from],
            )
        })?;
    }
    if !known(base) || !known(head) {
        return fail("The commits of this pull request are gone");
    }
    git(
        dir,
        &["diff", "--no-color", "--no-ext-diff", &format!("{base}...{head}")],
    )
}

pub fn clone(url: &str, parent: &Path) -> Result<PathBuf, Error> {
    let url = url.trim();
    let name = url
        .trim_end_matches('/')
        .rsplit(['/', ':'])
        .next()
        .unwrap_or_default()
        .trim_end_matches(".git");
    if name.is_empty() || name.starts_with('.') || url.starts_with('-') {
        return fail("That is not a repository address");
    }
    let at = parent.join(name);
    if at.exists() {
        return fail(format!("{} already exists", at.display()));
    }
    std::fs::create_dir_all(parent)?;
    git(parent, &["clone", "--", url, name])?;
    Ok(at)
}

pub fn files(dir: &Path) -> Vec<String> {
    let out = git(dir, &["ls-files", "--cached", "--others", "--exclude-standard", "-z"]).unwrap_or_default();
    out.split('\0')
        .filter(|p| !p.is_empty() && !p.ends_with('/'))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use shed_ui_core::call::DiffScope;

    use super::*;
    use crate::changes::diff;

    pub fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for args in [
            vec!["init", "-q", "-b", "main"],
            vec!["config", "user.email", "t@example.com"],
            vec!["config", "user.name", "t"],
        ] {
            git(dir.path(), &args).unwrap();
        }
        std::fs::write(dir.path().join("a.txt"), "one\ntwo\n").unwrap();
        dir
    }

    #[test]
    fn status_and_diff_cover_a_new_repo_edits_and_untracked_files() {
        let dir = repo();
        let at = dir.path();
        assert_eq!((status(at).branch.as_str(), status(at).files.len()), ("main", 1));
        assert!(diff(at, DiffScope::Working, &[], None).unwrap().contains("+two"));
        commit(at, "first", &[]).unwrap();
        assert_eq!(status(at).files, []);
        std::fs::write(at.join("a.txt"), "one\n2\n").unwrap();
        std::fs::write(at.join("new file.txt"), "x\n").unwrap();
        let git = status(at);
        assert_eq!((git.additions, git.deletions, git.files.len()), (2, 1, 2));
        let files = shed_ui_core::diff::parse(&diff(at, DiffScope::Working, &[], None).unwrap());
        assert_eq!(
            files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            ["a.txt", "new file.txt"]
        );
        assert!(commit(at, "  ", &[]).is_err());
    }

    #[test]
    fn only_a_git_that_is_too_old_is_turned_away() {
        for good in [
            "git version 2.31.0",
            "git version 2.43.0",
            "git version 3.0.1 (Apple Git-155)",
            "git",
        ] {
            assert_eq!(too_old(good), None, "{good}");
        }
        for bad in ["git version 2.30.9", "git version 1.99.windows.1"] {
            assert!(too_old(bad).unwrap().contains("Install 2.31"), "{bad}");
        }
        assert_eq!(unfit(), None);
    }

    #[test]
    fn a_copy_of_a_repository_is_beside_it() {
        let dir = repo();
        let other = |address: &str| {
            git(dir.path(), &["config", "remote.origin.url", address]).unwrap();
            beside(dir.path(), "team/app", "sam/app", "")
        };
        assert_eq!(other("ssh@x:Team/App.git").as_deref(), Some("ssh@x:sam/app.git"));
        assert_eq!(other("https://x/team/app").as_deref(), Some("https://x/sam/app.git"));
        assert_eq!(other("https://x/else/app"), None);
    }

    #[test]
    fn a_worktree_has_its_own_branch_and_one_with_changes_is_kept() {
        let dir = repo();
        commit(dir.path(), "first", &[]).unwrap();
        let home = tempfile::tempdir().unwrap();
        let at = home.path().join("p/w");
        add_worktree(dir.path(), &at, "ui/x", None, true).unwrap();
        assert_eq!(branch(&at).as_deref(), Some("ui/x"));
        std::fs::write(at.join("b.txt"), "b").unwrap();
        assert!(diff(&at, DiffScope::Branch, &[], None).unwrap().contains("b.txt"));
        assert!(remove_worktree(dir.path(), &at).is_err());
        commit(&at, "b", &[]).unwrap();
        assert_eq!(status(&at).files, []);
        let moved = home.path().join("repo");
        std::fs::rename(dir.path(), &moved).unwrap();
        assert!(branch(&at).is_none());
        mend(&moved, &[at.display().to_string()]).unwrap();
        assert_eq!(branch(&at).as_deref(), Some("ui/x"));
        std::fs::rename(&moved, dir.path()).unwrap();
        mend(dir.path(), &[at.display().to_string()]).unwrap();
        remove_worktree(dir.path(), &at).unwrap();
        assert!(branches(dir.path()).unwrap().contains(&"ui/x".to_owned()));
    }

    #[test]
    fn a_folder_outside_git_and_a_bad_address_are_refused_plainly() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!status(dir.path()).repo);
        assert!(diff(dir.path(), DiffScope::Working, &[], None).is_err());
        assert!(clone("--upload-pack=x", dir.path()).is_err());
        assert_eq!(plain("https://me:key@github.com/o/r.git"), "https://github.com/o/r.git");
        assert_eq!(plain("git@github.com:o/r.git"), "git@github.com:o/r.git");
    }
}
