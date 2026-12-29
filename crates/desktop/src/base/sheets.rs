use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use super::disk::prepare;
use super::stash::Stashed;

/// A message that is still being written or on its way, as the disk keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// What it is written in, or the name of its sending.
    pub key: String,
    pub text: String,
    /// The name of each file and what the service calls it.
    pub files: Vec<(String, String)>,
    /// The name and the path of each file that did not get there; no path: it was only in memory.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<(String, String)>,
    /// Where a message on its way belongs when it does not arrive.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub to: String,
}

impl Kept {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.files.is_empty() && self.lost.is_empty()
    }

    /// Whether nothing of this draft is missing from what was sent, also no file that still uploads.
    pub fn covers(&self, draft: &Self) -> bool {
        draft.lost.is_empty() && self.text.trim() == draft.text.trim() && self.files == draft.files
    }
}

pub type Sheets = BTreeMap<String, Kept>;

/// What is to change on the disk: the stash, drafts to write and drafts to remove, where nothing is left. A batch that is older than one that was written is left out.
pub struct Batch {
    pub folder: PathBuf,
    pub turn: u64,
    pub last: Arc<Mutex<u64>>,
    pub stash: Option<Vec<Stashed>>,
    pub steps: Sheets,
}

pub(crate) const DRAFTS: &str = "drafts";
pub(crate) const STASH: &str = "stash.json";
const GOING: &str = "going.json";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Going {
    stash: Option<Vec<Stashed>>,
    steps: Sheets,
}

fn name(key: &str) -> String {
    let plain = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-';
    let letters = key.bytes().map(|c| {
        if plain(c) {
            char::from(c).to_string()
        } else {
            format!("_{c:02x}")
        }
    });
    letters.collect::<String>() + ".json"
}

pub(crate) fn set_aside(folder: &Path, file: &str) -> std::io::Result<()> {
    let names = (1_u32..).map(|n| folder.join(format!("{file}.damaged-{n}")));
    let free = names.into_iter().find(|path| !path.exists());
    free.map_or(Ok(()), |path| std::fs::rename(folder.join(file), path))
}

fn known<T>(read: std::io::Result<T>) -> std::io::Result<Option<T>> {
    match read {
        Err(why) if why.kind() == ErrorKind::NotFound => Ok(None),
        read => read.map(Some),
    }
}

pub(crate) fn read_all(folder: &Path) -> std::io::Result<(Sheets, Vec<String>)> {
    let (mut all, mut damaged) = (Sheets::new(), Vec::new());
    for file in known(std::fs::read_dir(folder))?.into_iter().flatten() {
        let path = file?.path();
        let own = path.file_name().map_or_default(|n| n.to_string_lossy().into_owned());
        let json = path.extension().is_some_and(|kind| kind == "json");
        if !json || own.starts_with('.') {
            continue;
        }
        match serde_json::from_slice::<Kept>(&std::fs::read(&path)?) {
            Ok(kept) if !kept.is_empty() && name(&kept.key) == own => drop(all.insert(kept.key.clone(), kept)),
            Ok(kept) if !kept.is_empty() => {}
            _ => damaged.push(own),
        }
    }
    Ok((all, damaged))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> std::io::Result<Option<T>> {
    let bytes = known(std::fs::read(path))?;
    Ok(bytes.map(|bytes| serde_json::from_slice(&bytes)).transpose()?)
}

pub(crate) fn step(drafts: &mut Sheets, steps: Sheets) {
    for (key, kept) in steps {
        if kept.is_empty() {
            drafts.remove(&key);
        } else {
            drafts.insert(key, kept);
        }
    }
}

pub(crate) struct Found {
    pub stash: std::io::Result<Option<Vec<Stashed>>>,
    pub drafts: Sheets,
    pub damaged: Vec<String>,
}

pub(crate) fn find(folder: &Path) -> std::io::Result<Found> {
    let going = read_json::<Going>(&folder.join(GOING))?.unwrap_or_default();
    let (mut drafts, damaged) = read_all(&folder.join(DRAFTS))?;
    step(&mut drafts, going.steps);
    let stash = going
        .stash
        .map_or_else(|| read_json(&folder.join(STASH)), |all| Ok(Some(all)));
    Ok(Found { stash, drafts, damaged })
}

impl Batch {
    /// Prepare every new file, and only then change anything. A change of several files is whole in one file first, with what is left of the one before: what moves is always somewhere, whatever fails on the way. Until all is in place that file stays, and at a start it counts as done.
    pub fn write(&self) -> std::io::Result<()> {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if *last > self.turn {
            return Ok(());
        }
        let (drafts, going) = (self.folder.join(DRAFTS), self.folder.join(GOING));
        std::fs::create_dir_all(&drafts)?;
        let left = read_json::<Going>(&going)?;
        let alone = left.is_none() && self.steps.len() + usize::from(self.stash.is_some()) < 2;
        let mut all = left.unwrap_or_default();
        all.steps.extend(self.steps.clone());
        all.stash = self.stash.clone().or(all.stash);
        let mut files = Vec::new();
        if !alone {
            files.push(prepare(&self.folder, GOING, &serde_json::to_vec(&all)?)?);
        }
        if let Some(stash) = &all.stash {
            files.push(prepare(&self.folder, STASH, &serde_json::to_vec_pretty(stash)?)?);
        }
        for (key, kept) in all.steps.iter().filter(|(_, kept)| !kept.is_empty()) {
            files.push(prepare(&drafts, &name(key), &serde_json::to_vec(kept)?)?);
        }
        *last = self.turn;
        for file in files {
            file.place()?;
        }
        for (key, _) in all.steps.iter().filter(|(_, kept)| kept.is_empty()) {
            known(std::fs::remove_file(drafts.join(name(key))))?;
        }
        known(std::fs::remove_file(going)).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::super::disk::place;
    use super::*;

    fn kept(key: &str, text: &str) -> Kept {
        Kept {
            key: key.into(),
            text: text.into(),
            ..Kept::default()
        }
    }

    #[test]
    fn every_key_has_a_file_of_its_own_inside_the_folder() {
        let keys = ["new/a", "new_a", "new/A", "aside/a", "../a", "", "new/_a"];
        let names: std::collections::BTreeSet<String> = keys.map(name).into();
        assert_eq!(names.len(), keys.len());
        let safe = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_".contains(c);
        assert!(
            names.iter().all(|n| n.trim_end_matches(".json").chars().all(safe)),
            "{names:?}"
        );
    }

    #[test]
    fn a_file_that_did_not_get_there_is_reason_enough_to_keep_a_draft() {
        let lost = vec![("film.mov".to_owned(), "/films/film.mov".to_owned())];
        let one = Kept { lost, ..kept("t1", "") };
        assert!(!one.is_empty() && kept("t1", " ").is_empty());
        let text = serde_json::to_string(&one).unwrap();
        assert_eq!(serde_json::from_str::<Kept>(&text).unwrap(), one);
        assert_eq!(
            serde_json::from_str::<Kept>(r#"{"key":"t1","text":"a"}"#).unwrap(),
            kept("t1", "a")
        );
    }

    #[test]
    fn a_damaged_file_is_told_apart_and_can_be_put_aside() {
        let dir = place("damaged");
        std::fs::write(dir.join("t1.json"), serde_json::to_vec(&kept("t1", "Good")).unwrap()).unwrap();
        for (n, bad) in ["{ half", "[]", r#"{"key":"t2"}"#].into_iter().enumerate() {
            std::fs::write(dir.join("t2.json"), bad).unwrap();
            let (all, damaged) = read_all(&dir).unwrap();
            assert_eq!(
                (all.len(), all["t1"].text.as_str(), &damaged[..]),
                (1, "Good", &["t2.json".to_owned()][..])
            );
            set_aside(&dir, "t2.json").unwrap();
            let aside = dir.join(format!("t2.json.damaged-{}", n + 1));
            assert_eq!(std::fs::read_to_string(aside).unwrap(), bad);
        }
        assert_eq!(read_all(&dir).unwrap().1.len(), 0);
        assert_eq!(read_all(&dir.join("nowhere")).unwrap().0.len(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn batch(folder: &Path, turn: u64, stash: Option<Vec<Stashed>>, steps: &[(&str, &str)]) -> Batch {
        Batch {
            folder: folder.to_owned(),
            turn,
            last: Arc::default(),
            stash,
            steps: steps
                .iter()
                .map(|(key, text)| ((*key).to_owned(), kept(key, text)))
                .collect(),
        }
    }

    fn texts(folder: &Path) -> Vec<(String, String)> {
        let drafts = find(folder).unwrap().drafts;
        drafts.into_values().map(|kept| (kept.key, kept.text)).collect()
    }

    fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
        all.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
    }

    #[test]
    fn a_draft_that_moves_is_never_nowhere_whatever_cannot_be_written() {
        let dir = place("chosen");
        batch(&dir, 1, None, &[("new/", "First")]).write().unwrap();
        assert!(!dir.join(GOING).exists());
        let taken = dir.join(DRAFTS).join(name("new/b"));
        std::fs::create_dir_all(taken.join("in the way")).unwrap();
        let moved = batch(&dir, 2, None, &[("new/", "Second"), ("new/b", "First")]);
        assert!(moved.write().is_err());
        std::fs::rename(&taken, dir.join("away")).unwrap();
        assert_eq!(texts(&dir), pairs(&[("new/", "Second"), ("new/b", "First")]));
        std::fs::rename(dir.join("away"), &taken).unwrap();
        assert!(batch(&dir, 3, None, &[("new/", "")]).write().is_err());
        assert!(batch(&dir, 4, None, &[("t1", "Third")]).write().is_err());
        std::fs::remove_dir_all(&taken).unwrap();
        let all = [("new/b", "First"), ("t1", "Third")];
        assert_eq!(texts(&dir), pairs(&all));
        batch(&dir, 5, None, &[("t1", "Third")]).write().unwrap();
        assert!(!dir.join(GOING).exists());
        assert_eq!(texts(&dir), pairs(&all));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_moves_from_the_stash_to_a_draft_is_never_in_none_of_them() {
        let dir = place("moves");
        let one = Stashed {
            text: "Move me".into(),
            ..Stashed::default()
        };
        batch(&dir, 1, Some(vec![one]), &[]).write().unwrap();
        let taken = dir.join(DRAFTS).join("t1.json");
        std::fs::create_dir_all(taken.join("in the way")).unwrap();
        let moved = batch(&dir, 2, Some(Vec::new()), &[("t1", "Move me")]);
        assert!(moved.write().is_err());
        std::fs::remove_dir_all(taken).unwrap();
        let is_moved = || {
            let found = find(&dir).unwrap();
            (found.stash.unwrap(), found.drafts["t1"].text.clone())
        };
        assert_eq!(is_moved(), (Some(Vec::new()), "Move me".to_owned()));
        moved.write().unwrap();
        assert!(!dir.join(GOING).exists());
        assert_eq!(is_moved(), (Some(Vec::new()), "Move me".to_owned()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
