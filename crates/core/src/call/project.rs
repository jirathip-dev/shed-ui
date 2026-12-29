use serde::{Deserialize, Serialize};

use crate::model::Entry;

/// What to do with projects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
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

/// The Git projects that a search found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    pub projects: Vec<Dir>,
    /// Whether the search came to its end. It goes five folders deep, and stops early after some time and at some number.
    pub all: bool,
}

/// A folder that may become a project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dir {
    pub name: String,
    pub path: String,
    /// The path for people, with `~` for the home folder.
    pub shown: String,
    /// Whether it is a Git project.
    pub git: bool,
    /// When Git was last used in it, in seconds.
    pub used: Option<u64>,
    /// How many folders it holds; none: not counted.
    pub folders: Option<u32>,
    /// The id of the project that it is already; none also for an archived one, which adding brings back.
    pub added: Option<String>,
}

/// What a folder holds, and the way to it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inside {
    pub path: String,
    /// The path for people, with `~` for the home folder.
    pub shown: String,
    /// The folders above it, from the home folder down.
    pub above: Vec<Entry>,
    pub folders: Vec<Dir>,
}
