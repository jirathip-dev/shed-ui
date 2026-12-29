use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::job::Job;
use crate::model::{Body, Detail, Event, Item, Project, Snapshot, Thread};
use crate::needs::{Raised, standing};
use crate::parts::{ListOrder, ListPart, parts};
use crate::row::{Row, Section};
use crate::screen::Screen;
use crate::shelf::Heights;

/// What a client knows, kept current by [`Store::apply`].
#[derive(Debug, Clone, Default)]
pub struct Store {
    pub snapshot: Snapshot,
    pub details: BTreeMap<String, Detail>,
    pub screens: BTreeMap<String, Screen>,
    /// Work for a browser, the newest first, until an app takes it from here.
    pub jobs: VecDeque<Job>,
    heard: VecDeque<(u64, Event)>,
    closed: BTreeSet<String>,
    now: Asked,
    removed: BTreeMap<String, u64>,
    told: BTreeMap<String, u64>,
    lost: BTreeMap<String, u64>,
    charges: u64,
}

/// What a client had heard when it asked the service for something, from [`Store::asks`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Asked {
    stream: u64,
    word: u64,
}

const HEARD: usize = 1_000;
const JOBS: usize = 20;

const fn inside(event: &Event) -> Option<&String> {
    match event {
        Event::Item { thread, .. }
        | Event::Delta { thread, .. }
        | Event::Approval { thread, .. }
        | Event::Queue { thread, .. }
        | Event::Offers { thread, .. }
        | Event::TerminalOpened { thread, .. } => Some(thread),
        Event::Thread { thread } => Some(&thread.id),
        _ => None,
    }
}

const fn whole(event: &Event) -> Option<&String> {
    match event {
        Event::Thread { thread } => Some(&thread.id),
        Event::Project { project } => Some(&project.id),
        Event::ThreadRemoved { id } | Event::ProjectRemoved { id } => Some(id),
        _ => None,
    }
}

/// The sidebar's sections, in the order they show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sections {
    pub open: Vec<Thread>,
    pub working: Vec<Thread>,
    pub settled: Vec<Thread>,
    pub snoozed: Vec<Thread>,
}

fn upsert<T>(list: &mut Vec<T>, value: T, same: impl Fn(&T, &T) -> bool) {
    match list.iter_mut().find(|have| same(have, &value)) {
        Some(have) => *have = value,
        None => list.push(value),
    }
}

/// Put `item` where its id belongs, replacing the entry it updates.
pub fn place(items: &mut Vec<Item>, item: Item) {
    match items.binary_search_by_key(&item.id, |i| i.id) {
        Ok(at) => {
            if let Some(have) = items.get_mut(at) {
                *have = item;
            }
        }
        Err(at) => items.insert(at, item),
    }
}

impl Store {
    fn change(&mut self, thread: &str, change: impl FnOnce(&mut Detail)) {
        if let Some(detail) = self.details.get_mut(thread) {
            change(detail);
        }
    }

    /// To be kept until the answer comes that is asked for now.
    #[must_use]
    pub const fn asks(&self) -> Asked {
        self.now
    }

    const fn current(&self, asked: Asked) -> bool {
        asked.stream == self.now.stream
    }

    fn tell(&mut self, id: &str) {
        self.now.word += 1;
        self.told.insert(id.to_owned(), self.now.word);
    }

    /// Whether a thread was removed, as far as this stream told.
    #[must_use]
    pub fn is_removed(&self, thread: &str) -> bool {
        self.removed.contains_key(thread) && self.thread(thread).is_none()
    }

    /// Take a thread or a project as the service answered with it, unless the stream told of it since that was asked. The stream brings every change itself, so nothing is missed.
    pub fn answered(&mut self, answer: Event, asked: Asked) {
        let told = whole(&answer).and_then(|id| self.told.get(id));
        if self.current(asked) && told.is_none_or(|word| *word <= asked.word) {
            self.apply(answer);
        }
    }

    /// Show a thread as the service read it, with what was said while that was on its way. One that is older than what is known stays out. False when too much was said to know all of it: then it has to be asked for again.
    #[must_use]
    pub fn open(&mut self, mut detail: Detail, asked: Asked) -> bool {
        let (id, at) = (detail.thread.id.clone(), detail.at);
        if !self.current(asked) {
            return false;
        }
        let newer = self.details.get(&id).is_some_and(|have| have.at > at);
        if newer || self.removed.get(&id).is_some_and(|removed| at < *removed) {
            return true;
        }
        if self.lost.get(&id).is_some_and(|lost| at < *lost) {
            return false;
        }
        detail.terminals.retain(|t| !self.closed.contains(t));
        self.details.insert(id.clone(), detail);
        self.tell(&id);
        let missed = |(n, event): &&(u64, Event)| *n > at && inside(event) == Some(&id);
        let missed: Vec<Event> = self.heard.iter().filter(missed).map(|(_, e)| e.clone()).collect();
        for event in missed {
            self.apply(event);
        }
        true
    }

    fn remember(&mut self, n: u64, event: Event) {
        if self.heard.len() == HEARD
            && let Some((lost, old)) = self.heard.pop_front()
            && let Some(thread) = inside(&old)
        {
            self.lost.insert(thread.clone(), lost);
        }
        self.heard.push_back((n, event));
    }

    /// Take the stream's event number `n`, unless its thread already holds it; true as for [`Self::apply`].
    pub fn hear(&mut self, n: u64, event: Event) -> bool {
        if matches!(event, Event::Resync) {
            self.now.stream += 1;
            self.heard.clear();
            self.removed.clear();
            self.told.clear();
            self.lost.clear();
            for detail in self.details.values_mut() {
                detail.at = 0;
            }
        }
        if let Event::ThreadRemoved { id } = &event {
            self.heard.retain(|(at, event)| *at > n || inside(event) != Some(id));
            self.removed.insert(id.clone(), n);
            if let Some(back) = self.details.get(id).filter(|d| n <= d.at) {
                let back = back.thread.clone();
                self.list(back);
                return false;
            }
        }
        if let Some(thread) = inside(&event) {
            let known = self.details.get(thread).filter(|d| n <= d.at);
            let known = known.map(|d| d.thread.clone());
            self.remember(n, event.clone());
            if let Some(known) = known {
                if matches!(event, Event::Thread { .. }) {
                    self.list(known);
                }
                return false;
            }
        }
        if let Some(id) = whole(&event) {
            self.tell(id);
        }
        self.apply(event)
    }

    fn grow(&mut self, thread: &str, item: u64, text: &str) {
        let detail = self.details.get_mut(thread);
        let found = detail.and_then(|d| d.items.iter_mut().rfind(|i| i.id == item));
        if let Some(Item {
            body: Body::Assistant { text: have },
            ..
        }) = found
        {
            have.push_str(text);
        }
    }

    /// Whether a terminal is known to be closed.
    #[must_use]
    pub fn ended(&self, terminal: &str) -> bool {
        self.closed.contains(terminal)
    }

    /// List a new terminal of a thread, unless it is listed or was closed.
    pub fn opened(&mut self, thread: &str, terminal: &str) {
        if self.ended(terminal) {
            return;
        }
        self.change(thread, |detail| {
            if !detail.terminals.iter().any(|t| t == terminal) {
                detail.terminals.push(terminal.to_owned());
            }
        });
    }

    fn list(&mut self, thread: Thread) {
        let was = self.thread(&thread.id).is_some_and(|t| t.control);
        self.charges += u64::from(was != thread.control);
        upsert(&mut self.snapshot.threads, thread, |a, b| a.id == b.id);
    }

    /// Take everything as the service has it now.
    pub fn load(&mut self, snapshot: Snapshot) {
        self.charges += 1;
        self.snapshot = snapshot;
    }

    /// Counts how often the control thread may have changed, so that nobody takes one that is back for the one it was.
    #[must_use]
    pub const fn charges(&self) -> u64 {
        self.charges
    }

    /// Take one streamed event; true when the client must load everything again.
    pub fn apply(&mut self, event: Event) -> bool {
        match event {
            Event::Resync => return true,
            Event::Agents { agents } => self.snapshot.agents = agents,
            Event::Project { project } => {
                upsert(&mut self.snapshot.projects, *project, |a, b| a.id == b.id);
                crate::folders::line_up(&mut self.snapshot.projects);
            }
            Event::ProjectRemoved { id } => self.snapshot.projects.retain(|p| p.id != id),
            Event::Thread { thread } => {
                if let Some(detail) = self.details.get_mut(&thread.id) {
                    detail.thread.clone_from(&thread);
                }
                self.list(*thread);
            }
            Event::ThreadRemoved { id } => {
                self.snapshot.threads.retain(|t| t.id != id);
                self.details.remove(&id);
            }
            Event::Item { thread, item } => {
                self.change(&thread, |detail| place(&mut detail.items, item));
            }
            Event::Delta { thread, item, text } => self.grow(&thread, item, &text),
            Event::Approval { thread, approval } => {
                self.change(&thread, |detail| detail.approval = approval);
            }
            Event::Queue { thread, queued, keys } => {
                self.change(&thread, |detail| (detail.queued, detail.keys) = (queued, keys));
            }
            Event::Offers {
                thread,
                modes,
                mode,
                commands,
            } => {
                self.change(&thread, |detail| {
                    (detail.modes, detail.mode, detail.commands) = (modes, mode, commands);
                });
            }
            Event::Screen { terminal, screen } => {
                self.screens.insert(terminal, screen);
            }
            Event::TerminalOpened { thread, terminal } => self.opened(&thread, &terminal),
            Event::TerminalClosed { terminal } => {
                self.screens.remove(&terminal);
                for detail in self.details.values_mut() {
                    detail.terminals.retain(|t| *t != terminal);
                }
                self.closed.insert(terminal);
            }
            Event::Defaults { defaults } => self.snapshot.defaults = defaults,
            Event::Job { job } => self.queue(job),
            Event::Strains { strains } => self.snapshot.strains = strains,
            Event::Home { home } => self.snapshot.home = Some(*home),
        }
        false
    }

    /// The thread with this id.
    #[must_use]
    pub fn thread(&self, id: &str) -> Option<&Thread> {
        self.snapshot.threads.iter().find(|t| t.id == id)
    }

    /// The project a thread belongs to.
    #[must_use]
    pub fn project_of(&self, thread: &Thread) -> Option<&Project> {
        let id = thread.project.as_ref()?;
        self.snapshot.projects.iter().find(|p| p.id == *id)
    }

    /// The side chats of a thread, the newest first.
    #[must_use]
    pub fn asides(&self, thread: &str) -> Vec<Thread> {
        let of = |t: &&Thread| t.parent.as_deref() == Some(thread) && !t.archived;
        let mut all: Vec<Thread> = self.snapshot.threads.iter().filter(of).cloned().collect();
        all.sort_by(|a, b| b.created.cmp(&a.created).then(a.id.cmp(&b.id)));
        all
    }

    fn queue(&mut self, job: Job) {
        self.jobs.truncate(JOBS);
        self.jobs.push_front(job);
    }

    /// The groups that still have something open or snoozed, by name.
    #[must_use]
    pub fn groups(&self) -> Vec<String> {
        let all: Vec<&Thread> = self.snapshot.threads.iter().collect();
        let open = all.iter().filter(|t| !t.settled && !t.archived).copied();
        let open = open.chain(standing(&all));
        let names: std::collections::BTreeSet<&String> = open.filter_map(|t| t.group.as_ref()).collect();
        names.into_iter().cloned().collect()
    }

    /// What stands open in a group, in its order, wherever the list shows it. The control thread is in none.
    #[must_use]
    pub fn members(&self, group: &str) -> Vec<Thread> {
        let all: Vec<&Thread> = self.snapshot.threads.iter().collect();
        let mut own = standing(&all);
        own.retain(|t| t.group.as_deref() == Some(group) && !t.control);
        crate::shelf::arrange(&mut own);
        own.into_iter().cloned().collect()
    }

    /// The parts of the list in this order. Every thread of [`Self::sections`] is in one of them.
    #[must_use]
    pub fn parts(&self, query: &str, project: Option<&str>, order: ListOrder) -> Vec<ListPart> {
        let calls = self.calls();
        let rows = self.rows(&calls, query, project);
        parts(&rows, &calls, &self.snapshot.projects, order)
    }

    /// Every thread as the lists show it. What shows how a thread stands outside of a list, such as a widget, takes it from here.
    #[must_use]
    pub fn raised(&self) -> Vec<Thread> {
        let calls = self.calls();
        self.snapshot.threads.iter().map(|t| calls.raise(t)).collect()
    }

    fn calls(&self) -> Raised<'_> {
        Raised::new(&self.snapshot.threads.iter().collect::<Vec<_>>())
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

    /// The threads that match `query`, in `project` when one is given, sorted into the sidebar's sections.
    #[must_use]
    pub fn sections(&self, query: &str, project: Option<&str>) -> Sections {
        let calls = self.calls();
        let mut rows = self.rows(&calls, query, project);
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
}

#[cfg(test)]
mod late;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Status;

    pub fn thread(id: &str, status: Status, updated: u64) -> Thread {
        Thread {
            id: id.into(),
            title: id.into(),
            status,
            updated,
            ..Thread::default()
        }
    }

    pub fn shows(store: &mut Store, detail: Detail) {
        let asked = store.asks();
        assert!(store.open(detail, asked));
    }

    #[test]
    fn streamed_text_lands_in_its_message_and_late_items_keep_their_place() {
        let mut store = Store::default();
        store.details.insert("t".into(), Detail::default());
        let say = |id, text: &str| Item {
            id,
            at: 0,
            body: Body::Assistant { text: text.into() },
        };
        store.apply(Event::Item {
            thread: "t".into(),
            item: say(3, "c"),
        });
        store.apply(Event::Item {
            thread: "t".into(),
            item: say(1, "a"),
        });
        store.apply(Event::Delta {
            thread: "t".into(),
            item: 1,
            text: "b".into(),
        });
        store.apply(Event::Delta {
            thread: "gone".into(),
            item: 1,
            text: "b".into(),
        });
        assert_eq!(store.details["t"].items, [say(1, "ab"), say(3, "c")]);
        assert!(store.apply(Event::Resync));
    }

    #[test]
    fn a_thread_opened_while_its_agent_talks_misses_nothing_and_repeats_nothing() {
        let said = |text: &str| Event::Delta {
            thread: "t".into(),
            item: 1,
            text: text.into(),
        };
        let mut store = Store::default();
        for (n, text) in [(1, "a"), (2, "b"), (3, "c")] {
            store.hear(n, said(text));
        }
        let body = Body::Assistant { text: "ab".into() };
        shows(
            &mut store,
            Detail {
                thread: thread("t", Status::Working, 0),
                items: vec![Item { id: 1, at: 0, body }],
                at: 2,
                ..Detail::default()
            },
        );
        store.hear(2, said("b"));
        store.hear(4, said("d"));
        let body = Body::Assistant { text: "abcd".into() };
        assert_eq!(store.details["t"].items, [Item { id: 1, at: 0, body }]);
    }

    #[test]
    fn a_terminal_is_listed_once_and_a_closed_one_never_comes_back() {
        let opened = |terminal: &str| Event::TerminalOpened {
            thread: "t".into(),
            terminal: terminal.into(),
        };
        let closed = Event::TerminalClosed {
            terminal: "short".into(),
        };
        let mut store = Store::default();
        for (n, event) in [(1, opened("one")), (2, opened("short")), (3, closed)] {
            store.hear(n, event);
        }
        shows(
            &mut store,
            Detail {
                thread: thread("t", Status::Idle, 0),
                terminals: vec!["one".into(), "short".into()],
                at: 1,
                ..Detail::default()
            },
        );
        assert_eq!(store.details["t"].terminals, ["one"]);
        store.hear(0, Event::Resync);
        store.hear(4, opened("two"));
        store.opened("t", "two");
        store.opened("t", "short");
        store.opened("elsewhere", "two");
        assert_eq!(store.details["t"].terminals, ["one", "two"]);
        let old = serde_json::json!({"event": "terminal_closed", "terminal": "two"});
        store.apply(serde_json::from_value(old).unwrap());
        assert_eq!(store.details["t"].terminals, ["one"]);
    }

    #[test]
    fn sections_hold_each_thread_once_and_an_approval_stays_on_top() {
        let mut store = Store::default();
        store.snapshot.threads = vec![
            thread("old", Status::Idle, 1),
            thread("new", Status::Idle, 5),
            thread("busy", Status::Working, 9),
            Thread {
                settled: true,
                ..thread("ask", Status::Approval, 3)
            },
            Thread {
                settled: true,
                ..thread("shut", Status::Idle, 7)
            },
            Thread {
                snoozed: Some(99),
                ..thread("later", Status::Idle, 8)
            },
            Thread {
                archived: true,
                ..thread("kept", Status::Idle, 8)
            },
            Thread {
                parent: Some("new".into()),
                ..thread("beside", Status::Idle, 8)
            },
            Thread {
                pinned: true,
                ..thread("pin", Status::Idle, 0)
            },
        ];
        let s = store.sections("", None);
        let ids = |l: &[Thread]| l.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&s.open), ["pin", "new", "ask", "old"]);
        assert_eq!(
            (ids(&s.working), ids(&s.settled)),
            (vec!["busy".into()], vec!["shut".into()])
        );
        assert_eq!(ids(&s.snoozed), ["later"]);
        assert_eq!(ids(&store.asides("new")), ["beside"]);
        assert_eq!(ids(&store.sections("NE", None).open), ["new"]);
    }

    #[test]
    fn apps_and_services_that_know_no_keys_are_understood() {
        let old = r#"{"do": "hurry", "thread": "t", "index": 1}"#;
        let call: crate::ThreadCall = serde_json::from_str(old).unwrap();
        let same = crate::ThreadCall::Hurry {
            thread: "t".into(),
            index: 1,
            key: None,
        };
        assert_eq!(call, same);
        let mut store = Store::default();
        let detail = Detail {
            thread: thread("t", Status::Working, 0),
            queued: vec!["a".into(), "b".into()],
            keys: vec![7, 8],
            ..Detail::default()
        };
        shows(&mut store, detail);
        for (n, event, keys) in [
            (
                1,
                r#"{"event": "queue", "thread": "t", "queued": ["b"], "keys": [8]}"#,
                vec![8],
            ),
            (2, r#"{"event": "queue", "thread": "t", "queued": ["b"]}"#, vec![]),
        ] {
            store.hear(n, serde_json::from_str(event).unwrap());
            assert_eq!((store.details["t"].queued.len(), &store.details["t"].keys), (1, &keys));
        }
    }
}
