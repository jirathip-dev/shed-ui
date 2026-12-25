use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use shed_ui_core::model::Detail;
use shed_ui_core::{Command, Reply, Snapshot, ThreadCall};

use crate::{Error, Link, Session, Shared, lock};

const LETTERS: &str = "letters.json";
const SEEN: &str = "seen.json";
const THREADS: usize = 12;

/// A file that goes with a message: already sent, or its bytes.
#[derive(Debug, Clone)]
pub struct Packed {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Something asked for while the service was away, sent once it is back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Letter {
    pub id: String,
    pub command: Command,
    /// The names of the files that still have to be sent.
    pub files: Vec<String>,
    /// Why the service refused it.
    pub refused: Option<String>,
}

impl Letter {
    /// The thread it is for; none: a new one.
    #[must_use]
    pub fn thread(&self) -> Option<&str> {
        match &self.command {
            Command::Thread(
                ThreadCall::Send { thread, .. }
                | ThreadCall::Settle { thread, .. }
                | ThreadCall::Snooze { thread, .. }
                | ThreadCall::SnoozeTill { thread, .. },
            ) => Some(thread),
            _ => None,
        }
    }

    /// The message in it, when it holds one.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match &self.command {
            Command::Thread(ThreadCall::Send { text, .. }) => Some(text),
            Command::Thread(ThreadCall::Start(start)) => Some(&start.text),
            _ => None,
        }
    }

    fn enclose(&mut self, upload: String) {
        match &mut self.command {
            Command::Thread(ThreadCall::Send { files, .. }) => files.push(upload),
            Command::Thread(ThreadCall::Start(start)) => start.files.push(upload),
            _ => {}
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Seen {
    snapshot: Snapshot,
    details: Vec<Detail>,
}

#[derive(Default)]
pub(crate) struct Kept {
    folder: Option<PathBuf>,
    letters: Vec<Letter>,
    details: Vec<Detail>,
    sending: bool,
}

fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    let bytes = std::fs::read(path).unwrap_or_default();
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn write(folder: &Path, name: &str, value: &impl Serialize) -> Result<(), Error> {
    let (half, whole) = (folder.join(format!("{name}.half")), folder.join(name));
    let done = serde_json::to_vec(value)
        .map_err(std::io::Error::other)
        .and_then(|bytes| std::fs::write(&half, bytes))
        .and_then(|()| std::fs::rename(&half, &whole));
    done.map_err(|e| Error::Refused(format!("This device cannot keep it: {e}")))
}

fn new_id() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("{:x}", now.as_nanos())
}

impl Kept {
    fn save(&self) -> Result<(), Error> {
        let folder = self.folder.as_deref();
        folder.map_or(Ok(()), |folder| write(folder, LETTERS, &self.letters))
    }

    fn place(&self, letter: &str, at: usize) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join(letter).join(at.to_string()))
    }

    fn put(&mut self, id: String, command: Command, files: &[Packed]) -> Result<(), Error> {
        let Some(folder) = self.folder.clone() else {
            return Err(Error::Offline(String::new()));
        };
        let letter = Letter {
            id,
            command,
            files: files.iter().map(|f| f.name.clone()).collect(),
            refused: None,
        };
        let own = folder.join(&letter.id);
        let kept = std::fs::create_dir_all(&own).and_then(|()| {
            let mut all = files.iter().enumerate();
            all.try_for_each(|(at, file)| std::fs::write(own.join(at.to_string()), &file.bytes))
        });
        kept.map_err(|e| Error::Refused(format!("This device cannot keep it: {e}")))?;
        self.letters.push(letter);
        self.save()
    }

    fn remove(&mut self, id: &str) -> Option<Letter> {
        let at = self.letters.iter().position(|l| l.id == id)?;
        let letter = self.letters.remove(at);
        if let Some(folder) = &self.folder {
            std::fs::remove_dir_all(folder.join(id)).ok();
        }
        self.save().ok();
        Some(letter)
    }

    pub(crate) fn hold(&mut self, detail: &Detail) {
        if self.folder.is_some() {
            self.details.retain(|d| d.thread.id != detail.thread.id);
            self.details.insert(0, detail.clone());
            self.details.truncate(THREADS);
        }
    }

    pub(crate) fn seen(&self, thread: &str) -> Option<Detail> {
        self.details.iter().find(|d| d.thread.id == thread).cloned()
    }
}

impl Session {
    /// [`Session::open`] with a folder for what is read and asked for while the service is away.
    pub fn open_kept(
        url: &str,
        token: &str,
        folder: &Path,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, Error> {
        std::fs::create_dir_all(folder).map_err(|e| Error::Refused(e.to_string()))?;
        let seen: Seen = read(&folder.join(SEEN));
        let kept = Kept {
            letters: read(&folder.join(LETTERS)),
            details: seen.details,
            folder: Some(folder.to_owned()),
            sending: false,
        };
        Self::begin(url, token, kept, seen.snapshot, changed)
    }

    /// Write down what is known now, such as when the app leaves the front.
    pub fn keep(&self) {
        let seen = {
            let store = self.store();
            let mut kept = lock(&self.shared.kept);
            for detail in store.details.values() {
                kept.hold(detail);
            }
            Seen {
                snapshot: store.snapshot.clone(),
                details: kept.details.clone(),
            }
        };
        let folder = lock(&self.shared.kept).folder.clone();
        if let Some(folder) = folder.filter(|_| !seen.snapshot.host.is_empty()) {
            write(&folder, SEEN, &seen).ok();
        }
    }

    /// Do it now, or keep it until the service is back. Says what came of it, or none when it waits.
    pub async fn post(&self, command: Command, files: Vec<Packed>) -> Result<Option<Reply>, Error> {
        let Some(runtime) = &self.runtime else {
            return Err(Error::Offline(String::new()));
        };
        let (id, online) = (new_id(), self.link() == Link::Online);
        if files.is_empty() && online {
            let (shared, command, id) = (Arc::clone(&self.shared), command.clone(), id.clone());
            let work = runtime.spawn(async move {
                let reply = shared.call_once(&command, Some(&id)).await?;
                if shared.take(&command, &reply) {
                    (shared.changed)();
                }
                Ok(reply)
            });
            match work.await.map_err(|e| Error::Offline(e.to_string()))? {
                Err(Error::Offline(_)) => {}
                done => return done.map(Some),
            }
        }
        lock(&self.shared.kept).put(id, command, &files)?;
        (self.shared.changed)();
        if online {
            runtime.spawn(Arc::clone(&self.shared).deliver());
        }
        Ok(None)
    }

    pub fn letters(&self) -> Vec<Letter> {
        lock(&self.shared.kept).letters.clone()
    }

    /// Take a letter back before it is sent.
    pub fn take_back(&self, id: &str) -> Option<Letter> {
        let letter = lock(&self.shared.kept).remove(id);
        (self.shared.changed)();
        letter
    }
}

impl Shared {
    pub(crate) async fn deliver(self: Arc<Self>) {
        if std::mem::replace(&mut lock(&self.kept).sending, true) {
            return;
        }
        let mut done = BTreeSet::new();
        loop {
            let next = {
                let mut kept = lock(&self.kept);
                let next = kept
                    .letters
                    .iter()
                    .find(|l| l.refused.is_none() && !done.contains(&l.id));
                let next = next.cloned();
                kept.sending = next.is_some();
                next
            };
            let Some(letter) = next else { return };
            let id = letter.id.clone();
            done.insert(id.clone());
            match self.send(letter).await {
                Ok(()) => drop(lock(&self.kept).remove(&id)),
                Err(Error::Refused(why)) => {
                    let mut kept = lock(&self.kept);
                    if let Some(letter) = kept.letters.iter_mut().find(|l| l.id == id) {
                        letter.refused = Some(why);
                    }
                    kept.save().ok();
                }
                Err(_) => {
                    lock(&self.kept).sending = false;
                    self.wake.notify_one();
                    return;
                }
            }
            (self.changed)();
        }
    }

    async fn send(&self, mut letter: Letter) -> Result<(), Error> {
        for (at, name) in std::mem::take(&mut letter.files).iter().enumerate() {
            let place = lock(&self.kept).place(&letter.id, at);
            let bytes = place.and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
            let upload = self.upload(name, bytes).await?;
            letter.enclose(upload);
        }
        let reply = self.call_once(&letter.command, Some(&letter.id)).await?;
        self.take(&letter.command, &reply);
        Ok(())
    }

    pub(crate) fn recall(&self, thread: &str) -> bool {
        let mut store = lock(&self.store);
        if store.details.contains_key(thread) {
            return false;
        }
        let Some(seen) = lock(&self.kept).seen(thread) else {
            return false;
        };
        store.details.insert(thread.to_owned(), seen);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(text: &str) -> Command {
        ThreadCall::Send {
            thread: "t".into(),
            text: text.into(),
            files: Vec::new(),
            now: false,
        }
        .into()
    }

    #[test]
    fn a_letter_and_its_files_stay_until_it_is_taken_out() {
        let dir = std::env::temp_dir().join(format!("shed-ui-letters-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut kept = Kept {
            folder: Some(dir.clone()),
            ..Kept::default()
        };
        let file = Packed {
            name: "a.txt".into(),
            bytes: b"one".to_vec(),
        };
        kept.put("1a".into(), send("Fix it"), &[file]).unwrap();
        let again: Vec<Letter> = read(&dir.join(LETTERS));
        assert_eq!(again, kept.letters);
        assert_eq!((again[0].thread(), again[0].text()), (Some("t"), Some("Fix it")));
        let place = kept.place(&again[0].id, 0).unwrap();
        assert_eq!(std::fs::read(&place).unwrap(), b"one");
        assert!(kept.remove(&again[0].id).is_some() && !place.exists());
        assert_eq!(read::<Vec<Letter>>(&dir.join(LETTERS)), Vec::<Letter>::new());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nothing_is_kept_without_a_folder() {
        let mut kept = Kept::default();
        kept.hold(&Detail::default());
        assert!(kept.put("1a".into(), send("x"), &[]).is_err() && kept.seen("").is_none());
    }
}
