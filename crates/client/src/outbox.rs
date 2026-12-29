use std::io::ErrorKind;
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use shed_ui_core::model::Detail;
use shed_ui_core::{Command, Reply, Snapshot};

use crate::disk;
use crate::kept::{AGAIN, Kept, UNKEPT};
use crate::letter::{Letter, Packed};
use crate::{Error, Link, Session, Shared, lock};

const SEEN: &str = "seen.json";
const MAYBE: &str = "The answer was lost, so it may have arrived. Look in the thread before you send it again";
const SOON: Duration = Duration::from_secs(1);

#[derive(Default, Serialize, Deserialize)]
struct Seen {
    snapshot: Snapshot,
    details: Vec<Detail>,
}

static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);

pub(crate) fn clock() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

pub(crate) fn passed() -> Duration {
    BEGAN.elapsed()
}

pub(crate) fn new_id() -> String {
    let now = clock();
    format!("{:x}", now.as_nanos())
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
        let seen: Seen = disk::read(&folder.join(SEEN));
        let kept = Kept {
            details: seen.details,
            ..Kept::read(folder)
        };
        Self::begin(url, token, kept, seen.snapshot, changed)
    }

    /// [`Session::open`] that keeps what is asked for in memory while the service is away. The app has its own record of that.
    pub fn open_waiting(url: &str, token: &str, changed: impl Fn() + Send + Sync + 'static) -> Result<Self, Error> {
        let kept = Kept {
            loose: true,
            ..Kept::default()
        };
        Self::begin(url, token, kept, Snapshot::default(), changed)
    }

    /// Write down what is known now, such as when the app leaves the front.
    pub fn keep(&self) {
        let seen = {
            let store = self.store();
            let mut kept = lock(&self.shared.kept);
            for detail in store.details.values() {
                kept.hold(detail);
            }
            if !kept.gone.is_empty() {
                let letters = kept.letters.clone();
                kept.save(letters).ok();
            }
            Seen {
                snapshot: store.snapshot.clone(),
                details: kept.details.clone(),
            }
        };
        let folder = lock(&self.shared.kept).folder.clone();
        if let Some(folder) = folder.filter(|_| !seen.snapshot.host.is_empty()) {
            disk::write(&folder, SEEN, &seen).ok();
        }
    }

    pub fn letters(&self) -> Vec<Letter> {
        let kept = lock(&self.shared.kept);
        let shown = |l: &&Letter| kept.going.get(&l.id).is_none_or(|g| g.shown);
        kept.letters.iter().filter(shown).cloned().collect()
    }

    /// What to tell the person about messages that could not be read from this device, once.
    pub fn lost(&self) -> Option<String> {
        lock(&self.shared.kept).lost.take()
    }

    /// Take a letter back before it is sent. It stays when it may have left already, or when this device cannot write that down.
    pub fn take_back(&self, id: &str) -> Result<Option<Letter>, Error> {
        let letter = lock(&self.shared.kept).remove(id)?;
        (self.shared.changed)();
        Ok(letter)
    }
}

impl Shared {
    pub(crate) fn is_online(&self) -> bool {
        *lock(&self.link) == Link::Online
    }

    pub(crate) async fn unkept(
        self: Arc<Self>,
        id: String,
        command: Command,
        files: Vec<Packed>,
    ) -> Result<Reply, Error> {
        let mut letter = Letter {
            id,
            command,
            files: Vec::new(),
            refused: None,
            begun: false,
        };
        for (at, file) in files.into_iter().enumerate() {
            let sent = self.file_up(&letter.id, at, &file.name, || Ok(file.bytes)).await;
            letter.enclose(sent.map_err(|_| Error::Unsure(UNKEPT.into()))?);
        }
        let asked = lock(&self.store).asks();
        let reply = match self.call_once(&letter.command, Some(&letter.id)).await {
            Err(Error::Offline(_)) => return Err(Error::Unsure(MAYBE.into())),
            Err(e @ Error::Unsure(_)) => return Err(e),
            reply => {
                lock(&self.kept).tried.remove(&letter.id);
                reply?
            }
        };
        if self.take(&letter.command, &reply, asked) {
            (self.changed)();
        }
        Ok(reply)
    }

    pub(crate) async fn at_once(self: Arc<Self>, id: String, command: Command) -> Result<Option<Reply>, Error> {
        let asked = lock(&self.store).asks();
        let mut call = Box::pin(self.call_once(&command, Some(&id)));
        let soon = tokio::time::timeout(SOON, &mut call).await;
        let done = if let Ok(done) = soon {
            done
        } else {
            lock(&self.kept).show(&id);
            (self.changed)();
            call.await
        };
        {
            let mut kept = lock(&self.kept);
            kept.comes_back(&id, done.as_ref().is_err_and(Error::never_left));
            if matches!(done, Err(Error::Unsure(_))) {
                kept.rest(&id, passed());
            }
            if matches!(done, Err(Error::Offline(_) | Error::Unsure(_))) {
                return Ok(None);
            }
            kept.sent(&id);
        }
        tokio::spawn(Arc::clone(&self).deliver());
        let reply = done;
        if let Ok(reply) = &reply {
            self.take(&command, reply, asked);
        }
        (self.changed)();
        reply.map(Some)
    }

    pub(crate) async fn deliver(self: Arc<Self>) {
        while Arc::clone(&self).go_round().await {
            if std::mem::replace(&mut lock(&self.kept).pausing, true) {
                return;
            }
            tokio::time::sleep(AGAIN).await;
            lock(&self.kept).pausing = false;
        }
    }

    async fn go_round(self: Arc<Self>) -> bool {
        if !self.is_online() || std::mem::replace(&mut lock(&self.kept).sending, true) {
            return false;
        }
        loop {
            let (next, later) = {
                let mut kept = lock(&self.kept);
                let next = kept.next(passed());
                kept.sending = next.is_some();
                (next, kept.rests())
            };
            let Some(letter) = next else { return later };
            let id = letter.id.clone();
            match self.send(letter).await {
                Ok(()) => lock(&self.kept).sent(&id),
                Err(Error::Refused(why)) => lock(&self.kept).refuse(&id, &why),
                Err(Error::Unsure(_)) => lock(&self.kept).rest(&id, passed()),
                Err(why) => {
                    let mut kept = lock(&self.kept);
                    let lost = why.leaves_open() && !why.never_left();
                    if lost {
                        kept.rest(&id, passed());
                    }
                    if !lost || !self.is_online() {
                        kept.sending = false;
                        drop(kept);
                        (self.changed)();
                        self.wake.notify_one();
                        return false;
                    }
                }
            }
            (self.changed)();
        }
    }

    async fn file_up(
        &self,
        letter: &str,
        at: usize,
        name: &str,
        bytes: impl FnOnce() -> Result<Vec<u8>, Error>,
    ) -> Result<String, Error> {
        let known = lock(&self.kept).tried.get(letter).and_then(|t| t.up.get(&at).cloned());
        if let Some(upload) = known {
            return Ok(upload);
        }
        let upload = self.upload(name, bytes()?).await?;
        let mut kept = lock(&self.kept);
        let tried = kept.tried.entry(letter.to_owned()).or_default();
        tried.up.insert(at, upload.clone());
        Ok(upload)
    }

    async fn files_up(&self, letter: &mut Letter) -> Result<(), Error> {
        for (at, name) in std::mem::take(&mut letter.files).iter().enumerate() {
            let place = lock(&self.kept).place(&letter.id, at);
            let bytes = || {
                let bytes = place.map_or_else(|| Err(ErrorKind::NotFound.into()), std::fs::read);
                bytes.map_err(|e| Error::Refused(format!("Not sent, since {name} cannot be read: {e}")))
            };
            let upload = self.file_up(&letter.id, at, name, bytes).await?;
            letter.enclose(upload);
        }
        Ok(())
    }

    async fn send(&self, mut letter: Letter) -> Result<(), Error> {
        if let Err(why) = self.files_up(&mut letter).await {
            let asks = letter.begun && matches!(why, Error::Refused(_));
            return if asks && self.arrived(&letter.id).await? {
                Ok(())
            } else {
                Err(why)
            };
        }
        if !lock(&self.kept).goes(&letter.id, true)? {
            return Err(Error::Refused("It was taken back".into()));
        }
        (self.changed)();
        let asked = lock(&self.store).asks();
        let reply = self.call_once(&letter.command, Some(&letter.id)).await;
        let never_left = reply.as_ref().is_err_and(Error::never_left);
        lock(&self.kept).comes_back(&letter.id, never_left);
        self.take(&letter.command, &reply?, asked);
        Ok(())
    }

    pub(crate) fn recall(&self, thread: &str) -> bool {
        let mut store = lock(&self.store);
        if store.details.contains_key(thread) || store.is_removed(thread) {
            return false;
        }
        let Some(seen) = lock(&self.kept).seen(thread) else {
            return false;
        };
        store.recall(thread, Detail { at: 0, ..seen });
        true
    }
}
