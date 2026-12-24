use serde::{Deserialize, Serialize};

use crate::model::{Access, Defaults};

/// What to do with threads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum ThreadCall {
    Start(StartThread),
    Open {
        thread: String,
    },
    Seen {
        thread: String,
    },
    Send {
        thread: String,
        text: String,
        #[serde(default)]
        files: Vec<String>,
        #[serde(default)]
        now: bool,
    },
    Hurry {
        thread: String,
        index: u32,
    },
    Resume {
        thread: String,
    },
    Unqueue {
        thread: String,
        index: u32,
    },
    Stop {
        thread: String,
    },
    Answer {
        thread: String,
        approval: String,
        choice: String,
    },
    SetModel {
        thread: String,
        model: String,
    },
    SetEffort {
        thread: String,
        effort: String,
    },
    SetMode {
        thread: String,
        mode: String,
    },
    SetAccess {
        thread: String,
        access: Access,
    },
    Fork {
        thread: String,
        item: Option<u64>,
    },
    Clear {
        thread: String,
    },
    Restart {
        thread: String,
    },
    Rename {
        thread: String,
        title: String,
    },
    Settle {
        thread: String,
        settled: bool,
    },
    Pin {
        thread: String,
        pinned: bool,
    },
    Snooze {
        thread: String,
        until: Option<u64>,
    },
    Archive {
        thread: String,
        archived: bool,
    },
    Delete {
        thread: String,
        remove_worktree: bool,
    },
    SetDefaults {
        defaults: Defaults,
    },
}

/// What a new thread starts with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartThread {
    pub project: String,
    pub text: String,
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub access: Access,
    pub worktree: bool,
    /// The branch a new worktree starts from; none: the project's current commit.
    pub base: Option<String>,
    #[serde(default)]
    pub files: Vec<String>,
    /// The thread this is a side chat of. It starts with that conversation, in its folder and on its agent.
    #[serde(default)]
    pub beside: Option<String>,
}
