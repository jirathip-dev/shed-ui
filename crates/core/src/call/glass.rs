use serde::{Deserialize, Serialize};

use crate::glass::Touch;

/// What a person can do with live pictures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum GlassCall {
    List { thread: String },
    Touch { id: String, how: Touch },
    Close { id: String },
}
