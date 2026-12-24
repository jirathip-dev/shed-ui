use shed_ui_core::{FilesCall, Reply};

use crate::hub::Hub;
use crate::{Error, files};
use shed_ui_forge::git;

impl Hub {
    pub(super) fn files_call(&self, call: FilesCall) -> Result<Reply, Error> {
        match call {
            FilesCall::List { thread, path } => Ok(Reply::Entries {
                entries: files::list(&self.folder(&thread)?, &path)?,
            }),
            FilesCall::Read { thread, path } => {
                files::read(&self.folder(&thread)?, &path).map(|text| Reply::Text { text })
            }
            FilesCall::Save {
                thread,
                path,
                was,
                text,
            } => files::save(&self.folder(&thread)?, &path, &was, &text).map(|()| Reply::Done),
            FilesCall::Find { thread, query } => Ok(Reply::Names {
                names: files::find(git::files(&self.folder(&thread)?), &query),
            }),
            FilesCall::Mention { thread, pulls, query } => Ok(Reply::Offers {
                offers: if pulls {
                    self.pulls_named(&thread, &query)?
                } else {
                    self.named(&thread, &query)?
                },
            }),
        }
    }

    /// The bytes of a file in a thread's folder.
    pub fn read_raw(&self, thread: &str, path: &str) -> Result<Vec<u8>, Error> {
        files::raw(&self.folder(thread)?, path)
    }
}
