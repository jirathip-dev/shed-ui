use std::path::Path;

use super::git::{git, git_with, line};
use crate::{Error, fail};

/// Get what the origin has for some branches. Returns the newest commit of each.
pub fn fetch(dir: &Path, branches: &[&str]) -> Result<Vec<String>, Error> {
    let wanted: Vec<String> = branches
        .iter()
        .map(|b| format!("+refs/heads/{b}:refs/remotes/origin/{b}"))
        .collect();
    let wanted = wanted.iter().map(String::as_str);
    let args: Vec<&str> = ["fetch", "--quiet", "--no-write-fetch-head", "origin"]
        .into_iter()
        .chain(wanted)
        .collect();
    git(dir, &args)?;
    let now = |b: &&str| {
        let name = format!("refs/remotes/origin/{b}");
        line(dir, &["rev-parse", "--verify", "-q", &name]).ok_or_else(|| Error(format!("{b} is not on the origin")))
    };
    branches.iter().map(now).collect()
}

/// Put the commits of `head` that `after` has not on top of `onto`, in a folder of its own. Returns the new end.
pub fn replay(dir: &Path, onto: &str, after: &str, head: &str) -> Result<String, Error> {
    if git(dir, &["merge-base", "--is-ancestor", onto, head]).is_ok() {
        return Ok(head.to_owned());
    }
    let short = head.get(..12).unwrap_or(head);
    let at = std::env::temp_dir().join(format!("shed-ui-{}-{short}", std::process::id()));
    let place = at.display().to_string();
    git(dir, &["worktree", "add", "--quiet", "--detach", &place, head])?;
    let quiet = [("GIT_EDITOR", "true")];
    let done = git_with(&at, &["rebase", "--quiet", "--onto", onto, after], &quiet);
    let end = match done {
        Ok(_) => line(&at, &["rev-parse", "HEAD"]).ok_or_else(|| Error("The rebase left nothing".into())),
        Err(why) => match line(&at, &["diff", "--name-only", "--diff-filter=U"]) {
            Some(files) => fail(format!("conflicts in {}", files.replace('\n', ", "))),
            None => Err(why),
        },
    };
    git(dir, &["worktree", "remove", "--force", &place])?;
    end
}

/// Make a branch on the origin end at `to`, unless somebody pushed to it after `from`.
pub fn replace(dir: &Path, branch: &str, from: &str, to: &str) -> Result<(), Error> {
    if from == to {
        return Ok(());
    }
    let lease = format!("--force-with-lease=refs/heads/{branch}:{from}");
    let what = format!("{to}:refs/heads/{branch}");
    git(dir, &["push", "--quiet", &lease, "origin", &what]).map(drop)
}
