use shed_ui_core::{Speech, Uttered};

#[uniffi::remote(Record)]
pub struct Uttered {
    pub place: String,
    pub start: u32,
    pub end: u32,
}

/// A message as someone would read it out, and where each word of it is shown.
#[derive(uniffi::Object)]
pub struct Spoken(Speech);

#[uniffi::export]
impl Spoken {
    #[uniffi::constructor]
    #[must_use]
    pub fn new(message: &str) -> Self {
        Self(Speech::new(message))
    }

    #[must_use]
    pub fn text(&self) -> String {
        self.0.text.clone()
    }

    #[must_use]
    pub fn spot(&self, at: u32, length: u32) -> Option<Uttered> {
        self.0.spot(at, length)
    }

    /// The start of the word that is shown at `at`.
    #[must_use]
    pub fn word_at(&self, place: &str, at: u32) -> Option<u32> {
        self.0.word_at(place, at)
    }
}
