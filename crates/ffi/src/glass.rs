use shed_ui_client::Sight;
use shed_ui_core::glass::part;

use crate::{Connection, Trouble};

/// A picture of a [`shed_ui_core::Glass`], and what to ask the next one with.
#[derive(uniffi::Record)]
pub struct Seen {
    pub mark: String,
    pub bytes: Vec<u8>,
}

#[uniffi::export]
impl Connection {
    /// The next picture that differs from the one with `mark`, or nothing when it stays the same for a while.
    pub async fn glass(&self, id: String, mark: String) -> Result<Option<Seen>, Trouble> {
        let sight = self.session.glass(&id, &mark).await?;
        Ok(sight.map(|Sight { mark, bytes }| Seen { mark, bytes }))
    }
}

#[uniffi::export]
fn glass_part(at: f32, size: f32) -> u32 {
    part(at, size)
}
