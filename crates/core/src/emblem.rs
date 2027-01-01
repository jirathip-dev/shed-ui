use serde::{Deserialize, Serialize};

/// An agent's own icon, drawn small, as a PNG in base64.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Emblem {
    pub day: String,
    /// The one for dark ground, when it needs another.
    #[serde(default)]
    pub night: Option<String>,
}

impl Emblem {
    #[must_use]
    pub fn on(&self, dark: bool) -> &str {
        self.night.as_deref().filter(|_| dark).unwrap_or(&self.day)
    }
}
