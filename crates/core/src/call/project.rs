use serde::{Deserialize, Serialize};

/// What to do with projects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum ProjectCall {
    Add { path: String },
    Clone { url: String, parent: String },
    Rename { project: String, name: String },
    Remove { project: String },
}
