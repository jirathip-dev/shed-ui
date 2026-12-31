use shed_ui_core::call::{Commit, DiffScope};
use shed_ui_core::diff::{File, Kind, Line};
use shed_ui_core::{Changed, Git, GitCall, NextStep, Repo};

#[uniffi::remote(Enum)]
pub enum GitCall {
    Status {
        thread: String,
    },
    Diff {
        thread: String,
        scope: DiffScope,
        path: Option<String>,
    },
    TurnDiff {
        thread: String,
        item: u64,
    },
    Rewind {
        thread: String,
        item: u64,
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

#[uniffi::remote(Record)]
pub struct Commit {
    pub id: String,
    pub title: String,
    pub by: String,
    pub at: u64,
}

#[uniffi::remote(Enum)]
pub enum DiffScope {
    Working,
    Branch,
}

#[uniffi::remote(Record)]
pub struct Git {
    pub repo: bool,
    pub branch: String,
    pub base: Option<String>,
    pub commits: u32,
    pub ahead: u32,
    pub behind: u32,
    pub upstream: bool,
    pub remote: Option<String>,
    pub pushes_to: Option<String>,
    pub adrift: bool,
    pub additions: u32,
    pub deletions: u32,
    pub files: Vec<Changed>,
    pub at: Option<String>,
    pub repos: Vec<Repo>,
}

#[uniffi::remote(Record)]
pub struct NextStep {
    pub name: String,
    pub about: String,
    pub ready: bool,
    pub loose: bool,
}

#[uniffi::remote(Record)]
pub struct Repo {
    pub name: Option<String>,
    pub branch: String,
    pub changed: u32,
    pub missing: bool,
    pub pull_request: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Changed {
    pub path: String,
    pub code: String,
    pub additions: u32,
    pub deletions: u32,
}

#[uniffi::remote(Record)]
pub struct File {
    pub path: String,
    pub note: Option<String>,
    pub left: bool,
    pub additions: u32,
    pub deletions: u32,
    pub lines: Vec<Line>,
}

#[uniffi::remote(Record)]
pub struct Line {
    pub kind: Kind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

#[uniffi::remote(Enum)]
pub enum Kind {
    Hunk,
    Same,
    Added,
    Removed,
}
