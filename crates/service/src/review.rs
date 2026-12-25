use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use shed_ui_core::diff::{self, File};
use shed_ui_forge::Note;

use crate::auth::hash;
use crate::hub::Hub;
use crate::{Error, fail, now};

/// What a person has read and wants to say of a pull request, before the site knows of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Review {
    pub drafts: Vec<Draft>,
    /// Files the person is done with, and how each one was then.
    pub seen: BTreeMap<String, String>,
}

/// A note that is not sent yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub id: String,
    pub note: Note,
    /// What its line said.
    pub code: String,
}

impl Draft {
    /// Whether its line still says the same.
    pub fn holds(&self, files: &[File]) -> bool {
        let of = |f: &&File| f.path == self.note.path;
        files.iter().find(of).is_some_and(|f| {
            f.lines
                .iter()
                .any(|l| (l.old, l.new) == (self.note.old, self.note.new) && l.text == self.code)
        })
    }
}

/// How a file's change is now.
pub fn print(file: &File) -> String {
    let lines: Vec<String> = file.lines.iter().map(|l| format!("{:?}{}", l.kind, l.text)).collect();
    hash(&lines.join("\n"))
}

fn key(project: &str, number: u64) -> String {
    format!("review/{project}/{number}")
}

const OPEN: u64 = 600;

/// The newest commit of each pull request that somebody has open, and when they last looked.
pub type Looks = Mutex<BTreeMap<(String, u64), (String, u64)>>;

impl Hub {
    fn looks(&self) -> MutexGuard<'_, BTreeMap<(String, u64), (String, u64)>> {
        self.looks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The newest commit the person saw, which is `head` unless they had the page open before.
    pub fn looked(&self, project: &str, number: u64, head: &str) -> String {
        let now = now();
        let mut looks = self.looks();
        looks.retain(|_, (_, at)| now.saturating_sub(*at) < OPEN);
        let look = looks
            .entry((project.to_owned(), number))
            .or_insert_with(|| (head.to_owned(), now));
        look.1 = now;
        look.0.clone()
    }

    /// Take the commits there are now as seen.
    pub fn look_again(&self, project: &str, number: u64) {
        self.looks().remove(&(project.to_owned(), number));
    }

    pub fn review(&self, project: &str, number: u64) -> Review {
        let kept = self.world().db.get(&key(project, number));
        kept.ok().flatten().unwrap_or_default()
    }

    /// Change what is kept of a review, and forget it when nothing is left.
    pub fn change_review(&self, project: &str, number: u64, change: impl FnOnce(&mut Review)) -> Result<(), Error> {
        let key = key(project, number);
        let world = self.world();
        let mut review: Review = world.db.get(&key)?.unwrap_or_default();
        change(&mut review);
        if review == Review::default() {
            return world.db.remove(&key);
        }
        world.db.set(&key, &review)
    }

    /// The notes to send with a verdict, unless the change moved on under them.
    pub fn notes(&self, project: &str, number: u64, change: &str) -> Result<Vec<Note>, Error> {
        let drafts = self.review(project, number).drafts;
        let files = diff::parse(change);
        if let Some(lost) = drafts.iter().find(|d| !d.holds(&files)) {
            return fail(format!(
                "A line you wrote on in {} has changed since. Remove that note under Files, or write it again",
                lost.note.path
            ));
        }
        Ok(drafts.into_iter().map(|d| d.note).collect())
    }
}
