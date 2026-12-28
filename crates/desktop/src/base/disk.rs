use std::fs::{File, TryLockError};
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A new file beside the old one, flushed and ready to take its place. Nothing has changed until then.
pub struct Ready {
    half: PathBuf,
    to: PathBuf,
}

impl Ready {
    pub fn place(self) -> std::io::Result<()> {
        std::fs::rename(&self.half, &self.to)
    }
}

impl Drop for Ready {
    fn drop(&mut self) {
        std::fs::remove_file(&self.half).ok();
    }
}

/// Prepare a file that only its owner may read.
pub fn prepare(folder: &Path, name: &str, bytes: &[u8]) -> std::io::Result<Ready> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let ready = Ready {
        half: folder.join(format!(".{name}.{}-{next}.new", std::process::id())),
        to: folder.join(name),
    };
    let mut own = std::fs::OpenOptions::new();
    let own = own.write(true).create_new(true).mode(0o600);
    let mut file = own.open(&ready.half)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(ready)
}

pub(crate) fn write_whole(folder: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    prepare(folder, name, bytes)?.place()
}

/// Whose texts the disk keeps: those of the copy of the app that took the lock, until it ends. Else the answer says why not.
pub fn claim(folder: &Path) -> Result<File, Unclaimed> {
    let mut own = std::fs::OpenOptions::new();
    let own = own.write(true).create(true).truncate(false).mode(0o600);
    let lock = std::fs::create_dir_all(folder).and_then(|()| own.open(folder.join(".first.lock")));
    let lock = lock.map_err(|e| Unclaimed::Shut(e.to_string()))?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(TryLockError::WouldBlock) => Err(Unclaimed::Second),
        Err(TryLockError::Error(e)) => Err(Unclaimed::Shut(e.to_string())),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Unclaimed {
    Second,
    Shut(String),
}

#[cfg(test)]
pub fn place(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("shed-ui-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
pub fn shut(folder: &Path, shut: bool) {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = if shut { 0o500 } else { 0o700 };
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    #[test]
    fn a_file_is_never_seen_half_written_and_a_failed_write_leaves_the_old_one() {
        let dir = place("disk");
        std::fs::write(dir.join("a.json"), "open to all").unwrap();
        write_whole(&dir, "a.json", b"one").unwrap();
        let mode = std::fs::metadata(dir.join("a.json")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let old = std::fs::File::open(dir.join("a.json")).unwrap();
        write_whole(&dir, "a.json", b"two").unwrap();
        assert_eq!(std::io::read_to_string(old).unwrap(), "one");
        shut(&dir, true);
        assert!(write_whole(&dir, "a.json", b"three").is_err());
        shut(&dir, false);
        drop(prepare(&dir, "a.json", b"four").unwrap());
        assert_eq!(std::fs::read(dir.join("a.json")).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_the_copy_that_took_the_lock_is_the_first_until_it_ends() {
        let dir = place("first");
        let first = claim(&dir).unwrap();
        assert_eq!(claim(&dir).unwrap_err(), Unclaimed::Second);
        drop(first);
        drop(claim(&dir).unwrap());
        std::fs::remove_file(dir.join(".first.lock")).unwrap();
        shut(&dir, true);
        assert!(matches!(claim(&dir), Err(Unclaimed::Shut(_))));
        shut(&dir, false);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
