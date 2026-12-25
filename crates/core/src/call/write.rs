use serde::{Deserialize, Serialize};

/// What a small model writes beside the agents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum WriteCall {
    Tidy { text: String, before: String },
    Words,
    Hear { upload: String, language: String },
    Dismiss { thread: String },
    Hide { thread: Option<String>, text: String },
}
