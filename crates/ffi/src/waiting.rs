use shed_ui_client::Letter;

use crate::{Connection, Trouble};

/// A file to send with a message.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Packed {
    pub name: String,
    pub contents: Contents,
}

/// What a file to send holds: its bytes, or the path on this device where they are.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum Contents {
    Bytes { bytes: Vec<u8> },
    At { path: String },
}

impl From<Contents> for shed_ui_client::Contents {
    fn from(contents: Contents) -> Self {
        match contents {
            Contents::Bytes { bytes } => Self::Bytes(bytes),
            Contents::At { path } => Self::At(path.into()),
        }
    }
}

impl From<Packed> for shed_ui_client::Packed {
    fn from(file: Packed) -> Self {
        Self {
            name: file.name,
            contents: file.contents.into(),
        }
    }
}

/// A message that waits until the service can be reached.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Waiting {
    pub id: String,
    pub thread: Option<String>,
    /// None: a change to the thread, such as settling it.
    pub text: Option<String>,
    pub files: Vec<String>,
    pub refused: Option<String>,
    /// What stands beside it: why it was refused, or what it waits for.
    pub says: String,
    /// Whether to offer to edit or remove it. Not while it may have arrived.
    pub can_come_back: bool,
}

impl From<&Letter> for Waiting {
    fn from(letter: &Letter) -> Self {
        Self {
            id: letter.id.clone(),
            thread: letter.thread().map(str::to_owned),
            text: letter.text().map(str::to_owned),
            files: letter.files.clone(),
            refused: letter.refused.clone(),
            says: letter.says().to_owned(),
            can_come_back: letter.can_come_back(),
        }
    }
}

#[uniffi::export]
impl Connection {
    /// What waits for the service, the oldest first.
    pub fn waiting(&self) -> Vec<Waiting> {
        self.session.letters().iter().map(Into::into).collect()
    }

    /// What to tell the person about waiting messages that could not be read from this device, once.
    pub fn lost(&self) -> Option<String> {
        self.session.lost()
    }

    /// Take back something that waits. It stays when this device cannot write that down.
    pub fn take_back(&self, id: &str) -> Result<(), Trouble> {
        Ok(self.session.take_back(id).map(drop)?)
    }
}
