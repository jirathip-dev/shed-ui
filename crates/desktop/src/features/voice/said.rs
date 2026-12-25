use serde::{Deserialize, Serialize};

use crate::base::helper::once;

/// One line the voice program prints.
#[derive(Debug, Default, Deserialize)]
pub struct Said {
    pub kind: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub amount: f32,
    #[serde(default)]
    pub at: u32,
    #[serde(default)]
    pub long: u32,
}

/// A language that can be written down, or a microphone.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// What the voice program lists, or nothing.
pub fn named(what: &str) -> Vec<Named> {
    once("voice", &[what]).unwrap_or_default()
}
