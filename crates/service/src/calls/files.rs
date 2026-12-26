use std::path::{Path, PathBuf};

use shed_ui_core::place::parted;
use shed_ui_core::{Body, FilesCall, Reply};

use crate::hub::{Hub, Live};
use crate::{Error, fail, files};

fn names(text: &str, path: &str) -> bool {
    let goes_on = |c: char| c.is_alphanumeric() || matches!(c, '/' | '-' | '_');
    text.split(path).skip(1).any(|after| !after.starts_with(goes_on))
}

impl Hub {
    pub(super) fn files_call(&self, call: FilesCall) -> Result<Reply, Error> {
        match call {
            FilesCall::List { thread, path } => Ok(Reply::Entries {
                entries: files::list(&self.folder(&thread)?, &path)?,
            }),
            FilesCall::Read { thread, path } => {
                let (root, path) = self.nearby(&thread, &path)?;
                files::read(&root, &path).map(|text| Reply::Text { text })
            }
            FilesCall::Save {
                thread,
                path,
                was,
                text,
            } => {
                let folder = self.folder(&thread)?;
                if self.prepares(&folder) {
                    return fail("The folder of this thread is still being prepared");
                }
                if self.world().live(parted(&thread).0).is_ok_and(|l| l.record.unmade) {
                    return fail("The worktree of this thread was not made");
                }
                files::save(&folder, &path, &was, &text).map(|()| Reply::Done)
            }
            FilesCall::Find { thread, query } => Ok(Reply::Names {
                names: files::find(self.files_of(&thread)?, &query),
            }),
            FilesCall::Mention { thread, pulls, query } => Ok(Reply::Offers {
                offers: if pulls {
                    self.pulls_named(&thread, &query)?
                } else {
                    self.named(&thread, &query)
                },
            }),
        }
    }

    fn prepares(&self, folder: &Path) -> bool {
        let world = self.world();
        let made = |l: &Live| {
            let works = l.record.thread.status.busy() || l.launching.try_lock().is_err();
            l.record.landing.is_some() || (l.record.unready && works)
        };
        let mut threads = world.threads.values();
        threads.any(|l| Path::new(&l.record.thread.cwd) == folder && made(l))
    }

    /// The bytes of a file in a thread's folder.
    pub fn read_raw(&self, thread: &str, path: &str) -> Result<Vec<u8>, Error> {
        let (root, path) = self.nearby(thread, path)?;
        files::raw(&root, &path)
    }

    fn nearby(&self, thread: &str, path: &str) -> Result<(PathBuf, String), Error> {
        let (root, given) = (self.folder(thread)?, Path::new(path));
        let real = root.canonicalize().unwrap_or_else(|_| root.clone());
        if !given.is_absolute() || given.starts_with(&root) || given.starts_with(real) {
            return Ok((root, path.to_owned()));
        }
        let sent = self.from_guest(parted(thread).0, given);
        let named = self
            .world()
            .db
            .items(parted(thread).0)?
            .iter()
            .any(|item| match &item.body {
                Body::User { text, .. } | Body::Assistant { text } => names(text, path),
                _ => false,
            });
        match (given.parent(), given.file_name()) {
            (Some(folder), Some(name)) if named || sent => Ok((folder.to_owned(), name.to_string_lossy().into_owned())),
            _ => fail("That path is outside the thread's folder"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::names;

    #[test]
    fn a_message_has_to_name_the_whole_path() {
        assert!(names("See /tmp/a.txt.", "/tmp/a.txt"));
        assert!(names("[a](/tmp/a.txt:4) and /tmp/a.txt2", "/tmp/a.txt"));
        assert!(!names("See /tmp/a.txt2 and /tmp/a.txt/b", "/tmp/a.txt"));
        assert!(!names("See /tmp", "/tmp/a.txt"));
    }
}
