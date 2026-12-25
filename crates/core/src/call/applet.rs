use serde::{Deserialize, Serialize};

/// What the apps do for a view that a server gave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum AppletCall {
    Ask {
        thread: String,
        file: String,
        body: String,
        sure: bool,
    },
}
