mod journal;
mod read;
mod tasks;

pub use journal::{Entry, Journal, Level};
pub use read::Reading;
pub use tasks::{Task, end, tasks};

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use shed_ui_core::{Event, Strain};

use crate::hub::Hub;
use crate::now;

const SAMPLES: usize = 240;

/// How the computer did lately, and what the service wrote about itself.
pub struct Health {
    pub journal: Journal,
    past: Mutex<VecDeque<(u64, Reading)>>,
}

impl Health {
    pub fn new(data: &Path) -> Self {
        Self {
            journal: Journal::new(data),
            past: Mutex::default(),
        }
    }

    /// The latest readings, the oldest first.
    pub fn past(&self) -> MutexGuard<'_, VecDeque<(u64, Reading)>> {
        self.past.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn strains(&self) -> Vec<Strain> {
        self.past().back().map_or_default(|(_, r)| r.strains())
    }
}

impl Hub {
    /// Look at the computer, and tell every device when what it runs short of changed.
    pub fn feel(&self, reading: Reading) {
        let before = self.health.strains();
        let strains = reading.strains();
        let mut past = self.health.past();
        if past.len() == SAMPLES {
            past.pop_front();
        }
        past.push_back((now(), reading));
        drop(past);
        let is_in = |all: &[Strain], one: &Strain| all.iter().any(|s| s.id == one.id);
        for new in strains.iter().filter(|s| !is_in(&before, s)) {
            self.health
                .journal
                .write(Level::Bad, &format!("{}: {}", new.text, new.about));
        }
        for gone in before.iter().filter(|s| !is_in(&strains, s)) {
            self.health
                .journal
                .write(Level::Note, &format!("No longer: {}", gone.text));
        }
        if before != strains {
            self.emit(Event::Strains { strains });
        }
    }
}
