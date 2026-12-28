use serde::{Deserialize, Serialize};

/// A checkout's git state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Git {
    pub repo: bool,
    pub branch: String,
    pub base: Option<String>,
    /// Commits the base branch does not have.
    pub commits: u32,
    pub ahead: u32,
    pub behind: u32,
    pub upstream: bool,
    pub remote: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    pub files: Vec<Changed>,
    /// The repository this is about, when it is not the folder itself.
    #[serde(default)]
    pub at: Option<String>,
    /// Every repository there is, when there are several.
    #[serde(default)]
    pub repos: Vec<Repo>,
}

/// One of the repositories of a thread.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repo {
    /// None: the folder itself.
    pub name: Option<String>,
    pub branch: String,
    pub changed: u32,
    /// The thread's worktree does not have it yet.
    pub missing: bool,
    pub pull_request: Option<String>,
}

impl Git {
    /// Whether there is something left to commit, push or open a pull request for.
    #[must_use]
    pub fn unfinished(&self, pull_request: bool) -> bool {
        let unseen = (self.commits > 0 && !pull_request) || (!self.upstream && self.base.is_none());
        !self.files.is_empty() || self.ahead > 0 || (self.remote.is_some() && unseen)
    }
}

/// One changed file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub path: String,
    pub code: String,
    pub additions: u32,
    pub deletions: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pushed_branch_still_needs_its_pull_request() {
        let pushed = Git {
            base: Some("origin/main".into()),
            commits: 1,
            upstream: true,
            remote: Some("origin".into()),
            ..Git::default()
        };
        assert!(pushed.unfinished(false));
        assert!(!pushed.unfinished(true));
    }
}
