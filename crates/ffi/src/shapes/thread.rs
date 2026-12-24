use shed_ui_core::call::StartThread;
use shed_ui_core::store::Sections;
use shed_ui_core::{Access, Approval, Choice, Defaults, Status, Thread, ThreadCall};

#[uniffi::remote(Enum)]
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
        files: Vec<String>,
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

#[uniffi::remote(Record)]
pub struct StartThread {
    pub project: String,
    pub text: String,
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub access: Access,
    pub worktree: bool,
    pub base: Option<String>,
    pub files: Vec<String>,
    pub beside: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum Status {
    Idle,
    Starting,
    Working,
    Approval,
    Failed,
}

#[uniffi::remote(Enum)]
pub enum Access {
    Ask,
    Full,
}

#[uniffi::remote(Record)]
pub struct Thread {
    pub id: String,
    pub project: Option<String>,
    pub title: String,
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub access: Access,
    pub cwd: String,
    pub branch: Option<String>,
    pub worktree: bool,
    pub status: Status,
    pub created: u64,
    pub updated: u64,
    pub working_since: Option<u64>,
    pub settled: bool,
    pub pinned: bool,
    pub unread: bool,
    pub error: Option<String>,
    pub session: Option<String>,
    pub used: u64,
    pub window: u64,
    pub pull_request: Option<String>,
    pub pull_state: Option<String>,
    pub snoozed: Option<u64>,
    pub archived: bool,
    pub parent: Option<String>,
    pub task: bool,
}

#[uniffi::remote(Record)]
pub struct Defaults {
    pub agent: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub access: Access,
    pub worktree: bool,
}

#[uniffi::remote(Record)]
pub struct Approval {
    pub id: String,
    pub tool: String,
    pub detail: String,
    pub options: Vec<Choice>,
}

#[uniffi::remote(Record)]
pub struct Choice {
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[uniffi::remote(Record)]
pub struct Sections {
    pub open: Vec<Thread>,
    pub working: Vec<Thread>,
    pub settled: Vec<Thread>,
    pub snoozed: Vec<Thread>,
}
