use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use shed_ui_core::Command;
use shed_ui_core::model::Detail;

use crate::Error;
use crate::disk::{self, LETTERS};
use crate::letter::{Letter, Packed};

pub(crate) const UNKEPT: &str =
    "This was not sent. This device cannot keep a message until your computer can be reached";
const ON_ITS_WAY: &str = "It is already on its way";
const THREADS: usize = 12;
pub(crate) const AGAIN: Duration = Duration::from_secs(5);
const LONGEST: Duration = Duration::from_mins(5);

#[derive(Default)]
pub(crate) struct Tried {
    pub(crate) up: BTreeMap<usize, String>,
    pause: Duration,
    next: Option<Duration>,
}

#[derive(Clone, Copy)]
pub(crate) struct Going {
    pub(crate) shown: bool,
    before: bool,
}

#[derive(Default)]
pub(crate) struct Kept {
    pub(crate) folder: Option<PathBuf>,
    pub(crate) letters: Vec<Letter>,
    pub(crate) gone: Vec<String>,
    pub(crate) details: Vec<Detail>,
    pub(crate) sending: bool,
    pub(crate) pausing: bool,
    pub(crate) tried: BTreeMap<String, Tried>,
    pub(crate) going: BTreeMap<String, Going>,
    pub(crate) loose: bool,
    pub(crate) lost: Option<String>,
    #[cfg(test)]
    pub(crate) gap: Option<Box<dyn FnOnce() + Send>>,
}

impl Kept {
    pub(crate) fn read(folder: &Path) -> Self {
        let (letters, lost, usable) = disk::open(folder);
        Self {
            folder: usable.then(|| folder.to_owned()),
            letters,
            lost,
            ..Self::default()
        }
    }

    pub(crate) fn save(&mut self, letters: Vec<Letter>) -> Result<(), Error> {
        if let Some(folder) = &self.folder {
            disk::write(folder, LETTERS, &letters)?;
            for id in self.gone.drain(..) {
                std::fs::remove_dir_all(folder.join(id)).ok();
            }
        }
        self.letters = letters;
        Ok(())
    }

    pub(crate) fn place(&self, letter: &str, at: usize) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join(letter).join(at.to_string()))
    }

    pub(crate) fn put(&mut self, id: String, command: Command, files: &[Packed]) -> Result<(), Error> {
        if self.letters.iter().any(|l| l.id == id) {
            return Ok(());
        }
        let letter = Letter {
            id,
            command,
            files: files.iter().map(|f| f.name.clone()).collect(),
            refused: None,
            begun: false,
        };
        let Some(folder) = &self.folder else {
            if self.loose && files.is_empty() {
                self.letters.push(letter);
                return Ok(());
            }
            return Err(Error::Unsure(UNKEPT.into()));
        };
        let own = folder.join(&letter.id);
        let kept = std::fs::create_dir_all(&own).and_then(|()| {
            let mut all = files.iter().enumerate();
            all.try_for_each(|(at, file)| file.contents.save(&own.join(at.to_string())))
        });
        let kept = kept.map_err(|e| Error::Unsure(format!("This device cannot keep it: {e}")));
        let all = self.letters.iter().cloned().chain([letter]).collect();
        let done = kept.and_then(|()| self.save(all));
        if done.is_err() {
            std::fs::remove_dir_all(own).ok();
        }
        done
    }

    pub(crate) fn remove(&mut self, id: &str) -> Result<Option<Letter>, Error> {
        if self.letters.iter().any(|l| l.id == id && !l.can_come_back()) {
            return Err(Error::Refused(ON_ITS_WAY.into()));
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

    pub(crate) fn may_go(&self, id: &str, now: Duration) -> bool {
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

    pub(crate) fn next(&self, now: Duration) -> Option<Letter> {
        self.letters.iter().find(|l| self.may_go(&l.id, now)).cloned()
    }

    pub(crate) fn rest(&mut self, id: &str, now: Duration) {
        if self.letters.iter().all(|l| l.id != id) {
            self.tried.remove(id);
            return;
        }
        let tried = self.tried.entry(id.to_owned()).or_default();
        tried.pause = (tried.pause * 2).clamp(AGAIN, LONGEST);
        tried.next = Some(now + tried.pause);
    }

    pub(crate) fn rests(&self) -> bool {
        self.tried.values().any(|t| t.next.is_some())
    }

    pub(crate) fn goes(&mut self, id: &str, shown: bool) -> Result<bool, Error> {
        let mut letters = self.letters.clone();
        let Some(letter) = letters.iter_mut().find(|l| l.id == id) else {
            return Ok(false);
        };
        let before = std::mem::replace(&mut letter.begun, true);
        if !before {
            self.save(letters)?;
        }
        self.going.insert(id.to_owned(), Going { shown, before });
        Ok(true)
    }

    pub(crate) fn show(&mut self, id: &str) {
        self.going.entry(id.to_owned()).and_modify(|g| g.shown = true);
    }

    pub(crate) fn comes_back(&mut self, id: &str, never_left: bool) {
        let before = self.going.remove(id).is_some_and(|g| g.before);
        let own = self.letters.iter_mut().find(|l| l.id == id);
        if let Some(letter) = own.filter(|_| never_left && !before) {
            letter.begun = false;
            self.save(self.letters.clone()).ok();
        }
    }

    pub(crate) fn sent(&mut self, id: &str) {
        self.letters.retain(|l| l.id != id);
        self.tried.remove(id);
        self.gone.push(id.to_owned());
        self.save(self.letters.clone()).ok();
    }

    pub(crate) fn refuse(&mut self, id: &str, why: &str) {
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

#[cfg(test)]
mod tests {
    use shed_ui_core::call::StartThread;
    use shed_ui_core::{DeviceCall, ThreadCall};

    use super::*;
    use crate::Contents;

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
            contents: b"one".to_vec().into(),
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
        let video = Packed {
            name: "a.mov".into(),
            contents: Contents::At(place.clone()),
        };
        kept.put("3c".into(), send("And this"), &[video]).unwrap();
        assert_eq!(std::fs::read(kept.place("3c", 0).unwrap()).unwrap(), b"one");
        assert!(kept.remove("3c").unwrap().is_some());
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
            begun: false,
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
                letter("5", DeviceCall::List.into()),
                letter("6", to("c")),
            ],
            ..Kept::default()
        };
        let now = Duration::ZERO;
        let next = |kept: &Kept, at: Duration| kept.next(at).map(|l| l.id);
        assert_eq!(next(&kept, now).as_deref(), Some("1"));
        kept.rest("1", now);
        assert_eq!(next(&kept, now).as_deref(), Some("3"));
        kept.goes("3", true).unwrap();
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

    #[test]
    fn a_letter_that_may_have_left_is_not_given_back_also_after_a_restart() {
        let dir = std::env::temp_dir().join(format!("shed-ui-begun-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut kept = Kept::read(&dir);
        for id in ["1", "2", "3"] {
            kept.put(id.into(), send(id), &[]).unwrap();
            assert!(kept.goes(id, true).unwrap() && kept.remove(id).is_err());
        }
        kept.comes_back("1", true);
        kept.comes_back("2", false);
        assert!(kept.goes("2", true).unwrap());
        kept.comes_back("2", true);
        for mut kept in [Kept::read(&dir), kept] {
            let back = ["1", "2", "3"].map(|id| kept.remove(id).map(|l| l.is_some()));
            let way = Err(Error::Refused(ON_ITS_WAY.into()));
            assert_eq!(back, [Ok(true), way.clone(), way]);
            kept.refuse("2", "no");
            assert_eq!(kept.remove("2").map(|l| l.is_some()), Ok(true));
            kept.put("1".into(), send("1"), &[]).unwrap();
            kept.put("2".into(), send("2"), &[]).unwrap();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_letter_goes_only_when_it_is_saved_that_it_began() {
        let dir = std::env::temp_dir().join(format!("shed-ui-unsaved-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut kept = Kept::read(&dir);
        kept.put("1".into(), send("x"), &[]).unwrap();
        let full = dir.join(format!("{LETTERS}.half"));
        std::fs::create_dir(&full).unwrap();
        assert!(kept.goes("1", true).is_err());
        assert!(kept.going.is_empty() && !kept.letters[0].begun);
        std::fs::remove_dir(full).unwrap();
        assert!(kept.goes("1", true).unwrap() && Kept::read(&dir).letters[0].begun);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_letter_of_an_older_app_counts_as_begun() {
        let dir = std::env::temp_dir().join(format!("shed-ui-older-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut kept = Kept::read(&dir);
        kept.put("1".into(), send("x"), &[]).unwrap();
        let list = std::fs::read_to_string(dir.join(LETTERS)).unwrap();
        let older = list.replace(",\"begun\":false", "");
        assert_ne!(list, older);
        assert!(Kept::read(&dir).remove("1").is_ok());
        std::fs::write(dir.join(LETTERS), older).unwrap();
        let mut kept = Kept::read(&dir);
        assert!(kept.goes("1", true).unwrap());
        kept.comes_back("1", true);
        assert_eq!(kept.remove("1"), Err(Error::Refused(ON_ITS_WAY.into())));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_loose_session_keeps_letters_in_memory_only() {
        let mut kept = Kept {
            loose: true,
            ..Kept::default()
        };
        kept.put("1".into(), send("x"), &[]).unwrap();
        let file = Packed {
            name: "a".into(),
            contents: Vec::new().into(),
        };
        assert!(kept.put("2".into(), send("y"), &[file]).is_err());
        assert!(kept.goes("1", false).unwrap() && kept.remove("1").is_err());
        kept.comes_back("1", true);
        assert!(kept.remove("1").unwrap().is_some() && kept.letters.is_empty());
    }
}
