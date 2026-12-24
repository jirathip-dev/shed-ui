use serde::{Deserialize, Serialize};

/// What to do with the files in a thread's folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum FilesCall {
    List {
        thread: String,
        path: String,
    },
    Read {
        thread: String,
        path: String,
    },
    Save {
        thread: String,
        path: String,
        was: String,
        text: String,
    },
    Find {
        thread: String,
        query: String,
    },
    Mention {
        thread: String,
        pulls: bool,
        query: String,
    },
}
