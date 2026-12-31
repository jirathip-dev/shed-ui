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
    /// The name of the remote a push of the branch goes to.
    #[serde(default)]
    pub pushes_to: Option<String>,
    /// No branch is checked out.
    #[serde(default)]
    pub adrift: bool,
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

/// What is left to do with a branch, the nearest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NextStep {
    pub name: String,
    /// What it takes along, or why there is nothing to do.
    pub about: String,
    pub ready: bool,
    /// Something is not committed or not pushed.
    pub loose: bool,
}

fn counted(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

fn site(remote: &str) -> &str {
    let after = remote.split_once("://").map_or(remote, |(_, rest)| rest);
    let host = after.split(['/', ':']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    if host.is_empty() { "origin" } else { host }
}

fn whole(count: u32) -> usize {
    usize::try_from(count).unwrap_or(usize::MAX)
}

impl Git {
    /// Such as `Clean` or `3 changed files +10 -2`.
    #[must_use]
    pub fn state(&self) -> String {
        let changed = counted(self.files.len(), "changed file");
        let mut parts = vec![if self.files.is_empty() {
            "Clean".to_owned()
        } else {
            format!("{changed} +{} -{}", self.additions, self.deletions)
        }];
        if self.upstream && self.behind > 0 {
            parts.push(format!("{} to pull", counted(whole(self.behind), "commit")));
        }
        if self.elsewhere() > 0 {
            parts.push(format!(
                "{} in other repositories",
                counted(self.elsewhere(), "changed file")
            ));
        }
        parts.join(" · ")
    }

    fn elsewhere(&self) -> usize {
        let others = self.repos.iter().filter(|r| r.name != self.at);
        others.map(|r| whole(r.changed)).fold(0, usize::saturating_add)
    }

    /// The next thing to do, given whether there is a pull request.
    #[must_use]
    pub fn next(&self, pull_request: bool) -> NextStep {
        let step = |name: &str, about: String, ready: bool| NextStep {
            name: name.to_owned(),
            about,
            ready,
            loose: self.elsewhere() > 0,
        };
        let base = self.base.as_deref().unwrap_or_default();
        let into = base.split_once('/').map_or(base, |(_, name)| name);
        let own = if self.upstream { self.ahead } else { self.commits };
        let new = !self.upstream && self.base.is_none();
        if !self.files.is_empty() {
            let about = counted(self.files.len(), "changed file");
            NextStep {
                loose: true,
                ..step("Commit", about, true)
            }
        } else if self.adrift {
            step("Commit", "Nothing to commit. Check out a branch to push".into(), false)
        } else if self.remote.is_none() && self.pushes_to.is_none() {
            step("Commit", "Nothing to commit, and no remote to push to".into(), false)
        } else if own > 0 || new {
            let to = self.pushes_to.as_ref().map(|to| format!("Push to {to}"));
            let about = if own > 0 {
                counted(whole(own), "commit")
            } else {
                "The branch is not there yet".into()
            };
            NextStep {
                loose: true,
                ..step(to.as_deref().unwrap_or("Push"), about, true)
            }
        } else if self.commits > 0 && self.remote.is_some() && !pull_request && into != self.branch {
            let aside = self.pushes_to.as_ref().is_some_and(|to| to != "origin");
            let about = match self.remote.as_deref().filter(|_| aside) {
                Some(remote) => format!("On {}, into {into}", site(remote)),
                None => format!("Into {into}"),
            };
            step("Open a pull request", about, true)
        } else {
            step("Commit", "Nothing to commit or push".into(), false)
        }
    }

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

    fn clean() -> Git {
        Git {
            branch: "work".into(),
            base: Some("github/main".into()),
            upstream: true,
            remote: Some("https://example.com/a.git".into()),
            pushes_to: Some("github".into()),
            ..Git::default()
        }
    }

    fn said(git: &Git, pull: bool) -> String {
        let next = git.next(pull);
        format!("{} | {} | {} {}", next.name, next.about, next.ready, next.loose)
    }

    #[test]
    fn the_next_step_is_the_nearest_one_and_says_where_a_push_goes() {
        assert_eq!(
            said(&clean(), false),
            "Commit | Nothing to commit or push | false false"
        );
        let pushed = Git { commits: 2, ..clean() };
        let to = |remote: &str| Git {
            remote: Some(remote.into()),
            ..pushed.clone()
        };
        for (remote, name) in [
            ("https://example.com/a.git", "example.com"),
            ("https://me@example.com:8443/a.git", "example.com"),
            ("git@example.com:a/b.git", "example.com"),
            ("/srv/a.git", "origin"),
        ] {
            let about = format!("Open a pull request | On {name}, into main | true false");
            assert_eq!(said(&to(remote), false), about);
        }
        let own = Git {
            pushes_to: Some("origin".into()),
            ..pushed.clone()
        };
        assert_eq!(said(&own, false), "Open a pull request | Into main | true false");
        assert_eq!(said(&pushed, true), "Commit | Nothing to commit or push | false false");
        let main = Git {
            branch: "main".into(),
            ..pushed.clone()
        };
        assert!(!main.next(false).ready);
        let ahead = Git {
            ahead: 1,
            ..pushed.clone()
        };
        assert_eq!(said(&ahead, true), "Push to github | 1 commit | true true");
        let edited = Git {
            files: vec![Changed::default(); 3],
            ..ahead
        };
        assert_eq!(said(&edited, false), "Commit | 3 changed files | true true");
        let first = Git {
            upstream: false,
            pushes_to: None,
            ..pushed
        };
        assert_eq!(said(&first, false), "Push | 2 commits | true true");
    }

    #[test]
    fn a_push_that_cannot_be_is_not_offered() {
        let ahead = Git {
            ahead: 1,
            commits: 1,
            ..clean()
        };
        let elsewhere = Git {
            remote: None,
            ..ahead.clone()
        };
        assert_eq!(said(&elsewhere, false), "Push to github | 1 commit | true true");
        let kept = Git {
            ahead: 0,
            ..elsewhere.clone()
        };
        assert!(!kept.next(false).ready);
        let alone = Git {
            pushes_to: None,
            ..elsewhere
        };
        assert_eq!(alone.next(false).about, "Nothing to commit, and no remote to push to");
        let adrift = Git {
            adrift: true,
            upstream: false,
            pushes_to: None,
            ..ahead
        };
        assert_eq!(
            said(&adrift, false),
            "Commit | Nothing to commit. Check out a branch to push | false false"
        );
    }

    #[test]
    fn the_state_names_changes_here_and_in_other_repositories() {
        assert_eq!(clean().state(), "Clean");
        let edited = Git {
            files: vec![Changed::default(); 3],
            additions: 10,
            deletions: 2,
            behind: 2,
            ..clean()
        };
        assert_eq!(edited.state(), "3 changed files +10 -2 · 2 commits to pull");
        let repo = |name: Option<&str>, changed| Repo {
            name: name.map(str::to_owned),
            changed,
            ..Repo::default()
        };
        let several = Git {
            repos: vec![repo(None, 0), repo(Some("web"), 1)],
            ..clean()
        };
        assert_eq!(several.state(), "Clean · 1 changed file in other repositories");
        assert!(several.next(false).loose && !several.next(false).ready);
    }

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
