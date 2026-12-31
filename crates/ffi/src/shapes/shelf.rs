use shed_ui_core::Hit;
use shed_ui_core::needs::NeedYou;
use shed_ui_core::shelf::Shelf;
use shed_ui_core::store::{Board, Lists, Sections};
use shed_ui_core::{
    Computers, FirstSteps, ListKind, ListOrder, ListPart, RepoTag, ShelfCall, Snapshot, Thread, WorkedIn,
};

#[uniffi::remote(Enum)]
pub enum ShelfCall {
    Put {
        threads: Vec<String>,
        pinned: bool,
        group: Option<String>,
        above: Option<String>,
    },
    Join {
        threads: Vec<String>,
        group: Option<String>,
    },
    Regroup {
        group: String,
        name: Option<String>,
    },
    Arrange {
        group: String,
        above: Option<String>,
    },
    Seek {
        query: String,
    },
    Restore {
        shelves: Vec<Shelf>,
    },
}

#[uniffi::remote(Record)]
pub struct Shelf {
    pub thread: String,
    pub pinned: bool,
    pub settled: bool,
    pub archived: bool,
    pub snoozed: Option<u64>,
    pub group: Option<String>,
    pub rank: Option<u64>,
}

#[uniffi::remote(Record)]
pub struct Hit {
    pub thread: String,
    pub item: u64,
    pub text: String,
}

#[uniffi::remote(Record)]
pub struct WorkedIn {
    pub name: String,
    pub path: String,
}

#[uniffi::remote(Record)]
pub struct RepoTag {
    pub name: String,
    pub tint: u32,
}

#[uniffi::remote(Enum)]
pub enum ListOrder {
    Project,
    Newest,
    State,
}

#[uniffi::remote(Enum)]
pub enum ListKind {
    Control,
    Pinned,
    NeedsYou,
    Group,
    Working,
    Unseen,
    Quiet,
    Project,
    Newest,
    Snoozed,
    Settled,
}

#[uniffi::remote(Record)]
pub struct ListPart {
    pub kind: ListKind,
    pub name: String,
    pub project: Option<String>,
    pub threads: Vec<Thread>,
    pub count: u32,
    pub working: u32,
    pub repos: Vec<RepoTag>,
}

/// The lists of threads as the app shows them: what a search found, and the parts of the first screen.
#[uniffi::remote(Record)]
pub struct Lists {
    pub sections: Sections,
    pub parts: Vec<ListPart>,
}

#[uniffi::remote(Record)]
pub struct Board {
    pub turn: u64,
    pub snapshot: Snapshot,
    pub raised: Vec<Thread>,
    pub need: NeedYou,
    pub more_threads: Option<String>,
    pub steps: Option<FirstSteps>,
    pub lists: Lists,
    pub computers: Computers,
}
