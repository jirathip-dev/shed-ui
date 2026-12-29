use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shed_ui_core::{Event, Warning};

use crate::hub::{Hub, World};
use crate::moment;

/// Under which name is saved what is wrong now.
pub const KEY: &str = "troubles";
const DISK: &str = "disk";
const AWAY: &str = "away";
const GIT: &str = "git";

/// What a warning says, and the page it leads to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
    pub text: String,
    pub about: String,
    pub place: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Trouble {
    at: u64,
    #[serde(flatten)]
    words: Words,
}

/// What can be wrong with a computer: its disk is almost full, or it cannot be reached although an agent of ours worked there. The empty id is this one, and only here Git may not work.
#[derive(Debug, Clone, Copy)]
pub enum What<'a> {
    Disk(&'a str),
    Away(&'a str),
    Git,
}

impl What<'_> {
    fn key(self) -> String {
        match self {
            Self::Disk(id) => format!("{DISK}/{id}"),
            Self::Away(id) => format!("{AWAY}/{id}"),
            Self::Git => GIT.to_owned(),
        }
    }
}

/// How often in a row a computer did not answer, and when that was last.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Silence {
    pub tries: u32,
    pub at: u64,
}

/// What is wrong with the computers now, and which threads that were started from here run on each linked one, by their ids there with their titles.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Troubles {
    all: BTreeMap<String, Trouble>,
    pub ours: BTreeMap<String, BTreeMap<String, String>>,
    pub silent: BTreeMap<String, Silence>,
}

impl Troubles {
    /// Note how something stands now. It keeps its beginning for as long as it is wrong.
    pub fn note(&mut self, what: What<'_>, words: Option<Words>) {
        let key = what.key();
        let Some(words) = words else {
            self.all.remove(&key);
            return;
        };
        let at = self.all.get(&key).map_or_else(moment, |old| old.at);
        self.all.insert(key, Trouble { at, words });
    }

    pub fn has(&self, what: What<'_>) -> bool {
        self.all.contains_key(&what.key())
    }

    /// What is wrong with one computer, each with a few words for a tag.
    pub fn of(&self, computer: &str) -> Vec<(&'static str, &Words)> {
        let all = [
            ("Cannot be reached", What::Away(computer)),
            ("Disk is low", What::Disk(computer)),
        ];
        let found = |(tag, what): (_, What<'_>)| Some((tag, &self.all.get(&what.key())?.words));
        all.into_iter().filter_map(found).collect()
    }

    /// Let go of the computers that are not linked any more.
    pub fn follow(&mut self, linked: &[String]) {
        let known = |id: &str| id.is_empty() || linked.iter().any(|l| l == id);
        self.all
            .retain(|key, _| key.split_once('/').is_none_or(|(_, id)| known(id)));
        self.ours.retain(|id, _| known(id));
        self.silent.retain(|id, _| known(id));
    }

    fn warnings(&self) -> impl Iterator<Item = Warning> {
        self.all.iter().map(|(key, trouble)| Warning {
            id: format!("{key}/{}", trouble.at),
            text: trouble.words.text.clone(),
            about: trouble.words.about.clone(),
            place: trouble.words.place.clone(),
        })
    }
}

impl World {
    /// What went wrong beside the threads, as long as it lasts.
    pub fn warnings(&self) -> Vec<Warning> {
        self.unreadable().into_iter().chain(self.troubles.warnings()).collect()
    }

    /// Change what is known to be wrong, and tell every app when a warning is new, over or says something else. A full disk may refuse to save that, so what is known here counts.
    pub fn trouble(&mut self, emit: &dyn Fn(Event), change: impl FnOnce(&mut Troubles)) {
        let before = self.troubles.clone();
        change(&mut self.troubles);
        if self.troubles == before {
            return;
        }
        self.db.set(KEY, &self.troubles).ok();
        if self.troubles.all != before.all {
            emit(Event::Warnings {
                warnings: self.warnings(),
            });
        }
    }
}

impl Hub {
    /// The same for the whole service.
    pub fn trouble(&self, change: impl FnOnce(&mut Troubles)) {
        self.world().trouble(&|e| self.emit(e), change);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(about: &str) -> Words {
        Words {
            text: "Air is almost full".into(),
            about: about.into(),
            place: "computer/a".into(),
        }
    }

    fn ids(troubles: &Troubles) -> Vec<String> {
        troubles.warnings().map(|w| w.id).collect()
    }

    #[test]
    fn a_warning_keeps_its_id_while_it_lasts_and_has_a_new_one_when_it_comes_back() {
        let mut known = Troubles::default();
        known.note(What::Disk("a"), Some(words("4 GB left")));
        let first = ids(&known);
        known.note(What::Disk("a"), Some(words("3 GB left")));
        assert_eq!(ids(&known), first);
        assert_eq!(known.of("a")[0].1.about, "3 GB left");
        let kept: Troubles = serde_json::from_str(&serde_json::to_string(&known).unwrap()).unwrap();
        assert_eq!(kept, known);
        known.note(What::Disk("a"), None);
        assert_eq!(ids(&known), [""; 0]);
        known.note(What::Disk("a"), Some(words("4 GB left")));
        assert_ne!(ids(&known), first);
    }

    #[test]
    fn a_computer_that_is_not_linked_any_more_takes_its_troubles_along() {
        let mut known = Troubles::default();
        for what in [What::Disk(""), What::Git, What::Disk("a"), What::Away("b")] {
            known.note(what, Some(words("")));
        }
        known.ours.insert("b".into(), BTreeMap::new());
        known.follow(&["a".into()]);
        assert!(known.has(What::Disk("")) && known.has(What::Git) && known.has(What::Disk("a")));
        assert!(!known.has(What::Away("b")) && known.ours.is_empty());
    }
}
