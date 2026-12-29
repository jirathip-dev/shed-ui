use std::fs::{Metadata, ReadDir};
use std::io::Result;
use std::path::{Path, PathBuf};

#[cfg(test)]
thread_local! {
    static TOUCHED: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(super) fn touched() -> Vec<PathBuf> {
    TOUCHED.take()
}

#[cfg(test)]
fn note(at: &Path) {
    TOUCHED.with_borrow_mut(|all| all.push(at.to_owned()));
}

#[cfg(not(test))]
const fn note(_: &Path) {}

pub(super) fn list(at: &Path) -> Result<ReadDir> {
    note(at);
    std::fs::read_dir(at)
}

pub(super) fn about(at: &Path) -> Result<Metadata> {
    note(at);
    std::fs::symlink_metadata(at)
}

pub(super) fn real(at: &Path) -> Result<PathBuf> {
    note(at);
    at.canonicalize()
}

pub(super) fn target(at: &Path) -> Result<PathBuf> {
    note(at);
    std::fs::read_link(at)
}

pub(super) fn read(at: &Path) -> Result<String> {
    note(at);
    std::fs::read_to_string(at)
}

pub(super) fn is_file(at: &Path) -> bool {
    note(at);
    at.is_file()
}

pub(super) fn is_folder(at: &Path) -> bool {
    note(at);
    at.is_dir()
}
