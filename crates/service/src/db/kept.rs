use std::collections::BTreeMap;

use rusqlite::{OptionalExtension as _, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::Db;
use crate::Error;

impl Db {
    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, Error> {
        let found = self
            .0
            .query_row("SELECT json FROM kv WHERE key = ?1", [key], |r| r.get::<_, String>(0));
        found
            .optional()?
            .map(|text| Ok(serde_json::from_str(&text)?))
            .transpose()
    }

    /// What is kept under a key; none also when that is no JSON. It fails only when the database cannot be read.
    pub fn legible(&self, key: &str) -> Result<Option<serde_json::Value>, Error> {
        Ok(self.raw(key)?.and_then(|text| serde_json::from_slice(&text).ok()))
    }

    /// The bytes that are kept under a key, whatever they are.
    pub fn raw(&self, key: &str) -> Result<Option<Vec<u8>>, Error> {
        let bytes = |r: &rusqlite::Row<'_>| Ok(r.get_ref(0)?.as_bytes().unwrap_or_default().to_vec());
        let found = self.0.query_row("SELECT json FROM kv WHERE key = ?1", [key], bytes);
        Ok(found.optional()?)
    }

    /// Whether something is kept under a key, readable or not.
    pub fn has(&self, key: &str) -> Result<bool, Error> {
        let found = "SELECT EXISTS (SELECT 1 FROM kv WHERE key = ?1)";
        Ok(self.0.query_row(found, [key], |r| r.get(0))?)
    }

    pub fn set<T: Serialize>(&self, key: &str, value: &T) -> Result<(), Error> {
        let json = serde_json::to_string(value)?;
        self.0
            .execute("REPLACE INTO kv (key, json) VALUES (?1, ?2)", params![key, json])?;
        Ok(())
    }

    /// Keep several things under their keys, all or nothing.
    pub fn set_all(&self, all: &BTreeMap<String, serde_json::Value>) -> Result<(), Error> {
        let tx = self.0.unchecked_transaction()?;
        for (key, value) in all {
            self.set(key, value)?;
        }
        Ok(tx.commit()?)
    }

    pub fn remove(&self, key: &str) -> Result<(), Error> {
        self.0.execute("DELETE FROM kv WHERE key = ?1", [key])?;
        Ok(())
    }
}
