use serde::{Deserialize, Serialize};

/// Something the computer runs short of.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Strain {
    pub id: String,
    pub text: String,
    pub about: String,
}
