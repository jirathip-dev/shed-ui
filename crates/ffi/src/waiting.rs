use shed_ui_client::Letter;

/// A file to send with a message.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Packed {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl From<Packed> for shed_ui_client::Packed {
    fn from(file: Packed) -> Self {
        Self {
            name: file.name,
            bytes: file.bytes,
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
}

impl From<&Letter> for Waiting {
    fn from(letter: &Letter) -> Self {
        Self {
            id: letter.id.clone(),
            thread: letter.thread().map(str::to_owned),
            text: letter.text().map(str::to_owned),
            files: letter.files.clone(),
            refused: letter.refused.clone(),
        }
    }
}
