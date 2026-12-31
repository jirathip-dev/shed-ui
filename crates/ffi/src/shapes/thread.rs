use shed_ui_core::call::{Picked, StartThread};
use shed_ui_core::store::Sections;
use shed_ui_core::{
    Access, Action, Approval, Before, Change, Choice, Cloud, Deed, Defaults, Doing, Elsewhere, Hand, Helper, Kept,
    Limit, Linked, Moved, Pick, Pull, Pulls, Query, Questions, Runs, Stage, Stand, Status, Team, Thread, ThreadCall,
    Tie, Why, WorkedIn, Worker,
};

#[uniffi::remote(Enum)]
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
        files: Vec<String>,
        now: bool,
    },
    Hurry {
        thread: String,
        index: u32,
        key: Option<u64>,
    },
    Resume {
        thread: String,
    },
    Unqueue {
        thread: String,
        index: u32,
        key: Option<u64>,
    },
    Stop {
        thread: String,
    },
    Answer {
        thread: String,
        approval: String,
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

#[uniffi::remote(Record)]
pub struct StartThread {
    pub project: Option<String>,
    pub text: String,
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub access: Access,
    pub mode: Option<String>,
    pub worktree: bool,
    pub base: Option<String>,
    pub files: Vec<String>,
    pub beside: Option<String>,
    pub group: Option<String>,
    pub also: Vec<Picked>,
    pub repos: Option<Vec<String>>,
    pub on: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Picked {
    pub agent: String,
    pub model: Option<String>,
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
    pub control: bool,
    pub unread: bool,
    pub error: Option<String>,
    pub asks: Option<String>,
    pub why: Option<Why>,
    pub session: Option<String>,
    pub used: u64,
    pub window: u64,
    pub pull_request: Option<String>,
    pub pull_state: Option<String>,
    pub pull_repo: Option<String>,
    pub watched: bool,
    pub linked: Vec<Linked>,
    pub snoozed: Option<u64>,
    pub archived: bool,
    pub parent: Option<String>,
    pub task: bool,
    pub group: Option<String>,
    pub rank: Option<u64>,
    pub next: Option<String>,
    pub unsent: Option<u64>,
    pub limit: Option<Limit>,
    pub moved: Option<Moved>,
    pub glass: Option<String>,
    pub doing: Option<Doing>,
    pub runs: Option<Runs>,
    pub kept: Vec<Kept>,
    pub stood: Option<u64>,
    pub finished: Option<u64>,
    pub merged: Option<u64>,
    pub agents: Vec<Hand>,
    pub helpers: Vec<Helper>,
    pub at_work: Vec<Hand>,
    pub repos: Vec<WorkedIn>,
    pub cloud: Option<Cloud>,
    pub elsewhere: Option<Elsewhere>,
}

#[uniffi::remote(Enum)]
pub enum Change {
    Effort { effort: String },
    Access { access: Access },
    Control { from: String },
    Session,
    Agent { agent: String, model: Option<String> },
    Restart,
    Project { project: Option<String> },
    Archive,
    Other,
}

#[uniffi::remote(Record)]
pub struct Kept {
    pub change: Change,
    pub name: String,
    pub at: u64,
    pub keeps_mode: bool,
    pub refused: bool,
}

#[uniffi::remote(Record)]
pub struct Runs {
    pub what: String,
    pub since: u64,
    pub more: u32,
    pub awaited: bool,
    pub slow: bool,
}

#[uniffi::remote(Record)]
pub struct Why {
    pub text: String,
    pub resets: Option<u64>,
}

#[uniffi::remote(Record)]
pub struct Helper {
    pub id: String,
    pub computer: String,
    pub on: String,
    pub thread: Option<String>,
    pub title: String,
    pub agent: String,
    pub model: Option<String>,
    pub stand: Stand,
    pub since: u64,
    pub turn: u64,
    pub unknown: bool,
    pub lost: Option<u64>,
    pub apart: bool,
    pub left: bool,
}

#[uniffi::remote(Record)]
pub struct Worker {
    pub id: String,
    pub title: String,
    pub who: String,
    pub stand: Stand,
    pub word: String,
    pub since: u64,
    pub note: Option<String>,
    pub lost: bool,
    pub thread: Option<String>,
    pub place: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Team {
    pub count: String,
    pub running: Vec<Worker>,
    pub previous: Vec<Worker>,
    pub offers: Vec<Action>,
}

#[uniffi::remote(Record)]
pub struct Hand {
    pub agent: String,
    pub model: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Pull {
    pub name: String,
    pub title: String,
    pub link: String,
    pub place: Option<String>,
    pub state: Option<String>,
    pub merged: Option<u64>,
}

#[uniffi::remote(Record)]
pub struct Pulls {
    pub text: String,
    pub count: u32,
    pub state: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Doing {
    pub deed: Deed,
    pub since: u64,
    pub before: Option<Before>,
}

#[uniffi::remote(Record)]
pub struct Before {
    pub deed: Deed,
    pub secs: u64,
}

#[uniffi::remote(Enum)]
pub enum Deed {
    Reading,
    Writing,
    Testing,
    Reviewing,
    Working,
}

#[uniffi::remote(Enum)]
pub enum Stand {
    NeedsYou,
    Failed,
    Starting,
    Working,
    Reading,
    Writing,
    Testing,
    Reviewing,
    Done,
    Stopped,
}

#[uniffi::remote(Enum)]
pub enum Stage {
    Planned,
    Starting,
    Runs,
    Ending,
    Ended,
}

#[uniffi::remote(Record)]
pub struct Cloud {
    pub name: String,
    pub stage: Stage,
    pub since: u64,
    pub left: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Moved {
    pub name: String,
    pub place: String,
}

#[uniffi::remote(Record)]
pub struct Linked {
    pub link: String,
    pub place: Option<String>,
    pub kind: Tie,
    pub title: String,
    pub state: Option<String>,
    pub merged: Option<u64>,
}

#[uniffi::remote(Enum)]
pub enum Tie {
    Pull,
    Issue,
    Site,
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
    pub asking: u64,
    pub tool: String,
    pub detail: String,
    pub options: Vec<Choice>,
    pub questions: Option<Questions>,
}

#[uniffi::remote(Record)]
pub struct Questions {
    pub intro: String,
    pub line: String,
    pub all: Vec<Query>,
}

#[uniffi::remote(Record)]
pub struct Query {
    pub key: String,
    pub text: String,
    pub label: String,
    pub picks: Vec<Pick>,
    pub several: bool,
    pub needed: bool,
    pub chosen: String,
    pub own: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Pick {
    pub id: String,
    pub name: String,
    pub about: String,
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
