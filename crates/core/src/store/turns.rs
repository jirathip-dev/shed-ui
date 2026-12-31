use std::collections::{BTreeMap, BTreeSet};

use super::{Store, inside};
use crate::model::{Detail, Event};

/// Counts the changes of what an app shows, so that it reads again only what changed.
#[derive(Debug, Clone, Default)]
pub struct Turns {
    last: u64,
    lists: u64,
    threads: BTreeMap<String, u64>,
    live: BTreeSet<String>,
}

impl Turns {
    pub(super) fn list(&mut self) {
        self.last += 1;
        self.lists = self.last;
    }

    pub(super) fn thread(&mut self, id: &str) {
        self.last += 1;
        self.threads.insert(id.to_owned(), self.last);
    }

    pub(super) fn given(&mut self, id: &str) {
        self.thread(id);
        self.live.insert(id.to_owned());
    }

    pub(super) fn gap(&mut self) {
        for id in std::mem::take(&mut self.live) {
            self.thread(&id);
        }
    }
}

const fn listed(event: &Event) -> bool {
    matches!(
        event,
        Event::Agents { .. }
            | Event::Project { .. }
            | Event::ProjectRemoved { .. }
            | Event::Thread { .. }
            | Event::ThreadRemoved { .. }
            | Event::Defaults { .. }
            | Event::Strains { .. }
            | Event::Warnings { .. }
            | Event::There { .. }
    )
}

impl Store {
    /// Is another number whenever [`Self::snapshot`] changed by what the service said.
    #[must_use]
    pub const fn list_turn(&self) -> u64 {
        self.turns.lists
    }

    /// Is another number whenever this thread's [`Detail`] changed; nothing when it is not here.
    #[must_use]
    pub fn thread_turn(&self, id: &str) -> Option<u64> {
        self.details
            .contains_key(id)
            .then(|| self.turns.threads.get(id).copied().unwrap_or_default())
    }

    /// Whether the service itself gave this thread's [`Detail`] since the connection was made, so that nothing is missing in it.
    #[must_use]
    pub fn is_live(&self, id: &str) -> bool {
        self.details.contains_key(id) && self.turns.live.contains(id)
    }

    /// Show what was kept of a thread until the service answers.
    pub fn recall(&mut self, id: &str, detail: Detail) {
        self.turns.thread(id);
        self.turns.live.remove(id);
        self.details.insert(id.to_owned(), detail);
    }

    pub(super) fn turn(&mut self, event: &Event) {
        if listed(event) {
            self.turns.list();
        }
        let new = matches!(event, Event::TerminalOpened { .. });
        if let Some(id) = inside(event).filter(|id| !new && self.details.contains_key(*id)) {
            self.turns.thread(id);
        }
        if let Event::TerminalClosed { terminal } = event {
            let has = |detail: &&Detail| detail.terminals.contains(terminal);
            let had: Vec<String> = self.details.values().filter(has).map(|d| d.thread.id.clone()).collect();
            for id in &had {
                self.turns.thread(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{shows, thread};
    use super::*;
    use crate::Status;
    use crate::model::{Body, Item, Snapshot};

    fn detail(id: &str) -> Detail {
        Detail {
            thread: thread(id, Status::Working, 1),
            items: vec![Item {
                id: 1,
                at: 0,
                body: Body::Assistant { text: "a".into() },
            }],
            ..Detail::default()
        }
    }

    fn open() -> Store {
        let mut store = Store::default();
        for id in ["mine", "other"] {
            shows(&mut store, detail(id));
        }
        store
    }

    fn said(id: &str) -> Event {
        Event::Delta {
            thread: id.into(),
            item: 1,
            text: "b".into(),
        }
    }

    #[test]
    fn only_what_changed_has_another_number() {
        let mut store = open();
        let seen = |store: &Store| (store.list_turn(), store.thread_turn("mine"));
        let mut before = seen(&store);
        let mut check = |store: &mut Store, event: Event, (list, own): (bool, bool)| {
            let told = format!("{event:?}");
            store.apply(event);
            let after = seen(store);
            assert_eq!((after.0 != before.0, after.1 != before.1), (list, own), "{told}");
            before = after;
        };
        let screen = Event::Screen {
            terminal: "one".into(),
            screen: crate::screen::Screen::default(),
        };
        check(&mut store, screen, (false, false));
        check(&mut store, said("other"), (false, false));
        check(&mut store, said("mine"), (false, true));
        for (id, own) in [("other", false), ("mine", true)] {
            let thread = Box::new(thread(id, Status::Idle, 2));
            check(&mut store, Event::Thread { thread }, (true, own));
        }
        let opened = |id: &str| Event::TerminalOpened {
            thread: id.into(),
            terminal: format!("{id}-1"),
        };
        check(&mut store, opened("other"), (false, false));
        check(&mut store, opened("mine"), (false, true));
        check(&mut store, opened("mine"), (false, false));
        for (id, own) in [("other", false), ("mine", true)] {
            let terminal = format!("{id}-1");
            check(&mut store, Event::TerminalClosed { terminal }, (false, own));
        }
        check(&mut store, Event::Strains { strains: Vec::new() }, (true, false));
    }

    #[test]
    fn every_kind_of_word_about_an_open_thread_has_another_number() {
        let mut store = open();
        let thread = || "mine".to_owned();
        let item = Item {
            id: 2,
            at: 0,
            body: Body::Assistant { text: "c".into() },
        };
        let all = [
            Event::Item { thread: thread(), item },
            Event::Approval {
                thread: thread(),
                approval: None,
            },
            Event::Queue {
                thread: thread(),
                queued: vec!["later".into()],
                keys: vec![1],
            },
            Event::Offers {
                thread: thread(),
                modes: Vec::new(),
                mode: Some("plan".into()),
                commands: Vec::new(),
            },
        ];
        for event in all {
            let (list, own) = (store.list_turn(), store.thread_turn("mine"));
            let told = format!("{event:?}");
            store.apply(event);
            assert_eq!(store.list_turn(), list, "{told}");
            assert!(store.thread_turn("mine") > own, "{told}");
        }
    }

    #[test]
    fn a_terminal_that_the_answer_names_first_has_another_number_once() {
        let mut store = open();
        let before = store.thread_turn("mine");
        store.opened("mine", "t");
        let named = store.thread_turn("mine");
        assert!(named > before);
        store.opened("mine", "t");
        store.apply(Event::TerminalOpened {
            thread: "mine".into(),
            terminal: "t".into(),
        });
        assert_eq!(store.thread_turn("mine"), named);
        store.opened("not here", "t");
        assert_eq!(store.thread_turn("not here"), None);
    }

    #[test]
    fn only_what_the_service_gave_since_the_last_gap_is_live() {
        let mut store = Store::default();
        assert!(!store.is_live("mine"));
        store.recall("mine", detail("mine"));
        assert!(!store.is_live("mine"));
        let kept = store.thread_turn("mine");
        shows(&mut store, detail("mine"));
        let given = store.thread_turn("mine");
        assert!(store.is_live("mine") && given > kept);
        store.hear(4, Event::Resync);
        assert!(!store.is_live("mine") && store.thread_turn("mine") > given);
        shows(&mut store, detail("mine"));
        assert!(store.is_live("mine"));
        store.details.remove("mine");
        assert!(!store.is_live("mine"));
        store.recall("mine", detail("mine"));
        assert!(!store.is_live("mine"));
    }

    #[test]
    fn a_thread_read_again_after_a_gap_has_another_number() {
        let mut store = open();
        assert!(store.hear(9, Event::Resync));
        let (list, own) = (store.list_turn(), store.thread_turn("mine"));
        store.load(Snapshot::default());
        shows(&mut store, detail("mine"));
        assert!(store.list_turn() > list);
        assert!(store.thread_turn("mine") > own);
    }

    #[test]
    fn what_is_loaded_opened_or_recalled_again_has_another_number() {
        let mut store = open();
        let (list, own) = (store.list_turn(), store.thread_turn("mine"));
        store.load(Snapshot::default());
        assert_ne!(store.list_turn(), list);
        shows(&mut store, detail("mine"));
        let again = store.thread_turn("mine");
        assert_ne!(again, own);
        store.details.remove("mine");
        assert_eq!(store.thread_turn("mine"), None);
        store.recall("mine", detail("mine"));
        assert!(store.thread_turn("mine").is_some_and(|turn| Some(turn) > again));
    }
}
