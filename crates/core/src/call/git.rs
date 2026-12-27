use serde::{Deserialize, Serialize};

/// What to do with the git repository of a thread or project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum GitCall {
    Status {
        thread: String,
    },
    Diff {
        thread: String,
        scope: DiffScope,
        #[serde(default)]
        path: Option<String>,
    },
    TurnDiff {
        thread: String,
        item: u64,
    },
    Rewind {
        thread: String,
        item: u64,
        #[serde(default)]
        forget: bool,
    },
    Branches {
        project: String,
    },
    Repos {
        project: String,
    },
    Join {
        thread: String,
    },
    Draft {
        thread: String,
    },
    Commit {
        thread: String,
        message: String,
    },
    Push {
        thread: String,
    },
    PullRequest {
        thread: String,
        title: String,
        body: String,
    },
    Watch {
        thread: String,
        on: bool,
    },
    Link {
        thread: String,
        item: String,
    },
    Unlink {
        thread: String,
        link: String,
    },
    Commits {
        thread: String,
    },
    CommitDiff {
        thread: String,
        commit: String,
    },
    Pull {
        thread: String,
    },
}

/// One commit of a branch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
    pub id: String,
    pub title: String,
    pub by: String,
    pub at: u64,
}

/// Which changes a diff covers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffScope {
    #[default]
    Working,
    Branch,
}
