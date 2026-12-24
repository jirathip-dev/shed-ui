use std::path::{Path, PathBuf};
use std::process::Command;

use shed_ui_core::call::DiffScope;
use shed_ui_core::{Changed, Git};

use crate::{Error, fail};

const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const DIFF_LIMIT: usize = 4 << 20;
const UNTRACKED_LIMIT: usize = 200;

fn path_var() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let have = std::env::var("PATH").unwrap_or_default();
    format!("{have}:/opt/homebrew/bin:/usr/local/bin:{home}/.local/bin:/usr/bin:/bin")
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
    let out = Command::new(program)
        .args(args)
        .envs(env.iter().copied())
        .current_dir(dir)
        .env("PATH", path_var())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| Error(format!("{program}: {e}")))?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    Ok((out.status.success(), text(&out.stdout), text(&out.stderr)))
}

fn git(dir: &Path, args: &[&str]) -> Result<String, Error> {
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

fn line(dir: &Path, args: &[&str]) -> Option<String> {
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

fn base(dir: &Path, current: &str) -> Option<String> {
    if let Some(head) = line(dir, &["symbolic-ref", "--short", "-q", "refs/remotes/origin/HEAD"]) {
        return Some(head);
    }
    ["origin/main", "origin/master", "main", "master"]
        .into_iter()
        .filter(|b| *b != current)
        .find(|b| line(dir, &["rev-parse", "--verify", "-q", b]).is_some())
        .map(str::to_owned)
}

fn head(dir: &Path) -> String {
    line(dir, &["rev-parse", "--verify", "-q", "HEAD"]).unwrap_or_else(|| EMPTY_TREE.to_owned())
}

fn untracked(dir: &Path) -> Vec<String> {
    let out = git(dir, &["ls-files", "--others", "--exclude-standard", "-z"]).unwrap_or_default();
    out.split('\0').filter(|p| !p.is_empty()).map(str::to_owned).collect()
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
    }
}

pub fn diff(dir: &Path, scope: DiffScope) -> Result<String, Error> {
    if !is_repo(dir) {
        return fail("This folder is not a git repository");
    }
    let against = match scope {
        DiffScope::Working => head(dir),
        DiffScope::Branch => base(dir, &branch(dir).unwrap_or_default())
            .and_then(|b| line(dir, &["merge-base", &b, "HEAD"]))
            .unwrap_or_else(|| head(dir)),
    };
    let mut text = git(dir, &["diff", "--no-color", "--no-ext-diff", &against])?;
    for path in untracked(dir).into_iter().take(UNTRACKED_LIMIT) {
        if text.len() > DIFF_LIMIT {
            break;
        }
        let args = [
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-index",
            "--",
            "/dev/null",
            &path,
        ];
        text.push_str(&run(dir, "git", &args)?.1);
    }
    if text.len() > DIFF_LIMIT {
        let mut end = DIFF_LIMIT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    Ok(text)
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

pub fn add_worktree(repo: &Path, at: &Path, branch: &str, base: Option<&str>) -> Result<(), Error> {
    if let Some(parent) = at.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let at = at.display().to_string();
    let base = base.unwrap_or("HEAD");
    if base.starts_with('-') {
        return fail("That base branch name is not valid");
    }
    git(repo, &["worktree", "add", "--no-track", "-b", branch, &at, base]).map(drop)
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

pub fn commit(dir: &Path, message: &str) -> Result<(), Error> {
    if message.trim().is_empty() {
        return fail("Write a commit message first");
    }
    git(dir, &["add", "-A"])?;
    git(dir, &["commit", "-m", message.trim()]).map(drop)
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
    if branch.is_empty() || branch.starts_with('-') {
        return fail("That branch has no usable name");
    }
    git(at, &["fetch", "origin", from])?;
    let known = line(at, &["rev-parse", "--verify", "-q", &format!("refs/heads/{branch}")]).is_some();
    if known {
        git(at, &["checkout", branch, "--"])?;
        git(at, &["merge", "--ff-only", "FETCH_HEAD"])?;
    } else {
        git(at, &["checkout", "--no-track", "-b", branch, "FETCH_HEAD"])?;
    }
    let upstream = format!("origin/{branch}");
    git(at, &["branch", "--set-upstream-to", &upstream]).ok();
    Ok(())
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
    out.split('\0').filter(|p| !p.is_empty()).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> tempfile::TempDir {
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
        assert!(diff(at, DiffScope::Working).unwrap().contains("+two"));
        commit(at, "first").unwrap();
        assert_eq!(status(at).files, []);
        std::fs::write(at.join("a.txt"), "one\n2\n").unwrap();
        std::fs::write(at.join("new file.txt"), "x\n").unwrap();
        let git = status(at);
        assert_eq!((git.additions, git.deletions, git.files.len()), (2, 1, 2));
        let files = shed_ui_core::diff::parse(&diff(at, DiffScope::Working).unwrap());
        assert_eq!(
            files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            ["a.txt", "new file.txt"]
        );
        assert!(commit(at, "  ").is_err());
    }

    #[test]
    fn a_worktree_has_its_own_branch_and_one_with_changes_is_kept() {
        let dir = repo();
        commit(dir.path(), "first").unwrap();
        let home = tempfile::tempdir().unwrap();
        let at = home.path().join("p/w");
        add_worktree(dir.path(), &at, "ui/x", None).unwrap();
        assert_eq!(branch(&at).as_deref(), Some("ui/x"));
        std::fs::write(at.join("b.txt"), "b").unwrap();
        assert!(diff(&at, DiffScope::Branch).unwrap().contains("b.txt"));
        assert!(remove_worktree(dir.path(), &at).is_err());
        commit(&at, "b").unwrap();
        assert_eq!(status(&at).files, []);
        remove_worktree(dir.path(), &at).unwrap();
        assert!(branches(dir.path()).unwrap().contains(&"ui/x".to_owned()));
    }

    #[test]
    fn a_folder_outside_git_and_a_bad_address_are_refused_plainly() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!status(dir.path()).repo);
        assert!(diff(dir.path(), DiffScope::Working).is_err());
        assert!(clone("--upload-pack=x", dir.path()).is_err());
        assert_eq!(plain("https://me:key@github.com/o/r.git"), "https://github.com/o/r.git");
        assert_eq!(plain("git@github.com:o/r.git"), "git@github.com:o/r.git");
    }
}
