use std::path::Path;

use shed_ui_core::call::Commit;

use crate::git::{base, branch, changed, git, is_repo, line};
use crate::{Error, fail};

const COMMITS: usize = 100;
const APART: &str = "This branch and the one it follows went different ways. Ask the agent to bring them together";

/// The newest commits of the branch.
pub fn commits(dir: &Path) -> Result<Vec<Commit>, Error> {
    if !is_repo(dir) {
        return fail("This folder is not a git repository");
    }
    if line(dir, &["rev-parse", "--verify", "-q", "HEAD"]).is_none() {
        return Ok(Vec::new());
    }
    let count = format!("-{COMMITS}");
    let out = git(dir, &["log", &count, "--format=%H%x1f%s%x1f%an%x1f%ct"])?;
    let read = |line: &str| {
        let mut parts = line.split('\u{1f}');
        Some(Commit {
            id: parts.next()?.to_owned(),
            title: parts.next()?.to_owned(),
            by: parts.next()?.to_owned(),
            at: parts.next()?.parse().ok()?,
        })
    };
    Ok(out.lines().filter_map(read).collect())
}

/// What one commit changed.
pub fn commit_diff(dir: &Path, id: &str) -> Result<String, Error> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return fail("That is not a commit");
    }
    let args = [
        "show",
        "--format=",
        "--no-color",
        "--no-ext-diff",
        "--first-parent",
        "-m",
        id,
        "--",
    ];
    git(dir, &args)
}

fn upstream(dir: &Path) -> Option<String> {
    line(dir, &["rev-parse", "--abbrev-ref", "-q", "@{upstream}"])
}

fn apart(dir: &Path) -> (u32, u32) {
    let counts = line(dir, &["rev-list", "--left-right", "--count", "HEAD...@{upstream}"]).unwrap_or_default();
    let mut counts = counts.split_whitespace().map(|n| n.parse().unwrap_or(0));
    (counts.next().unwrap_or(0), counts.next().unwrap_or(0))
}

/// Bring in what the branch's upstream has, when nothing has to be merged for it.
pub fn pull(dir: &Path) -> Result<u32, Error> {
    if upstream(dir).is_none() {
        return fail("This branch follows no branch on the remote yet");
    }
    git(dir, &["fetch", "--quiet"])?;
    let (ahead, behind) = apart(dir);
    if behind == 0 {
        return Ok(0);
    }
    if ahead > 0 {
        return fail(APART);
    }
    git(dir, &["merge", "--quiet", "--ff-only", "@{upstream}"])?;
    Ok(behind)
}

/// The first commit of the history that is checked out.
#[must_use]
pub fn root(dir: &Path) -> Option<String> {
    let all = line(dir, &["rev-list", "--max-parents=0", "HEAD"])?;
    all.lines().last().map(str::to_owned)
}

/// Pull a checkout of the default branch that nobody changed; anything else stays as it is.
pub fn catch_up(dir: &Path) -> Result<bool, Error> {
    let (Some(now), Some(from)) = (branch(dir), upstream(dir)) else {
        return Ok(false);
    };
    let default = base(dir, "").is_some_and(|b| b == from || b == now);
    if !default || changed(dir) > 0 || apart(dir).0 > 0 {
        return Ok(false);
    }
    pull(dir).map(|count| count > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::commit;
    use crate::git::tests::repo;

    #[test]
    fn a_clean_default_branch_catches_up_and_work_is_left_alone() {
        let (from, at) = (repo(), tempfile::tempdir().unwrap());
        commit(from.path(), "first", &[]).unwrap();
        let source = from.path().to_str().unwrap();
        git(at.path(), &["clone", "-q", source, "copy"]).unwrap();
        let copy = at.path().join("copy");
        git(&copy, &["config", "user.email", "t@example.com"]).unwrap();
        git(&copy, &["config", "user.name", "t"]).unwrap();
        let more = |name: &str| {
            std::fs::write(from.path().join(name), "more\n").unwrap();
            commit(from.path(), name, &[]).unwrap();
        };
        more("two");
        assert!(catch_up(&copy).unwrap());
        assert!(!catch_up(&copy).unwrap());
        more("three");
        std::fs::write(copy.join("mine"), "x").unwrap();
        assert!(!catch_up(&copy).unwrap());
        assert_eq!(pull(&copy).unwrap(), 1);
        commit(&copy, "mine", &[]).unwrap();
        more("four");
        assert!(!catch_up(&copy).unwrap());
        assert_eq!(pull(&copy).unwrap_err().0, APART);
        let all = commits(&copy).unwrap();
        let titles: Vec<&str> = all.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, ["mine", "three", "two", "first"]);
        let first = commit_diff(&copy, &all[2].id).unwrap();
        assert!(first.contains("+++ b/two") && !first.contains("three"), "{first}");
        assert!(commit_diff(&copy, "--output=/tmp/x").is_err());
    }
}
