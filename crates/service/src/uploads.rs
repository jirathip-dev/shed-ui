use std::path::{Path, PathBuf};

use shed_client::Calls as _;
use shed_client::proto::{ErrorCode, UploadParams};

use shed_ui_core::fmt::upload_name;

use crate::db::Held;
use crate::hub::Hub;
use crate::{Error, fail};

const CHUNK: usize = 256 << 10;

fn at(data: &Path, upload: &str) -> Result<PathBuf, Error> {
    let known = |id: &str| id.len() >= 8 && id.bytes().all(|b| b.is_ascii_alphanumeric());
    match upload.split_once('/') {
        Some((id, name)) if known(id) && !name.contains('/') && !name.starts_with('.') => {
            Ok(data.join("uploads").join(id).join(name))
        }
        _ => fail("That attachment is not known"),
    }
}

/// Why a prompt or its files did not get to the agent.
pub enum Unsent {
    Gone,
    Unsure(Error),
    Else(Error),
}

impl From<shed_client::Error> for Unsent {
    fn from(e: shed_client::Error) -> Self {
        if e.is(ErrorCode::NoSuchTerminal) {
            Self::Gone
        } else {
            Self::Else(e.into())
        }
    }
}

impl From<Error> for Unsent {
    fn from(e: Error) -> Self {
        Self::Else(e)
    }
}

impl From<std::io::Error> for Unsent {
    fn from(e: std::io::Error) -> Self {
        Self::Else(e.into())
    }
}

impl From<Unsent> for Error {
    fn from(e: Unsent) -> Self {
        match e {
            Unsent::Gone => Self("The agent is gone".into()),
            Unsent::Unsure(e) | Unsent::Else(e) => e,
        }
    }
}

impl Hub {
    /// Where a kept upload is.
    pub fn upload_path(&self, upload: &str) -> Result<PathBuf, Error> {
        at(&self.config.data, upload)
    }

    /// The bytes of a kept upload.
    pub fn read_upload(&self, upload: &str) -> Result<Vec<u8>, Error> {
        Ok(std::fs::read(at(&self.config.data, upload)?)?)
    }

    /// Keep a file until a prompt takes it along. Returns what the prompt names it by.
    pub fn keep_upload(&self, name: &str, bytes: &[u8]) -> Result<String, Error> {
        let name: String = name
            .chars()
            .map(|c| if c == '/' || c.is_control() { '-' } else { c })
            .collect();
        let name = name.trim().trim_start_matches('.');
        let upload = format!(
            "{}/{}",
            crate::auth::new_id()?,
            if name.is_empty() { "file" } else { name }
        );
        let path = at(&self.config.data, &upload)?;
        let folder = path.parent().unwrap_or(&path);
        let kept = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&path, bytes));
        if kept.is_err() {
            self.drop_upload(&upload);
        }
        kept?;
        Ok(upload)
    }

    /// Forget a kept upload.
    pub fn drop_upload(&self, upload: &str) {
        let path = at(&self.config.data, upload).ok();
        if let Some(folder) = path.as_deref().and_then(Path::parent) {
            std::fs::remove_dir_all(folder).ok();
        }
    }

    /// Give shed the files of a prompt. Returns what it calls them.
    pub fn attach(&self, terminal: &str, prompt: &Held) -> Result<Vec<String>, Unsent> {
        let (shed, mut attachments) = (self.shed(), Vec::new());
        for upload in &prompt.files {
            let bytes = std::fs::read(at(&self.config.data, upload)?)?;
            let mut handle: Option<String> = None;
            let mut offset = 0;
            let empty = bytes.is_empty().then_some(&bytes[..]);
            for chunk in empty.into_iter().chain(bytes.chunks(CHUNK)) {
                let saved = shed.upload(&UploadParams {
                    name: terminal.to_owned(),
                    file: handle.is_none().then(|| upload_name(upload).to_owned()),
                    handle: handle.take(),
                    offset,
                    data: chunk.to_vec(),
                })?;
                (handle, offset) = (Some(saved.handle), saved.size);
            }
            attachments.extend(handle);
        }
        Ok(attachments)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_kept_upload_can_be_named() {
        let data = Path::new("/data");
        assert!(
            at(data, "0123abcd/a photo.png")
                .unwrap()
                .ends_with("uploads/0123abcd/a photo.png")
        );
        for bad in ["../../etc/passwd", "0123abcd/../../x", "0123abcd/.ssh", "x", "0123abcd"] {
            assert!(at(data, bad).is_err(), "{bad}");
        }
    }
}
