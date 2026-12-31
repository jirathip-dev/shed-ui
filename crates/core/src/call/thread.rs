use serde::{Deserialize, Serialize};

use crate::kept::Change;
use crate::model::{Access, Defaults};

/// What to do with threads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
#[expect(clippy::large_enum_variant, reason = "Swift gets this shape, and calls are few")]
pub enum ThreadCall {
    Start(StartThread),
    Open {
        thread: String,
    },
    Seen {
        thread: String,
    },
    Unread {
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
        #[serde(default)]
        key: Option<u64>,
    },
    Resume {
        thread: String,
    },
    Unqueue {
        thread: String,
        index: u32,
        #[serde(default)]
        key: Option<u64>,
    },
    Stop {
        thread: String,
    },
    Answer {
        thread: String,
        approval: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asking: Option<u64>,
        choice: String,
    },
    SetAgent {
        thread: String,
        agent: String,
        model: Option<String>,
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
    Retitle {
        thread: String,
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
    SnoozeTill {
        thread: String,
        when: String,
    },
    Relocate {
        thread: String,
        project: Option<String>,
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
    DontWait {
        thread: String,
    },
    Change {
        thread: String,
        change: Change,
    },
    TakeBack {
        thread: String,
        kind: String,
    },
}

/// What a new thread starts with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartThread {
    /// None: a folder of its own.
    pub project: Option<String>,
    pub text: String,
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub access: Access,
    /// One of the agent's own modes; none: the one that fits the access.
    #[serde(default)]
    pub mode: Option<String>,
    pub worktree: bool,
    /// The branch a new worktree starts from; none: the project's current commit.
    pub base: Option<String>,
    #[serde(default)]
    pub files: Vec<String>,
    /// The thread this is a side chat of. It starts with that conversation, in its folder and on its agent.
    #[serde(default)]
    pub beside: Option<String>,
    /// The group it joins.
    #[serde(default)]
    pub group: Option<String>,
    /// Other models that get the same prompt, each in its own thread and worktree.
    #[serde(default)]
    pub also: Vec<Picked>,
    /// Which of the project's repositories a new worktree gets beside the project's own; none: all of a few.
    #[serde(default)]
    pub repos: Option<Vec<String>>,
    /// The linked computer it starts on, or `any` for one with room; none: this one.
    #[serde(default)]
    pub on: Option<String>,
}

impl StartThread {
    /// What was chosen for it, to choose the same again.
    #[must_use]
    pub fn choices(&self) -> Defaults {
        Defaults {
            agent: Some(self.agent.clone()),
            model: self.model.clone(),
            effort: self.effort.clone(),
            access: self.access,
            worktree: self.worktree,
        }
    }
}

/// An agent and one of its models; no model: the agent's default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picked {
    pub agent: String,
    pub model: Option<String>,
}
