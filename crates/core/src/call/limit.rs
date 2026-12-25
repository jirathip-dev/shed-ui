use serde::{Deserialize, Serialize};

/// What to do with a thread whose agent reached its usage limit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum LimitCall {
    Resume { thread: String },
    AtReset { thread: String, resume: bool },
}
