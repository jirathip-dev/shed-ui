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
}

/// Which changes a diff covers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffScope {
    #[default]
    Working,
    Branch,
}
