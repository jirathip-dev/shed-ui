mod auth;
mod awake;
mod bridge;
mod calls;
mod chrome;
mod cloud;
mod config;
mod control;
mod crew;
mod current;
mod db;
mod deeds;
mod device;
mod early;
mod far;
mod files;
mod fold;
mod forges;
mod glass;
mod gone;
mod ground;
mod guide;
mod health;
mod hooks;
mod http;
mod hub;
mod icons;
mod left;
mod linked;
mod marks;
mod moment;
mod oauth;
mod offers;
mod old;
mod outside;
mod own;
mod pages;
mod pen;
mod ports;
mod push;
mod questions;
mod relay;
mod repos;
mod review;
mod rules;
mod schedule;
mod scribe;
mod servers;
mod settled;
mod shared;
mod shed;
mod skills;
mod spent;
mod terminals;
mod tidings;
mod trouble;
mod tunnel;
mod uploads;
mod vault;
mod watch;
mod world;
mod writer;

pub use config::Config;
pub use health::Reading;
pub use http::router;
pub use hub::Hub;
pub use outside::cli;
pub use relay::run as relay;

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since 1970.
#[must_use]
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Microseconds since 1970.
#[must_use]
pub fn moment() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| u64::try_from(d.as_micros()).unwrap_or_default())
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

const DATABASE: &str = "database: ";
const OPEN: &str = "not known yet: ";
const SHED: &str = "shed: ";

impl Error {
    fn is_shed(&self) -> bool {
        self.0.starts_with(SHED) || self.0 == shed::SILENT
    }

    /// One that leaves open whether it was done, so that it is asked again under the same name.
    #[must_use]
    pub fn open(why: &str) -> Self {
        Self(format!("{OPEN}{why}"))
    }

    /// Whether this says nothing about what was asked: the service itself failed, or nobody knows yet whether it was done.
    #[must_use]
    pub fn is_own(&self) -> bool {
        self.0.starts_with(DATABASE) || self.0.starts_with(OPEN)
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Self(format!("{DATABASE}{e}"))
    }
}

impl From<shed_client::Error> for Error {
    fn from(e: shed_client::Error) -> Self {
        if matches!(&e, shed_client::Error::Io { source, .. } if source.kind() == std::io::ErrorKind::TimedOut) {
            return Self(shed::SILENT.into());
        }
        Self(format!("{SHED}{e}"))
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
