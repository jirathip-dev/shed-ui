use std::collections::BTreeSet;

use super::{Sections, Store};
use crate::first::FirstSteps;
use crate::model::{Snapshot, Thread};
use crate::needs::{NeedYou, Raised};
use crate::parts::{ListOrder, ListPart, parts};
use crate::row::{Row, Section};
use crate::shelf::Heights;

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
    /// As in [`Store::raised`].
    pub raised: Vec<Thread>,
    pub need: NeedYou,
    pub steps: Option<FirstSteps>,
    pub lists: Lists,
}

impl Store {
    /// What the first screen shows, with one look at what every thread needs.
    #[must_use]
    pub fn board(&self, query: &str, project: Option<&str>, order: ListOrder) -> Board {
        let calls = self.calls();
        Board {
            turn: self.list_turn(),
            snapshot: self.snapshot.clone(),
            raised: self.raised_by(&calls),
            need: calls.need_you(),
            steps: self.first_steps(),
            lists: self.lists_by(&calls, query, project, order),
        }
    }

    /// The lists alone, for another search, project or order. A search looks in every project.
    #[must_use]
    pub fn lists(&self, query: &str, project: Option<&str>, order: ListOrder) -> Lists {
        self.lists_by(&self.calls(), query, project, order)
    }

    /// The threads that match `query`, in `project` when one is given, sorted into the sidebar's sections.
    #[must_use]
    pub fn sections(&self, query: &str, project: Option<&str>) -> Sections {
        self.sections_by(&self.calls(), query, project)
    }

    /// The parts of the list in this order. Every thread of [`Self::sections`] is in one of them.
    #[must_use]
    pub fn parts(&self, query: &str, project: Option<&str>, order: ListOrder) -> Vec<ListPart> {
        self.parts_by(&self.calls(), query, project, order)
    }

    /// Every thread as the lists show it. What shows how a thread stands outside of a list, such as a widget, takes it from here.
    #[must_use]
    pub fn raised(&self) -> Vec<Thread> {
        self.raised_by(&self.calls())
    }

    fn calls(&self) -> Raised<'_> {
        Raised::new(&self.snapshot.threads.iter().collect::<Vec<_>>())
    }

    fn raised_by(&self, calls: &Raised<'_>) -> Vec<Thread> {
        self.snapshot.threads.iter().map(|t| calls.raise(t)).collect()
    }

    fn lists_by(&self, calls: &Raised<'_>, query: &str, project: Option<&str>, order: ListOrder) -> Lists {
        let within = project.filter(|_| query.trim().is_empty());
        Lists {
            sections: self.sections_by(calls, query, within),
            parts: self.parts_by(calls, "", project, order),
        }
    }

    fn parts_by(&self, calls: &Raised<'_>, query: &str, project: Option<&str>, order: ListOrder) -> Vec<ListPart> {
        let rows = self.rows(calls, query, project);
        parts(&rows, calls, &self.snapshot.projects, order)
    }

    fn sections_by(&self, calls: &Raised<'_>, query: &str, project: Option<&str>) -> Sections {
        let mut rows = self.rows(calls, query, project);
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

    fn rows<'a>(&'a self, calls: &'a Raised<'_>, query: &str, project: Option<&str>) -> Vec<Row<'a>> {
        let query = query.trim().to_lowercase();
        let has = |text: &str| text.to_lowercase().contains(&query);
        let named = self.snapshot.projects.iter().filter(|p| has(&p.name));
        let named: BTreeSet<&str> = named.map(|p| p.id.as_str()).collect();
        let found = |t: &Thread| {
            has(&t.title)
                || t.project.as_deref().is_some_and(|p| named.contains(p))
                || t.branch.as_deref().is_some_and(has)
        };
        let hit = |t: &&Thread| {
            let own = project.is_none() || t.project.as_deref() == project;
            !t.archived && t.parent.is_none() && own && (query.is_empty() || found(t))
        };
        self.snapshot.threads.iter().filter(hit).map(|t| calls.row(t)).collect()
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
                let board = store.board(query, project, order);
                let within = project.filter(|_| query != "c");
                assert_eq!(board.lists.sections, store.sections(query, within), "{query}");
                assert_eq!(board.lists.parts, store.parts("", project, order));
                assert_eq!(board.lists, store.lists(query, project, order));
                assert_eq!((board.raised, board.need), (store.raised(), store.need_you()));
                assert_eq!((board.turn, board.steps), (store.list_turn(), store.first_steps()));
                assert_eq!(board.snapshot, store.snapshot);
            }
        }
        assert_eq!(store.lists("c", Some("one"), ListOrder::State).sections.open.len(), 1);
    }
}
