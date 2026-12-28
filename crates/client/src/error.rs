use std::fmt;

/// Why a request failed. Only `Refused` says for sure that nothing came of it and nothing will.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Unpaired,
    Offline(String),
    Refused(String),
    Unsure(String),
}

impl Error {
    /// Whether what was asked may have been done all the same, since no answer came.
    #[must_use]
    pub const fn leaves_open(&self) -> bool {
        matches!(self, Self::Offline(_) | Self::Unsure(_))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unpaired => f.write_str("This device is not paired"),
            Self::Offline(_) => f.write_str("The shed-ui service cannot be reached"),
            Self::Refused(why) | Self::Unsure(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Error {}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        Self::Offline(e.without_url().to_string())
    }
}
