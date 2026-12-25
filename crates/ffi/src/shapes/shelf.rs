use shed_ui_core::Hit;
use shed_ui_core::shelf::{Run, Shelf};
use shed_ui_core::{ShelfCall, Thread};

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
pub struct Run {
    pub group: Option<String>,
    pub threads: Vec<Thread>,
}

#[uniffi::remote(Record)]
pub struct Hit {
    pub thread: String,
    pub item: u64,
    pub text: String,
}
