use std::sync::{Mutex, MutexGuard, PoisonError};

/// The folders whose worktrees are being restored or removed right now.
#[derive(Default)]
pub struct Moving(Mutex<Vec<String>>);

/// Keeps a folder among them until it is dropped.
pub struct Moves<'a>(&'a Moving, String);

impl Moving {
    fn all(&self) -> MutexGuard<'_, Vec<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn begin(&self, cwd: &str) -> Moves<'_> {
        self.all().push(cwd.to_owned());
        Moves(self, cwd.to_owned())
    }

    pub fn has(&self, cwd: &str) -> bool {
        self.all().iter().any(|c| c == cwd)
    }
}

impl Drop for Moves<'_> {
    fn drop(&mut self) {
        let mut all = self.0.all();
        if let Some(at) = all.iter().position(|c| *c == self.1) {
            all.swap_remove(at);
        }
    }
}
