use std::collections::BTreeSet;

use super::{Sections, Store};
use crate::first::FirstSteps;
use crate::model::{Snapshot, Thread};
use crate::needs::NeedYou;
use crate::parts::{ListOrder, ListPart, parts};
use crate::row::{Row, Section};
use crate::shelf::Heights;
use crate::there::{Computers, Reach, View};

/// The lists of threads as an app shows them: what a search found, and the parts of the first screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lists {
    pub sections: Sections,
    pub parts: Vec<ListPart>,
}

/// All that a first screen shows, read at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    /// The [`Store::list_turn`] of that moment.
    pub turn: u64,
    pub snapshot: Snapshot,
    /// The threads of this computer, as in [`Store::raised`].
    pub raised: Vec<Thread>,
    pub need: NeedYou,
    pub more_threads: Option<String>,
    pub steps: Option<FirstSteps>,
    pub lists: Lists,
    /// This computer and the linked ones; empty when none is linked.
    pub computers: Computers,
}

impl Store {
    /// What the first screen shows of these computers, with one look at what every thread needs.
    #[must_use]
    pub fn board(&self, reach: &Reach, query: &str, project: Option<&str>, order: ListOrder) -> Board {
        let view = View::new(&self.snapshot, reach);
        Board {
            turn: self.list_turn(),
            snapshot: self.snapshot.clone(),
            raised: self.raised(&Reach::Here),
            need: view.calls.need_you(),
            more_threads: self.snapshot.more_threads(reach),
            steps: self.first_steps(),
            lists: view.lists(query, project, order),
            computers: self.computers(),
        }
    }

    /// The lists alone, for another search, project or order. A search looks in every project.
    #[must_use]
    pub fn lists(&self, reach: &Reach, query: &str, project: Option<&str>, order: ListOrder) -> Lists {
        View::new(&self.snapshot, reach).lists(query, project, order)
    }

    /// The threads that match `query`, in `project` when one is given, sorted into the sidebar's sections.
    #[must_use]
    pub fn sections(&self, reach: &Reach, query: &str, project: Option<&str>) -> Sections {
        View::new(&self.snapshot, reach).sections(query, project)
    }

    /// The parts of the list in this order. Every thread of [`Self::sections`] is in one of them.
    #[must_use]
    pub fn parts(&self, reach: &Reach, query: &str, project: Option<&str>, order: ListOrder) -> Vec<ListPart> {
        View::new(&self.snapshot, reach).parts(query, project, order)
    }

    /// Every thread as the lists show it. What shows how a thread stands outside of a list, such as a widget, takes it from here.
    #[must_use]
    pub fn raised(&self, reach: &Reach) -> Vec<Thread> {
        View::new(&self.snapshot, reach).raised()
    }

    /// How many threads of the lists need the person, the control thread among them.
    #[must_use]
    pub fn need_you(&self, reach: &Reach) -> NeedYou {
        View::new(&self.snapshot, reach).calls.need_you()
    }

    /// As in [`Board::computers`].
    #[must_use]
    pub fn computers(&self) -> Computers {
        Computers::of(&self.snapshot)
    }
}

impl View<'_> {
    fn raised(&self) -> Vec<Thread> {
        self.threads.iter().map(|t| self.calls.raise(t)).collect()
    }

    fn lists(&self, query: &str, project: Option<&str>, order: ListOrder) -> Lists {
        let within = project.filter(|_| query.trim().is_empty());
        Lists {
            sections: self.sections(query, within),
            parts: self.parts("", project, order),
        }
    }

    fn parts(&self, query: &str, project: Option<&str>, order: ListOrder) -> Vec<ListPart> {
        let rows = self.rows(query, project);
        parts(&rows, &self.calls, &self.projects, order)
    }

    fn sections(&self, query: &str, project: Option<&str>) -> Sections {
        let mut rows = self.rows(query, project);
        let heights = Heights::new(rows.iter().map(|r| r.thread));
        rows.sort_by_cached_key(|r| heights.key(r.thread));
        let mut out = Sections::default();
        for row in rows {
            let list = match row.section() {
                Section::Open => &mut out.open,
                Section::Working => &mut out.working,
                Section::Settled => &mut out.settled,
                Section::Snoozed => &mut out.snoozed,
            };
            list.push(row.shown());
        }
        out
    }

    fn rows(&self, query: &str, project: Option<&str>) -> Vec<Row<'_>> {
        let query = query.trim().to_lowercase();
        let has = |text: &str| text.to_lowercase().contains(&query);
        let named = self.projects.iter().filter(|p| has(&p.name));
        let named: BTreeSet<&str> = named.map(|p| p.id.as_str()).collect();
        let found = |t: &Thread| {
            has(&t.title)
                || t.project.as_deref().is_some_and(|p| named.contains(p))
                || t.branch.as_deref().is_some_and(has)
        };
        let hit = |t: &&&Thread| {
            let own = project.is_none() || t.project.as_deref() == project;
            !t.archived && t.parent.is_none() && own && (query.is_empty() || found(t))
        };
        self.threads.iter().filter(hit).map(|t| self.calls.row(t)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::thread;
    use super::*;
    use crate::Status;

    #[test]
    fn a_board_shows_what_each_part_of_it_shows_alone() {
        let mut store = Store::default();
        let all = [
            ("a", Status::Approval, "one"),
            ("b", Status::Working, "one"),
            ("c", Status::Idle, "two"),
        ];
        for (at, (id, status, project)) in (1..).zip(all) {
            let mut thread = thread(id, status, at);
            thread.project = Some(project.into());
            store.snapshot.threads.push(thread);
        }
        for (query, project) in [("", None), ("", Some("one")), ("c", Some("one")), (" ", Some("two"))] {
            for order in ListOrder::ALL {
                let board = store.board(&Reach::Here, query, project, order);
                let within = project.filter(|_| query != "c");
                assert_eq!(
                    board.lists.sections,
                    store.sections(&Reach::Here, query, within),
                    "{query}"
                );
                assert_eq!(board.lists.parts, store.parts(&Reach::Here, "", project, order));
                assert_eq!(board.lists, store.lists(&Reach::Here, query, project, order));
                assert_eq!(
                    (board.raised, board.need),
                    (store.raised(&Reach::Here), store.need_you(&Reach::Here))
                );
                assert_eq!((board.turn, board.steps), (store.list_turn(), store.first_steps()));
                assert_eq!(board.snapshot, store.snapshot);
            }
        }
        assert_eq!(
            store
                .lists(&Reach::Here, "c", Some("one"), ListOrder::State)
                .sections
                .open
                .len(),
            1
        );
    }
}
