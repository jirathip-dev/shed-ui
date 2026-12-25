use serde::{Deserialize, Serialize};

use crate::board::Poke;

/// The widgets agents made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum BoardCall {
    List,
    Poke {
        board: String,
        at: u32,
        name: String,
        poke: Poke,
    },
    Push {
        board: String,
        at: u32,
        name: String,
    },
    Remove {
        board: String,
    },
}
