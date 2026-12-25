use serde::{Deserialize, Serialize};

/// What to do with projects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum ProjectCall {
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
