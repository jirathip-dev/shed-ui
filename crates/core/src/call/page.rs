use serde::{Deserialize, Serialize};

use crate::page::Arg;

/// What to do with the pages the service draws.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum PageCall {
    Show { place: String },
    Act { act: String, args: Vec<Arg> },
    Find { link: String },
}
