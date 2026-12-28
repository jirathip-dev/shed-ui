use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// What a prompt of the service to the control thread is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum News {
    Lines(Vec<u64>),
    Closing,
}

/// A prompt with what is attached to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Saved")]
pub struct Held {
    /// What tells it from every other one, also from one with the same words. It never changes.
    pub key: u64,
    pub text: String,
    pub files: Vec<String>,
    /// The name its client gave it, by which it knows one that comes twice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub once: Option<String>,
    /// It goes out only when the person sends it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub by_hand: bool,
    /// It was queued when the person stopped the thread, and stays until the person goes on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub rests: bool,
    /// What the service tells the control thread with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub news: Option<News>,
}

#[derive(Deserialize)]
struct Saved {
    #[serde(default)]
    key: u64,
    text: String,
    files: Vec<String>,
    #[serde(default)]
    once: Option<String>,
    #[serde(default)]
    by_hand: bool,
    #[serde(default)]
    alone: bool,
    #[serde(default)]
    rests: bool,
    #[serde(default)]
    news: Option<News>,
}

impl From<Saved> for Held {
    fn from(saved: Saved) -> Self {
        Self {
            key: saved.key,
            text: saved.text,
            files: saved.files,
            once: saved.once,
            by_hand: saved.by_hand || saved.alone,
            rests: saved.rests,
            news: saved.news,
        }
    }
}

impl Default for Held {
    fn default() -> Self {
        Self {
            key: new_key(),
            text: String::new(),
            files: Vec::new(),
            once: None,
            by_hand: false,
            rests: false,
            news: None,
        }
    }
}

pub(super) static LAST: AtomicU64 = AtomicU64::new(0);

/// A number higher than every one before, also than those of another run of the service. Never 0.
pub fn new_key() -> u64 {
    LAST.fetch_max(crate::moment(), Ordering::SeqCst);
    LAST.fetch_add(1, Ordering::SeqCst) + 1
}

impl Held {
    pub fn new(text: String, files: Vec<String>) -> Self {
        Self {
            text,
            files,
            ..Self::default()
        }
    }

    /// Whether it is the same prompt, whatever it waits for.
    pub const fn is(&self, other: &Self) -> bool {
        self.key == other.key
    }

    /// Whether it has to wait for the running turn to end.
    pub fn keeps_out(&self) -> bool {
        self.text.starts_with('/')
    }
}
