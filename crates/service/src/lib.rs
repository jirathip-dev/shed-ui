mod auth;
mod bridge;
mod calls;
mod db;
mod files;
mod fold;
mod forges;
mod http;
mod hub;
mod marks;
mod own;
mod pages;
mod ports;
mod rules;
mod schedule;
mod servers;
mod terminals;
mod tunnel;
mod uploads;
mod workflow;

pub use http::router;
pub use hub::{Config, Hub};

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since 1970.
#[must_use]
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A failure told to the person as it reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Self(format!("database: {e}"))
    }
}

impl From<shed_client::Error> for Error {
    fn from(e: shed_client::Error) -> Self {
        Self(format!("shed: {e}"))
    }
}

impl From<shed_ui_forge::Error> for Error {
    fn from(e: shed_ui_forge::Error) -> Self {
        Self(e.0)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self(e.to_string())
    }
}

impl From<std::fmt::Error> for Error {
    fn from(e: std::fmt::Error) -> Self {
        Self(e.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self(format!("json: {e}"))
    }
}

pub(crate) fn fail<T>(why: impl Into<String>) -> Result<T, Error> {
    Err(Error(why.into()))
}
