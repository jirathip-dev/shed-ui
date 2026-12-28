use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use shed_ui_core::model::Detail;
use shed_ui_core::{Command, Reply, Snapshot};

use crate::disk::{self, LETTERS};
use crate::letter::{Letter, Packed};
use crate::{Error, Link, Session, Shared, lock};

const SEEN: &str = "seen.json";
const UNKEPT: &str = "This was not sent. This device cannot keep a message until your computer can be reached";
const MAYBE: &str = "The answer was lost, so it may have arrived. Look in the thread before you send it again";
const THREADS: usize = 12;
const AGAIN: Duration = Duration::from_secs(5);
const LONGEST: Duration = Duration::from_mins(5);

#[derive(Default)]
struct Tried {
    up: BTreeMap<usize, String>,
    pause: Duration,
    next: Option<Duration>,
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
    gone: Vec<String>,
    details: Vec<Detail>,
    sending: bool,
    pausing: bool,
    tried: BTreeMap<String, Tried>,
    going: BTreeMap<String, bool>,
    lost: Option<String>,
}

static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);

pub(crate) fn passed() -> Duration {
    BEGAN.elapsed()
}

pub(crate) fn new_id() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("{:x}", now.as_nanos())
}

impl Kept {
    fn read(folder: &Path) -> Self {
        let (letters, lost, usable) = disk::open(folder);
        Self {
            folder: usable.then(|| folder.to_owned()),
            letters,
            lost,
            ..Self::default()
        }
    }

    fn save(&mut self, letters: Vec<Letter>) -> Result<(), Error> {
        if let Some(folder) = &self.folder {
            disk::write(folder, LETTERS, &letters)?;
            for id in self.gone.drain(..) {
                std::fs::remove_dir_all(folder.join(id)).ok();
            }
        }
        self.letters = letters;
        Ok(())
    }

    fn place(&self, letter: &str, at: usize) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join(letter).join(at.to_string()))
    }

    fn put(&mut self, id: String, command: Command, files: &[Packed]) -> Result<(), Error> {
        if self.letters.iter().any(|l| l.id == id) {
            return Ok(());
        }
        let letter = Letter {
            id,
            command,
            files: files.iter().map(|f| f.name.clone()).collect(),
            refused: None,
        };
        let Some(folder) = &self.folder else {
            return Err(Error::Unsure(UNKEPT.into()));
        };
        let own = folder.join(&letter.id);
        let kept = std::fs::create_dir_all(&own).and_then(|()| {
            let mut all = files.iter().enumerate();
            all.try_for_each(|(at, file)| std::fs::write(own.join(at.to_string()), &file.bytes))
        });
        let kept = kept.map_err(|e| Error::Unsure(format!("This device cannot keep it: {e}")));
        let all = self.letters.iter().cloned().chain([letter]).collect();
        let done = kept.and_then(|()| self.save(all));
        if done.is_err() {
            std::fs::remove_dir_all(own).ok();
        }
        done
    }

    fn remove(&mut self, id: &str) -> Result<Option<Letter>, Error> {
        if self.going.contains_key(id) {
            return Err(Error::Refused("It is too late, the message is on its way".into()));
        }
        let mut left = self.letters.clone();
        let Some(at) = left.iter().position(|l| l.id == id) else {
            return Ok(None);
        };
        let letter = left.remove(at);
        self.gone.push(id.to_owned());
        if let Err(e) = self.save(left) {
            self.gone.pop();
            return Err(e);
        }
        self.tried.remove(id);
        Ok(Some(letter))
    }

    fn may_go(&self, id: &str, now: Duration) -> bool {
        let Some(at) = self.letters.iter().position(|l| l.id == id) else {
            return false;
        };
        let (before, rest) = self.letters.split_at(at);
        let rests = self.tried.get(id).and_then(|t| t.next).is_some_and(|next| next > now);
        rest.first().is_some_and(|own| {
            let first = !before
                .iter()
                .any(|l| l.refused.is_none() && l.touches().meets(own.touches()));
            first && !rests && own.refused.is_none() && !self.going.contains_key(id)
        })
    }

    fn next(&self, now: Duration) -> Option<Letter> {
        self.letters.iter().find(|l| self.may_go(&l.id, now)).cloned()
    }

    fn rest(&mut self, id: &str, now: Duration) {
        if self.letters.iter().all(|l| l.id != id) {
            self.tried.remove(id);
            return;
        }
        let tried = self.tried.entry(id.to_owned()).or_default();
        tried.pause = (tried.pause * 2).clamp(AGAIN, LONGEST);
        tried.next = Some(now + tried.pause);
    }

    fn rests(&self) -> bool {
        self.tried.values().any(|t| t.next.is_some())
    }

    fn goes(&mut self, id: &str, shown: bool) -> bool {
        let there = self.letters.iter().any(|l| l.id == id);
        if there {
            self.going.insert(id.to_owned(), shown);
        }
        there
    }

    fn sent(&mut self, id: &str) {
        self.letters.retain(|l| l.id != id);
        self.tried.remove(id);
        self.gone.push(id.to_owned());
        self.save(self.letters.clone()).ok();
    }

    fn refuse(&mut self, id: &str, why: &str) {
        let own = self.letters.iter_mut().filter(|l| l.id == id);
        own.for_each(|l| l.refused = Some(why.to_owned()));
        self.tried.remove(id);
        self.save(self.letters.clone()).ok();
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
        let seen: Seen = disk::read(&folder.join(SEEN));
        let kept = Kept {
            details: seen.details,
            ..Kept::read(folder)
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

    /// Do it now, or keep it until the service is back. Says what came of it, or none when it waits.
    pub async fn post(&self, command: Command, files: Vec<Packed>) -> Result<Option<Reply>, Error> {
        self.post_as(new_id(), command, files).await
    }

    /// The same under a name of its own. Asked for twice, it is one message.
    pub async fn post_as(&self, id: String, command: Command, files: Vec<Packed>) -> Result<Option<Reply>, Error> {
        let Some(runtime) = &self.runtime else {
            return Err(Error::Offline(String::new()));
        };
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(Error::Refused("That is not a name for a message".into()));
        }
        let online = self.link() == Link::Online;
        if online && lock(&self.shared.kept).folder.is_none() {
            let work = runtime.spawn(Arc::clone(&self.shared).unkept(id, command, files));
            return work.await.map_err(|e| Error::Offline(e.to_string()))?.map(Some);
        }
        let mut direct = files.is_empty() && online;
        {
            let mut kept = lock(&self.shared.kept);
            kept.put(id.clone(), command.clone(), &files)?;
            direct = direct && kept.may_go(&id, passed());
            if direct {
                kept.goes(&id, false);
            }
        }
        if direct {
            let work = runtime.spawn(Arc::clone(&self.shared).at_once(id, command));
            if let Some(reply) = work.await.map_err(|e| Error::Offline(e.to_string()))?? {
                return Ok(Some(reply));
            }
        }
        (self.shared.changed)();
        if online {
            runtime.spawn(Arc::clone(&self.shared).deliver());
        }
        Ok(None)
    }

    pub fn letters(&self) -> Vec<Letter> {
        let kept = lock(&self.shared.kept);
        let shown = |l: &&Letter| kept.going.get(&l.id).is_none_or(|shown| *shown);
        kept.letters.iter().filter(shown).cloned().collect()
    }

    /// What to tell the person about messages that could not be read from this device, once.
    pub fn lost(&self) -> Option<String> {
        lock(&self.shared.kept).lost.take()
    }

    /// Take a letter back before it is sent. It stays when this device cannot write that down.
    pub fn take_back(&self, id: &str) -> Result<Option<Letter>, Error> {
        let letter = lock(&self.shared.kept).remove(id)?;
        (self.shared.changed)();
        Ok(letter)
    }
}

impl Shared {
    async fn unkept(self: Arc<Self>, id: String, command: Command, files: Vec<Packed>) -> Result<Reply, Error> {
        let mut letter = Letter {
            id,
            command,
            files: Vec::new(),
            refused: None,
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

    async fn at_once(self: Arc<Self>, id: String, command: Command) -> Result<Option<Reply>, Error> {
        let asked = lock(&self.store).asks();
        let done = self.call_once(&command, Some(&id)).await;
        {
            let mut kept = lock(&self.kept);
            kept.going.remove(&id);
            if matches!(done, Err(Error::Unsure(_))) {
                kept.rest(&id, passed());
            }
            if matches!(done, Err(Error::Offline(_) | Error::Unsure(_))) {
                return Ok(None);
            }
            kept.sent(&id);
        }
        tokio::spawn(Arc::clone(&self).deliver());
        let reply = done?;
        if self.take(&command, &reply, asked) {
            (self.changed)();
        }
        Ok(Some(reply))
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
        if std::mem::replace(&mut lock(&self.kept).sending, true) {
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
                Err(_) => {
                    lock(&self.kept).sending = false;
                    self.wake.notify_one();
                    return false;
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

    async fn send(&self, mut letter: Letter) -> Result<(), Error> {
        for (at, name) in std::mem::take(&mut letter.files).iter().enumerate() {
            let place = lock(&self.kept).place(&letter.id, at);
            let bytes = || {
                let bytes = place.map_or_else(|| Err(ErrorKind::NotFound.into()), std::fs::read);
                bytes.map_err(|e| Error::Refused(format!("Not sent, since {name} cannot be read: {e}")))
            };
            let upload = self.file_up(&letter.id, at, name, bytes).await?;
            letter.enclose(upload);
        }
        if !lock(&self.kept).goes(&letter.id, true) {
            return Err(Error::Refused("It was taken back".into()));
        }
        let asked = lock(&self.store).asks();
        let reply = self.call_once(&letter.command, Some(&letter.id)).await;
        lock(&self.kept).going.remove(&letter.id);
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
        store.details.insert(thread.to_owned(), Detail { at: 0, ..seen });
        true
    }
}

#[cfg(test)]
mod tests {
    use shed_ui_core::call::StartThread;
    use shed_ui_core::{BoardCall, ThreadCall};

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
        let again: Vec<Letter> = disk::read(&dir.join(LETTERS));
        assert_eq!(again, kept.letters);
        assert_eq!((again[0].thread(), again[0].text()), (Some("t"), Some("Fix it")));
        let place = kept.place(&again[0].id, 0).unwrap();
        assert_eq!(std::fs::read(&place).unwrap(), b"one");
        let full = dir.join(format!("{LETTERS}.half"));
        std::fs::create_dir(&full).unwrap();
        assert!(kept.remove(&again[0].id).is_err() && place.exists());
        assert!(kept.put("2b".into(), send("No room"), &[]).is_err() && !dir.join("2b").exists());
        assert_eq!((&again, &disk::read(&dir.join(LETTERS))), (&kept.letters, &again));
        std::fs::remove_dir(full).unwrap();
        assert!(kept.remove(&again[0].id).unwrap().is_some() && !place.exists());
        assert_eq!(disk::read::<Vec<Letter>>(&dir.join(LETTERS)), Vec::<Letter>::new());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn without_a_folder_nothing_counts_as_kept() {
        let mut kept = Kept::default();
        kept.hold(&Detail::default());
        assert!(kept.put("1a".into(), send("x"), &[]).is_err());
        assert!(kept.letters.is_empty() && kept.seen("").is_none());
        let dir = std::env::temp_dir().join(format!("shed-ui-unusable-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("letters.json.next")).unwrap();
        std::fs::write(dir.join(LETTERS), "nonsense").unwrap();
        let kept = Kept::read(&dir);
        assert!(kept.folder.is_none() && kept.lost.is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_message_that_could_not_be_saved_leaves_nothing_that_is_sent_later() {
        let dir = std::env::temp_dir().join(format!("shed-ui-half-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(LETTERS).join("in the way")).unwrap();
        let mut kept = Kept {
            folder: Some(dir.clone()),
            ..Kept::default()
        };
        assert!(kept.put("1a".into(), send("x"), &[]).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir.join(LETTERS)).unwrap();
        let again = Kept::read(&dir);
        assert!(again.letters.is_empty() && again.lost.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failure_after_a_letter_was_taken_back_leaves_no_pause() {
        let dir = std::env::temp_dir().join(format!("shed-ui-back-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut kept = Kept::read(&dir);
        kept.put("1a".into(), send("x"), &[]).unwrap();
        kept.rest("1a", Duration::ZERO);
        assert!(kept.rests());
        assert!(kept.remove("1a").unwrap().is_some());
        kept.rest("1a", Duration::ZERO);
        assert!(!kept.rests() && kept.tried.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_letter_waits_for_its_pause_and_for_those_before_it_that_touch_the_same() {
        let letter = |id: &str, command: Command| Letter {
            id: id.into(),
            command,
            files: Vec::new(),
            refused: None,
        };
        let to = |thread: &str| -> Command {
            let (thread, text) = (thread.to_owned(), "x".to_owned());
            let (files, now) = (Vec::new(), false);
            ThreadCall::Send {
                thread,
                text,
                files,
                now,
            }
            .into()
        };
        let settle = ThreadCall::Settle {
            thread: "a".into(),
            settled: true,
        };
        let mut kept = Kept {
            letters: vec![
                letter("1", to("a")),
                letter("2", settle.into()),
                letter("3", to("b")),
                letter("4", ThreadCall::Start(StartThread::default()).into()),
                letter("5", BoardCall::List.into()),
                letter("6", to("c")),
            ],
            ..Kept::default()
        };
        let now = Duration::ZERO;
        let next = |kept: &Kept, at: Duration| kept.next(at).map(|l| l.id);
        assert_eq!(next(&kept, now).as_deref(), Some("1"));
        kept.rest("1", now);
        assert_eq!(next(&kept, now).as_deref(), Some("3"));
        kept.goes("3", true);
        assert_eq!(next(&kept, now).as_deref(), Some("4"));
        kept.sent("4");
        assert_eq!(next(&kept, now), None);
        assert_eq!(next(&kept, now + AGAIN).as_deref(), Some("1"));
        kept.rest("1", now);
        assert_eq!(next(&kept, now + AGAIN), None);
        assert_eq!(next(&kept, now + AGAIN * 2).as_deref(), Some("1"));
        for _ in 0..20 {
            kept.rest("1", now);
        }
        assert_eq!(next(&kept, now + LONGEST).as_deref(), Some("1"));
        kept.refuse("1", "no");
        assert_eq!(next(&kept, now).as_deref(), Some("2"));
        kept.sent("2");
        kept.sent("3");
        assert_eq!(next(&kept, now).as_deref(), Some("5"));
        kept.rest("5", now);
        assert_eq!(next(&kept, now), None);
    }
}
