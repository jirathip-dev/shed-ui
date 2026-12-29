use shed_ui_core::shared::{Extent, Modules};
use shed_ui_core::{Defaults, Dir, Entry, Found, Inside, Layout, Project, ProjectCall, Script, Shared};

#[uniffi::remote(Enum)]
pub enum ProjectCall {
    Find,
    Look {
        path: Option<String>,
    },
    Add {
        path: String,
    },
    Clone {
        url: String,
        parent: String,
    },
    New {
        name: String,
        parent: String,
        publish: bool,
    },
    Rename {
        project: String,
        name: String,
    },
    Remove {
        project: String,
    },
    Pin {
        project: String,
        pinned: bool,
    },
    Archive {
        project: String,
        archived: bool,
    },
    Place {
        project: String,
        above: Option<String>,
    },
}

#[uniffi::remote(Record)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    pub created: u64,
    pub defaults: Option<Defaults>,
    pub setup: String,
    pub scripts: Vec<Script>,
    pub folders: Vec<String>,
    pub files: Option<Extent>,
    pub ignored: Vec<String>,
    pub pinned: bool,
    pub rank: Option<u64>,
    pub archived: bool,
    pub shared: Option<Shared>,
    pub trusted: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Script {
    pub name: String,
    pub command: String,
    pub on_settle: bool,
    pub until_settle: bool,
    pub page: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Layout {
    pub create: String,
    pub remove: String,
}

#[uniffi::remote(Enum)]
pub enum Modules {
    All,
    Top,
    Skip,
}

#[uniffi::remote(Record)]
pub struct Extent {
    pub modules: Modules,
    pub parts: Vec<String>,
}

#[uniffi::remote(Record)]
pub struct Shared {
    pub worktree: Option<bool>,
    pub ignore: Vec<String>,
    pub setup: String,
    pub scripts: Vec<Script>,
    pub layout: Option<Layout>,
    pub files: Option<Extent>,
    pub tests: Vec<String>,
    pub wrong: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Found {
    pub projects: Vec<Dir>,
    pub all: bool,
}

#[uniffi::remote(Record)]
pub struct Dir {
    pub name: String,
    pub path: String,
    pub shown: String,
    pub git: bool,
    pub used: Option<u64>,
    pub folders: Option<u32>,
    pub added: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Inside {
    pub path: String,
    pub shown: String,
    pub above: Vec<Entry>,
    pub folders: Vec<Dir>,
}
