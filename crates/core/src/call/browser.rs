use serde::{Deserialize, Serialize};

use crate::job::Did;

/// What the embedded browser needs to know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum BrowserCall {
    Ports { thread: String },
    Stop { thread: String, port: u16 },
    Take { id: String },
    Did { id: String, did: Did },
}
