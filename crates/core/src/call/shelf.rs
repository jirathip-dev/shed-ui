use serde::{Deserialize, Serialize};

use crate::shelf::Shelf;

/// Where threads stand in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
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
