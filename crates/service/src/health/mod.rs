mod busy;
mod journal;
mod read;
mod tasks;
mod wording;

pub use busy::Stretch;
pub use journal::{Entry, Journal, Level};
pub use read::{Fit, Reading, almost_full};
pub use tasks::{Task, end, tasks};
pub use wording::{plain, version};

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use shed_ui_core::{Event, Strain};

use crate::far::disk_words;
use crate::hub::Hub;
use crate::now;
use crate::trouble::{What, Words};

const SAMPLES: usize = 240;
/// Where the stretch that runs is kept, for a restart in the middle of it.
pub const BUSY: &str = "busy";

/// How the computer did lately, and what the service wrote about itself.
pub struct Health {
    pub journal: Journal,
    past: Mutex<VecDeque<(u64, Reading)>>,
    busy: Mutex<Option<Stretch>>,
}

impl Health {
    pub fn new(data: &Path, busy: Option<Stretch>) -> Self {
        Self {
            journal: Journal::new(data),
            past: Mutex::default(),
            busy: Mutex::new(busy),
        }
    }

    /// The latest readings, the oldest first.
    pub fn past(&self) -> MutexGuard<'_, VecDeque<(u64, Reading)>> {
        self.past.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn busy(&self) -> MutexGuard<'_, Option<Stretch>> {
        self.busy.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Since when the computer has more work than it can do at once.
    pub fn busy_since(&self) -> Option<u64> {
        self.busy().map(|s| s.since)
    }

    pub fn strains(&self) -> Vec<Strain> {
        self.past().back().map_or_default(|(_, r)| r.strains())
    }
}

impl Hub {
    /// Look at the computer, and tell every device when what it runs short of changed.
    pub fn feel(&self, reading: Reading) {
        self.feel_at(reading, now());
    }

    fn mind_load(&self, load: Option<f64>, at: u64) {
        let mut busy = self.health.busy();
        let before = *busy;
        let ended = busy::mind(&mut busy, load, at);
        let after = *busy;
        drop(busy);
        if let Some(stretch) = ended {
            self.health.journal.write(Level::Note, &stretch.told());
        }
        if before != after {
            self.world().db.set(BUSY, &after).ok();
        }
    }

    fn mind_own(&self, reading: &Reading) {
        let was = self.world().troubles.has(What::Disk(""));
        let low = reading.disk.filter(|free| almost_full(*free, was));
        let low = low.and_then(|free| disk_words(&self.config.called(), free, was, "machine/"));
        let git = reading.git.as_ref().map(|unfit| Words {
            text: "Git does not work here".into(),
            about: unfit.why.clone(),
            place: "source".into(),
        });
        self.trouble(|known| {
            if reading.disk.is_some() {
                known.note(What::Disk(""), low);
            }
            known.note(What::Git, git);
        });
    }

    /// The disk space that is left here, as it was read last.
    pub fn free_disk(&self) -> Option<u64> {
        self.health.past().back().and_then(|(_, reading)| reading.disk)
    }

    /// The same for a time that is given.
    pub fn feel_at(&self, reading: Reading, at: u64) {
        let before = self.health.strains();
        let strains = reading.strains();
        self.mind_load(reading.too_much(), at);
        self.mind_own(&reading);
        let mut past = self.health.past();
        if past.len() == SAMPLES {
            past.pop_front();
        }
        past.push_back((at, reading));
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
