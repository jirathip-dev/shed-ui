use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Deserializer, Value};

use crate::Error;
use crate::letter::Letter;
use crate::outbox::new_id;

/// The list of letters that wait.
pub const LETTERS: &str = "letters.json";
const HALF: &str = ".half";
const NEXT: &str = "letters.json.next";
const ASIDE: &str = "letters-";
const REMOVED: &str = "board";
const BEGINS: &[u8] = b"{\"id\":";
const UNFINISHED: &str =
    "The list of messages that waited on this device was not finished. What could be read of it is back";
const UNUSABLE: &str = "The messages that wait on this device cannot be read, and new ones are not kept";

/// What a file holds, or nothing.
pub fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    let bytes = std::fs::read(path).unwrap_or_default();
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn entries(bytes: &[u8]) -> (Vec<Letter>, bool) {
    let (mut found, mut whole) = (Vec::new(), true);
    let mut rest = bytes.trim_ascii().strip_prefix(b"[").unwrap_or_default();
    while rest.trim_ascii_start() != b"]" {
        let mut all = Deserializer::from_slice(rest).into_iter::<Value>();
        if let Some(Ok(value)) = all.next() {
            let left = rest.get(all.byte_offset()..).unwrap_or_default().trim_ascii_start();
            rest = left.strip_prefix(b",").unwrap_or(left);
            if value.pointer("/command/area").is_some_and(|area| area == REMOVED) {
                continue;
            }
            let letter = serde_json::from_value(value);
            whole &= letter.is_ok();
            found.extend(letter.ok());
        } else {
            whole = false;
            let later = rest.get(1..).unwrap_or_default();
            let Some(at) = later.windows(BEGINS.len()).position(|w| w == BEGINS) else {
                break;
            };
            rest = later.get(at..).unwrap_or_default();
        }
    }
    (found, whole)
}

/// Put a file in the place of the one before. After an error a later start finds nothing new, and nothing less.
pub fn write(folder: &Path, name: &str, value: &impl Serialize) -> Result<(), Error> {
    let (half, whole) = (folder.join(format!("{name}{HALF}")), folder.join(name));
    let refused = |e: std::io::Error| Error::Unsure(format!("This device cannot keep it: {e}"));
    let bytes = serde_json::to_vec(value)
        .map_err(std::io::Error::other)
        .map_err(refused)?;
    if half.is_file() && !whole.exists() {
        std::fs::rename(&half, &whole).map_err(refused)?;
    }
    let Err(why) = std::fs::write(&half, &bytes).and_then(|()| std::fs::rename(&half, &whole)) else {
        return Ok(());
    };
    std::fs::remove_file(&half).ok();
    let counts = !whole.exists() && std::fs::read(&half).is_ok_and(|left| left == bytes);
    if counts { Ok(()) } else { Err(refused(why)) }
}

fn replace(folder: &Path, letters: &[Letter], aside: Option<&str>) -> std::io::Result<()> {
    let (list, next) = (folder.join(LETTERS), folder.join(NEXT));
    std::fs::write(&next, serde_json::to_vec(letters)?)?;
    if let Some(aside) = aside {
        std::fs::rename(&list, folder.join(aside))?;
    }
    std::fs::rename(next, list)
}

fn left_over(folder: &Path) -> Option<(PathBuf, Vec<Letter>, bool)> {
    let there = std::fs::read_dir(folder).ok()?.flatten();
    let names = there.map(|e| e.file_name().to_string_lossy().into_owned());
    let last = names.filter(|n| n.starts_with(ASIDE)).max();
    let tries = [NEXT.to_owned(), format!("{LETTERS}{HALF}")].into_iter().chain(last);
    let read = |name: String| {
        let path = folder.join(name);
        let (letters, whole) = entries(&std::fs::read(&path).ok()?);
        Some((path, letters, whole))
    };
    let mut all: Vec<_> = tries.filter_map(read).collect();
    let most = |(_, (_, letters, whole)): &(usize, &(PathBuf, Vec<Letter>, bool))| (*whole, letters.len());
    let best = all.iter().enumerate().max_by_key(most).map(|(at, _)| at);
    best.map(|at| all.swap_remove(at))
}

fn finish(folder: &Path, (path, letters, whole): &(PathBuf, Vec<Letter>, bool)) -> std::io::Result<()> {
    if *whole {
        return std::fs::rename(path, folder.join(LETTERS));
    }
    let aside = path.file_name().is_some_and(|n| n.to_string_lossy().starts_with(ASIDE));
    if !aside {
        std::fs::rename(path, folder.join(format!("{ASIDE}{}.json", new_id())))?;
    }
    replace(folder, letters, None)
}

/// The letters that wait in a folder, what to tell the person about them, and whether new ones can be kept there.
pub fn open(folder: &Path) -> (Vec<Letter>, Option<String>, bool) {
    let (done, letters, told) = match std::fs::read(folder.join(LETTERS)) {
        Err(e) if e.kind() == ErrorKind::NotFound => match left_over(folder) {
            Some(left) => (finish(folder, &left), left.1, UNFINISHED.to_owned()),
            None => return (Vec::new(), None, true),
        },
        read => {
            let (letters, whole) = read.map_or_default(|bytes| entries(&bytes));
            if whole {
                return (letters, None, true);
            }
            let aside = format!("{ASIDE}{}.json", new_id());
            let done = replace(folder, &letters, Some(&aside));
            let told = format!("Some messages that waited on this device could not be read. They are kept in {aside}");
            (done, letters, told)
        }
    };
    match done {
        Ok(()) => (letters, Some(told), true),
        Err(e) => (Vec::new(), Some(format!("{UNUSABLE}: {e}")), false),
    }
}

#[cfg(test)]
mod tests {
    use shed_ui_core::{Command, ThreadCall};

    use super::*;

    struct Look {
        letters: Vec<Letter>,
        lost: Option<String>,
        usable: bool,
    }

    fn look(folder: &Path) -> Look {
        let (letters, lost, usable) = open(folder);
        Look { letters, lost, usable }
    }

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
    fn a_list_that_is_damaged_gives_what_can_be_read_and_stays_beside() {
        let letter = |id: &str| Letter {
            id: id.into(),
            command: send(id),
            files: Vec::new(),
            refused: None,
            begun: false,
        };
        let all = serde_json::to_string(&[letter("1"), letter("2"), letter("3")]).unwrap();
        let ids = |text: &str| {
            let (found, whole) = entries(text.as_bytes());
            (found.into_iter().map(|l| l.id).collect::<Vec<_>>().concat(), whole)
        };
        assert_eq!((ids(&all), ids("[]")), (("123".into(), true), (String::new(), true)));
        assert_eq!(ids(&all.replacen("\"id\":\"2\"", "\"id\":2", 1)), ("13".into(), false));
        assert_eq!(ids(all.split_at(all.len() - 5).0), ("12".into(), false));
        assert_eq!(ids(&all.replacen("\"2\"", "\u{1}", 1)), ("13".into(), false));
        assert_eq!(
            (ids(""), ids("nonsense")),
            ((String::new(), false), (String::new(), false))
        );
        let dir = std::env::temp_dir().join(format!("shed-ui-damaged-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(look(&dir).lost.is_none());
        let damaged = all.replacen("\"id\":\"2\"", "\"id\":2", 1);
        std::fs::write(dir.join(LETTERS), &damaged).unwrap();
        let kept = look(&dir);
        let told = kept.lost.unwrap();
        let aside = told.rsplit(' ').next().unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(aside)).unwrap(), damaged);
        assert_eq!(kept.letters.len(), 2);
        let again = look(&dir);
        assert!(again.lost.is_none() && again.letters == kept.letters);
        std::fs::remove_file(dir.join(LETTERS)).unwrap();
        std::fs::create_dir(dir.join(LETTERS)).unwrap();
        assert!(look(&dir).lost.unwrap().contains("They are kept in"));
        assert!(look(&dir).lost.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_tap_on_a_card_that_an_older_app_kept_is_dropped_without_a_word() {
        let dir = std::env::temp_dir().join(format!("shed-ui-cards-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let letter = |id: &str| Letter {
            id: id.into(),
            command: send(id),
            files: Vec::new(),
            refused: None,
            begun: false,
        };
        let both = serde_json::to_string(&[letter("1"), letter("2")]).unwrap();
        let tap = r#"{"id":"3","command":{"area":"board","do":"poke","board":"b","at":0,"name":"Visa","poke":{"tick":true}},
            "files":[],"refused":null,"begun":false}"#;
        let list = both.replacen("},{\"id\"", &format!("}},{tap},{{\"id\""), 1);
        assert!(list.contains("Visa"));
        std::fs::write(dir.join(LETTERS), list).unwrap();
        let kept = look(&dir);
        assert_eq!((kept.letters, kept.lost), (vec![letter("1"), letter("2")], None));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_list_is_never_away_while_a_damaged_one_is_put_aside() {
        let dir = std::env::temp_dir().join(format!("shed-ui-aside-{}", std::process::id()));
        let at = |name: &str| dir.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let letter = |id: &str| Letter {
            id: id.into(),
            command: send(id),
            files: Vec::new(),
            refused: None,
            begun: false,
        };
        let whole = serde_json::to_string(&[letter("1"), letter("2")]).unwrap();
        let damaged = whole.replacen("\"id\":\"2\"", "\"id\":2", 1);
        std::fs::write(at(LETTERS), &damaged).unwrap();
        std::fs::create_dir(at(NEXT)).unwrap();
        let kept = look(&dir);
        assert!(kept.lost.is_some() && !kept.usable);
        assert_eq!(std::fs::read_to_string(at(LETTERS)).unwrap(), damaged);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir(at(NEXT)).unwrap();
        for (left, count) in [(NEXT, 2), ("letters.json.half", 2), ("letters-1.json", 1)] {
            std::fs::remove_file(at(LETTERS)).ok();
            let text = if count == 2 { &whole } else { &damaged };
            std::fs::write(at(left), text).unwrap();
            let kept = look(&dir);
            assert_eq!(kept.lost.as_deref(), Some(UNFINISHED), "{left}");
            assert_eq!(kept.letters.len(), count, "{left}");
            let again = look(&dir);
            assert!(again.lost.is_none() && again.letters == kept.letters, "{left}");
            std::fs::remove_file(at(left)).ok();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_half_written_file_does_not_win_over_the_one_that_was_put_aside() {
        let dir = std::env::temp_dir().join(format!("shed-ui-most-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let letter = |id: &str| Letter {
            id: id.into(),
            command: send(id),
            files: Vec::new(),
            refused: None,
            begun: false,
        };
        let all = serde_json::to_string(&[letter("1"), letter("2")]).unwrap();
        std::fs::write(dir.join("letters-1.json"), format!("{all}?")).unwrap();
        std::fs::write(dir.join(NEXT), all.split_at(all.len() - 9).0).unwrap();
        let found = look(&dir);
        assert_eq!((found.letters.len(), found.lost.as_deref()), (2, Some(UNFINISHED)));
        assert!(look(&dir).lost.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_good_file_that_was_left_over_is_put_in_place_and_not_written_again() {
        use std::os::unix::fs::MetadataExt as _;
        let dir = std::env::temp_dir().join(format!("shed-ui-place-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(NEXT), "[]").unwrap();
        let was = dir.join(NEXT).metadata().unwrap().ino();
        assert!(look(&dir).lost.is_some());
        assert_eq!(dir.join(LETTERS).metadata().unwrap().ino(), was);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_that_counts_without_its_name_is_never_written_over() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("shed-ui-stuck-{}", std::process::id()));
        let may = |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let half = dir.join(format!("{LETTERS}{HALF}"));
        let letter = |id: &str| Letter {
            id: id.into(),
            command: send("x"),
            files: Vec::new(),
            refused: None,
            begun: false,
        };
        let (one, two) = (letter("1"), letter("2"));
        std::fs::write(&half, serde_json::to_vec(&[&one]).unwrap()).unwrap();
        let was = std::fs::read(&half).unwrap();
        may(0o555);
        assert!(write(&dir, LETTERS, &[&one, &two]).is_err());
        assert_eq!(std::fs::read(&half).unwrap(), was);
        may(0o755);
        write(&dir, LETTERS, &[&one, &two]).unwrap();
        assert_eq!(look(&dir).letters, [one, two]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
