use shed_ui_core::call::DiffScope;
use shed_ui_core::diff::{File, Kind, Line};
use shed_ui_core::{Changed, Git, GitCall};

#[uniffi::remote(Enum)]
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
    pub additions: u32,
    pub deletions: u32,
    pub files: Vec<Changed>,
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
