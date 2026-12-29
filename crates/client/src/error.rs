use std::fmt;

use reqwest::StatusCode;
use shed_ui_core::call::Failure;

const OLDER: &str = "The shed-ui service there is older than this app and does not know this yet. Update it first";
const UNKNOWN: &str = "Failed to deserialize";

pub(crate) fn said(status: StatusCode, body: &str) -> String {
    if let Ok(failure) = serde_json::from_str::<Failure>(body) {
        failure.error
    } else if status == StatusCode::UNPROCESSABLE_ENTITY && body.starts_with(UNKNOWN) {
        OLDER.to_owned()
    } else {
        format!("The service answered {status}")
    }
}

/// Why a request failed. Only `Refused` says for sure that nothing came of it; `Offline` without a word, that nothing was sent.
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

    pub(crate) const fn never_left(&self) -> bool {
        matches!(self, Self::Offline(why) if why.is_empty())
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
        let why = if e.is_connect() {
            String::new()
        } else {
            e.without_url().to_string()
        };
        Self::Offline(why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_that_does_not_know_a_command_is_called_older() {
        let no = StatusCode::UNPROCESSABLE_ENTITY;
        let unknown = "Failed to deserialize the JSON body into the target type: unknown variant `find`";
        assert_eq!(said(no, unknown), OLDER);
        assert_eq!(
            said(no, r#"{"error":"That folder is not there"}"#),
            "That folder is not there"
        );
        assert_eq!(said(no, ""), "The service answered 422 Unprocessable Entity");
        assert_eq!(
            said(StatusCode::BAD_GATEWAY, unknown),
            "The service answered 502 Bad Gateway"
        );
    }
}
