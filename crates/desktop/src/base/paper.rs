use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{App, Global};

use super::disk::{Unclaimed, claim};
use super::here::fresh;
use super::prefs::{Prefs, folder};
pub use super::sheets::Kept;
use super::sheets::{Batch, DRAFTS, Found, Sheets, find, set_aside, step};
use super::stash::{Stashed, before};

/// What the key of a side chat begins with, before its thread.
pub const SIDE: &str = "aside/";
pub(crate) const SENT: &str = "sent/";
const PAUSE: Duration = Duration::from_secs(1);
const AGAIN: Duration = Duration::from_secs(5);
const DAMAGED: &str = "A saved draft could not be read. Its file is kept beside the others";
const SECOND: &str = "shed-ui is open twice. Texts you do not send are kept only in the first one.";
const LOST: &str = "Texts you do not send are lost when you quit";
const ASIDE: &str = "";

/// Every message that is still being written, on its way or put aside. Either all of it is kept on the disk, or it is only in memory, nothing on the disk changes, and [`Paper::unkept`] says why.
pub struct Paper {
    folder: PathBuf,
    now: Sheets,
    quiet: Sheets,
    disk: Sheets,
    stash: Vec<Stashed>,
    stash_disk: Option<Vec<Stashed>>,
    running: BTreeMap<String, u64>,
    doubts: Vec<Kept>,
    last: Arc<Mutex<u64>>,
    turn: u64,
    done: u64,
    waits: bool,
    closed: Option<String>,
    failed: Option<String>,
    damaged: bool,
    _lock: Option<File>,
}

impl Global for Paper {}

impl Paper {
    fn open(folder: PathBuf, before: impl FnOnce() -> Vec<Stashed>) -> Self {
        let (lock, closed) = match claim(&folder) {
            Ok(lock) => (Some(lock), None),
            Err(Unclaimed::Second) => (None, Some(SECOND.to_owned())),
            Err(Unclaimed::Shut(why)) => (None, Some(format!("{LOST}: the folder cannot be used ({why})."))),
        };
        let mut paper = Self {
            folder,
            now: Sheets::new(),
            quiet: Sheets::new(),
            disk: Sheets::new(),
            stash: Vec::new(),
            stash_disk: None,
            running: BTreeMap::new(),
            doubts: Vec::new(),
            last: Arc::default(),
            turn: 0,
            done: 0,
            waits: false,
            closed,
            failed: None,
            damaged: false,
            _lock: lock,
        };
        if paper.closed.is_none()
            && let Err(why) = paper.read(before)
        {
            paper.closed = Some(format!(
                "{LOST}: what was kept before cannot be read ({why}). It stays as it is."
            ));
        }
        paper
    }

    fn read(&mut self, before: impl FnOnce() -> Vec<Stashed>) -> std::io::Result<()> {
        let Found { stash, drafts, damaged } = find(&self.folder)?;
        self.now.clone_from(&drafts);
        self.disk = drafts;
        self.doubts = self.now.values().filter(|k| k.key.starts_with(SENT)).cloned().collect();
        for sent in &self.doubts {
            if self.now.get(&sent.to).is_some_and(|draft| sent.covers(draft)) {
                self.now.remove(&sent.to);
            }
        }
        self.stash_disk = stash?;
        self.stash = self.stash_disk.clone().unwrap_or_else(before);
        for file in &damaged {
            set_aside(&self.folder.join(DRAFTS), file)?;
        }
        self.damaged = !damaged.is_empty();
        Ok(())
    }

    /// Why nothing is kept, as long as that is so.
    pub fn unkept(&self) -> Option<&String> {
        self.closed.as_ref().or(self.failed.as_ref())
    }

    pub(crate) fn has_stash_file(&self) -> bool {
        self.stash_disk.is_some()
    }

    pub(crate) fn stash(&self) -> &[Stashed] {
        &self.stash
    }

    pub(crate) fn change_stash<T>(&mut self, change: impl FnOnce(&mut Vec<Stashed>) -> T) -> T {
        change(&mut self.stash)
    }

    fn open_stash(&self) -> Vec<Stashed> {
        self.stash.iter().filter(|one| !one.holds_key()).cloned().collect()
    }

    fn put(&mut self, kept: Kept, holds_key: bool) -> bool {
        self.quiet.remove(&kept.key);
        if holds_key || kept.is_empty() {
            let was = self.now.remove(&kept.key).is_some();
            if !kept.is_empty() {
                self.quiet.insert(kept.key.clone(), kept);
            }
            return was;
        }
        if self.now.get(&kept.key) == Some(&kept) {
            return false;
        }
        self.now.insert(kept.key.clone(), kept);
        true
    }

    fn owed(&self) -> BTreeSet<String> {
        if self.closed.is_some() {
            return BTreeSet::new();
        }
        let gone = self.disk.keys().filter(|key| !self.now.contains_key(*key));
        let new = self.now.iter().filter(|(key, kept)| self.disk.get(*key) != Some(kept));
        let new = new.map(|(key, _)| key);
        let all = gone.chain(new).chain(self.running.keys()).cloned();
        let aside = (self.stash_disk.as_ref() != Some(&self.open_stash())).then(|| ASIDE.to_owned());
        all.chain(aside).collect()
    }

    fn batch(&mut self) -> Option<Batch> {
        self.turn += 1;
        let mut owed = self.owed();
        if owed.is_empty() {
            return None;
        }
        self.running.extend(owed.iter().map(|key| (key.clone(), self.turn)));
        let stash = owed.remove(ASIDE).then(|| self.open_stash());
        let change = |key: String| {
            let kept = self.now.get(&key).cloned().unwrap_or_default();
            (key, kept)
        };
        Some(Batch {
            folder: self.folder.clone(),
            turn: self.turn,
            last: Arc::clone(&self.last),
            stash,
            steps: owed.into_iter().map(change).collect(),
        })
    }

    fn written(&mut self, batch: Batch, result: std::io::Result<()>) {
        if batch.turn <= self.done {
            return;
        }
        if let Err(why) = result {
            self.failed = Some(format!("{LOST}: the folder cannot be written ({why})."));
            return;
        }
        (self.done, self.failed) = (batch.turn, None);
        self.running.retain(|_, turn| *turn != batch.turn);
        self.stash_disk = batch.stash.or(self.stash_disk.take());
        step(&mut self.disk, batch.steps);
    }

    /// What to say about the drafts, once.
    pub fn tell(&mut self) -> Option<&'static str> {
        std::mem::take(&mut self.damaged).then_some(DAMAGED)
    }

    pub(crate) const fn has_news(&self) -> bool {
        self.damaged
    }

    pub(crate) fn doubts(&mut self) -> Vec<Kept> {
        std::mem::take(&mut self.doubts)
    }

    pub(crate) const fn has_doubts(&self) -> bool {
        !self.doubts.is_empty()
    }

    pub(crate) fn doubt_again(&mut self, kept: Kept) {
        self.doubts.push(kept);
    }

    pub fn get(&self, key: &str) -> Option<&Kept> {
        self.quiet.get(key).or_else(|| self.now.get(key))
    }

    pub fn all(&self) -> impl Iterator<Item = &Kept> {
        self.quiet.values().chain(self.now.values())
    }
}

/// The drafts, which are read when they are first needed.
pub fn paper(cx: &mut App) -> &mut Paper {
    if !cx.has_global::<Paper>() {
        let before = || before(&Prefs::load());
        cx.set_global(Paper::open(folder(), before));
        write_later(cx);
    }
    cx.global_mut::<Paper>()
}

/// Keep what is written now. It goes to the disk in a moment, unless it holds a key: then what was there of it goes.
pub fn put(kept: Kept, holds_key: bool, cx: &mut App) {
    let known = cx.try_global::<Paper>().map(|paper| paper.get(&kept.key));
    let same = known.is_some_and(|known| known.map_or(kept.is_empty(), |known| *known == kept));
    if !same && paper(cx).put(kept, holds_key) {
        write_later(cx);
    }
}

fn write_later(cx: &mut App) {
    if std::mem::replace(&mut paper(cx).waits, true) {
        return;
    }
    let pause = if paper(cx).failed.is_some() { AGAIN } else { PAUSE };
    cx.spawn(async move |cx| {
        cx.background_executor().timer(pause).await;
        let batch = cx.update(|cx| {
            let sheets = paper(cx);
            sheets.waits = false;
            sheets.batch()
        });
        let Some(batch) = batch else { return };
        let work = cx.background_executor().spawn(async move {
            let result = batch.write();
            (batch, result)
        });
        let (batch, result) = work.await;
        cx.update(|cx| {
            paper(cx).written(batch, result);
            if paper(cx).failed.is_some() {
                write_later(cx);
            }
        });
    })
    .detach();
}

/// Write everything down before going on, also what is being written right now.
pub fn flush(cx: &mut App) {
    if !cx.has_global::<Paper>() {
        return;
    }
    let sheets = paper(cx);
    if let Some(batch) = sheets.batch() {
        let result = batch.write();
        sheets.written(batch, result);
    }
    if sheets.failed.is_some() {
        write_later(cx);
    }
}

/// Note on the disk that a message leaves, before it does, under a name for its sending that no other one has.
pub fn leaves(to: &str, text: &str, files: Vec<(String, String)>, holds_key: bool, cx: &mut App) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let once = format!("{:x}-{:x}-{:x}", now.as_nanos(), std::process::id(), fresh());
    let kept = Kept {
        key: format!("{SENT}{once}"),
        text: text.to_owned(),
        files,
        lost: Vec::new(),
        to: to.to_owned(),
    };
    put(kept, holds_key, cx);
    flush(cx);
    once
}

/// The service has answered for this sending.
pub fn answered(once: &str, cx: &mut App) {
    let key = format!("{SENT}{once}");
    put(Kept { key, ..Kept::default() }, false, cx);
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::disk::{place, shut};
    use super::super::sheets::{STASH, read_all};
    use super::*;

    fn kept(key: &str, text: &str) -> Kept {
        Kept {
            key: key.into(),
            text: text.into(),
            ..Kept::default()
        }
    }

    fn open(dir: &Path) -> Paper {
        Paper::open(dir.to_owned(), Vec::new)
    }

    fn save(paper: &mut Paper) {
        if let Some(batch) = paper.batch() {
            let result = batch.write();
            paper.written(batch, result);
        }
    }

    fn there(dir: &Path, key: &str) -> Option<String> {
        read_all(&dir.join(DRAFTS)).unwrap().0.remove(key).map(|kept| kept.text)
    }

    fn aside(text: &str) -> Stashed {
        Stashed {
            text: text.into(),
            ..Stashed::default()
        }
    }

    fn everything(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let files = |dir: &Path| {
            std::fs::read_dir(dir)
                .unwrap()
                .flatten()
                .map(|f| f.path())
                .collect::<Vec<_>>()
        };
        let all = files(dir).into_iter().chain(files(&dir.join(DRAFTS)));
        all.filter(|p| p.is_file())
            .map(|p| (p.clone(), std::fs::read(&p).unwrap_or_default()))
            .collect()
    }

    fn change_all(paper: &mut Paper) {
        paper.put(kept("t1", ""), false);
        paper.put(kept("t2", "Newer"), false);
        paper.put(kept("sent/9", "On its way"), false);
        paper.change_stash(|stash| {
            stash.remove(0);
            stash.insert(0, aside("New aside"));
        });
        save(paper);
    }

    fn filled(name: &str) -> PathBuf {
        let dir = place(name);
        let mut paper = open(&dir);
        paper.put(kept("t1", "One"), false);
        paper.put(kept("t2", "Two"), false);
        paper.change_stash(|stash| stash.extend([aside("A"), aside("B")]));
        save(&mut paper);
        assert_eq!(paper.unkept(), None);
        dir
    }

    fn in_memory(paper: &Paper) {
        assert_eq!(
            (paper.get("t1"), paper.get("t2").map(|k| k.text.as_str())),
            (None, Some("Newer"))
        );
        assert_eq!(paper.stash()[0], aside("New aside"));
    }

    #[test]
    fn a_draft_outlives_the_app_and_goes_when_it_is_empty() {
        let dir = place("paper");
        let mut paper = open(&dir);
        let file = Kept {
            files: vec![("plan.png".into(), "x/plan.png".into())],
            ..kept("new/a B", "")
        };
        assert!(paper.put(kept("t1", "Half a thought"), false) && paper.put(file.clone(), false));
        assert!(!paper.put(file.clone(), false) && !paper.put(kept("t2", " "), false));
        save(&mut paper);
        drop(paper);
        let mut again = open(&dir);
        assert_eq!(again.get("t1"), Some(&kept("t1", "Half a thought")));
        assert_eq!(again.get("new/a B"), Some(&file));
        assert!(again.unkept().is_none() && again.batch().is_none());
        assert!(again.put(kept("t1", ""), false));
        save(&mut again);
        drop(again);
        assert_eq!(open(&dir).all().collect::<Vec<_>>(), [&file]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_last_write_counts_one_that_still_runs() {
        for begun in [false, true] {
            let dir = place("running");
            let mut paper = open(&dir);
            paper.put(kept("t1", "Send this"), false);
            let slow = paper.batch().unwrap();
            let early = begun.then(|| slow.write());
            paper.put(kept("t1", ""), false);
            assert!(!paper.owed().is_empty());
            save(&mut paper);
            let result = early.unwrap_or_else(|| slow.write());
            paper.written(slow, result);
            assert!(paper.owed().is_empty());
            assert_eq!(there(&dir, "t1"), None, "{begun}");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn while_the_folder_cannot_be_written_all_goes_on_in_memory_and_nothing_leaves_the_disk() {
        for part in ["", DRAFTS] {
            let dir = filled("failing");
            let (mut paper, was) = (open(&dir), everything(&dir));
            shut(&dir.join(part), true);
            change_all(&mut paper);
            assert!(
                paper.unkept().is_some_and(|why| why.contains("cannot be written")),
                "{part}"
            );
            in_memory(&paper);
            assert_eq!(everything(&dir), was, "{part}");
            save(&mut paper);
            assert_eq!(everything(&dir), was, "{part}");
            shut(&dir.join(part), false);
            save(&mut paper);
            assert_eq!(paper.unkept(), None);
            drop(paper);
            let again = open(&dir);
            in_memory(&again);
            assert_eq!(again.stash(), [aside("New aside"), aside("B")]);
            assert_eq!(again.get("sent/9"), Some(&kept("sent/9", "On its way")));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_stash_that_cannot_be_read_stays_as_it_is_and_so_does_all_else() {
        for damaged in [false, true] {
            let dir = filled("unreadable");
            let file = dir.join(STASH);
            if damaged {
                std::fs::write(&file, "{ half").unwrap();
            } else {
                std::fs::remove_file(&file).unwrap();
                std::fs::create_dir(&file).unwrap();
            }
            let (mut paper, was) = (open(&dir), everything(&dir));
            assert!(paper.unkept().is_some_and(|why| why.contains("cannot be read")));
            assert_eq!(paper.get("t1"), Some(&kept("t1", "One")));
            paper.change_stash(|stash| stash.push(aside("A")));
            change_all(&mut paper);
            in_memory(&paper);
            assert!(paper.unkept().is_some());
            assert_eq!((everything(&dir), file.is_dir()), (was, !damaged));
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn a_second_copy_and_one_without_the_lock_keep_all_in_memory() {
        let dir = filled("locked");
        let first = open(&dir);
        let was = everything(&dir);
        let mut second = open(&dir);
        assert_eq!(second.unkept().map(String::as_str), Some(SECOND));
        assert_eq!(
            (second.all().count(), second.stash().len(), second.has_doubts()),
            (0, 0, false)
        );
        second.change_stash(|stash| stash.push(aside("A")));
        change_all(&mut second);
        in_memory(&second);
        assert_eq!(everything(&dir), was);
        drop((first, second));
        std::fs::remove_file(dir.join(".first.lock")).unwrap();
        std::fs::create_dir(dir.join(".first.lock")).unwrap();
        let was = everything(&dir);
        let mut unlocked = open(&dir);
        assert!(unlocked.unkept().is_some_and(|why| why.contains("cannot be used")));
        unlocked.change_stash(|stash| stash.push(aside("A")));
        change_all(&mut unlocked);
        assert_eq!(everything(&dir), was);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_the_settings_held_moves_over_once_and_a_key_stays_in_memory() {
        let dir = place("before");
        let start = || Paper::open(dir.clone(), || vec![aside("Old")]);
        let mut paper = start();
        paper.change_stash(|stash| stash.push(aside(&format!("Use ghp_{}", "a1B2".repeat(9)))));
        save(&mut paper);
        assert_eq!(paper.stash().len(), 2);
        drop(paper);
        let mut again = start();
        assert_eq!(again.stash(), [aside("Old")]);
        again.change_stash(Vec::clear);
        save(&mut again);
        drop(again);
        assert_eq!(start().stash(), []);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_draft_with_a_key_leaves_the_disk_until_the_key_is_out() {
        let dir = place("key");
        let mut paper = open(&dir);
        paper.put(kept("t1", "Use this"), false);
        save(&mut paper);
        assert!(paper.put(kept("t1", "Use this key"), true));
        save(&mut paper);
        assert_eq!(there(&dir, "t1"), None);
        assert!(!paper.put(kept("t1", "Use this key!"), true));
        assert_eq!(paper.get("t1"), Some(&kept("t1", "Use this key!")));
        assert!(paper.owed().is_empty() && paper.all().count() == 1);
        assert!(paper.put(kept("t1", "Use this one"), false));
        save(&mut paper);
        assert_eq!(there(&dir, "t1").as_deref(), Some("Use this one"));
        assert_eq!(paper.all().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_message_on_its_way_is_doubted_after_a_restart_only() {
        let dir = place("sent");
        let mut paper = open(&dir);
        let sent = Kept {
            to: "t1".into(),
            ..kept("sent/7", "On its way")
        };
        paper.put(sent.clone(), false);
        assert!(!paper.has_doubts());
        save(&mut paper);
        drop(paper);
        let mut again = open(&dir);
        assert_eq!((again.doubts(), again.has_doubts()), (vec![sent.clone()], false));
        again.doubt_again(sent);
        assert!(again.has_doubts());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_draft_that_was_sent_when_the_app_was_killed_waits_for_the_answer_and_not_in_its_place() {
        let dir = place("killed");
        let mut paper = open(&dir);
        paper.put(kept("t1", "Send this "), false);
        paper.put(kept("t2", "Another"), false);
        let sent = |to: &str, text: &str| Kept {
            to: to.into(),
            ..kept(&format!("sent/{to}"), text)
        };
        paper.put(sent("t1", "Send this"), false);
        paper.put(sent("t2", "Sent before"), false);
        save(&mut paper);
        drop(paper);
        let mut again = open(&dir);
        assert_eq!((again.get("t1"), again.get("t2")), (None, Some(&kept("t2", "Another"))));
        assert_eq!(again.doubts().len(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_draft_like_the_sent_one_stays_with_its_file_that_still_uploads() {
        let dir = place("more");
        let mut paper = open(&dir);
        let draft = Kept {
            lost: vec![("plan.png".into(), "/tmp/plan.png".into())],
            ..kept("t1", "Send this")
        };
        let sent = Kept {
            to: "t1".into(),
            ..kept("sent/1", "Send this")
        };
        paper.put(draft.clone(), false);
        paper.put(sent, false);
        save(&mut paper);
        drop(paper);
        let mut again = open(&dir);
        assert_eq!((again.doubts().len(), again.get("t1")), (1, Some(&draft)));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
