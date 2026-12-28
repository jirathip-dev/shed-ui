use rusqlite::{OptionalExtension as _, params};
use shed_ui_core::Device;

use super::Db;
use crate::Error;

impl Db {
    pub fn devices(&self) -> Result<Vec<Device>, Error> {
        self.all("SELECT json FROM devices")
    }

    pub fn device(&self, hash: &str) -> Result<Option<Device>, Error> {
        let found = self
            .0
            .query_row("SELECT json FROM devices WHERE hash = ?1", [hash], |r| {
                r.get::<_, String>(0)
            });
        found
            .optional()?
            .map(|text| Ok(serde_json::from_str(&text)?))
            .transpose()
    }

    pub fn save_device(&self, hash: &str, device: &Device) -> Result<(), Error> {
        let json = serde_json::to_string(device)?;
        self.0.execute(
            "REPLACE INTO devices (id, hash, json) VALUES (?1, ?2, ?3)",
            params![device.id, hash, json],
        )?;
        Ok(())
    }

    pub fn remove_device(&self, id: &str) -> Result<bool, Error> {
        Ok(self.0.execute("DELETE FROM devices WHERE id = ?1", [id])? > 0)
    }
}
