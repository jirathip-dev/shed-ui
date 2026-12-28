use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::job::Job;
use crate::model::{Body, Detail, Event, Item, Project, Snapshot, Thread};
use crate::screen::Screen;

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

    /// Show a thread as the service read it, with what was said while that was on its way.
    pub fn open(&mut self, mut detail: Detail) {
        detail.terminals.retain(|t| !self.closed.contains(t));
        let (id, at) = (detail.thread.id.clone(), detail.at);
        self.details.insert(id.clone(), detail);
        let missed = |(n, event): &&(u64, Event)| *n > at && inside(event) == Some(&id);
        let missed: Vec<Event> = self.heard.iter().filter(missed).map(|(_, e)| e.clone()).collect();
        for event in missed {
            self.apply(event);
        }
    }

    /// Take the stream's event number `n`, unless its thread already holds it; true as for [`Self::apply`].
    pub fn hear(&mut self, n: u64, event: Event) -> bool {
        if matches!(event, Event::Resync) {
            self.heard.clear();
            for detail in self.details.values_mut() {
                detail.at = 0;
            }
        }
        if let Some(thread) = inside(&event) {
            let known = self.details.get(thread).is_some_and(|d| n <= d.at);
            if self.heard.len() == HEARD {
                self.heard.pop_front();
            }
            self.heard.push_back((n, event.clone()));
            if known {
                if let Event::Thread { thread } = event {
                    upsert(&mut self.snapshot.threads, *thread, |a, b| a.id == b.id);
                }
                return false;
            }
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
                upsert(&mut self.snapshot.threads, *thread, |a, b| a.id == b.id);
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
            Event::Queue { thread, queued } => {
                self.change(&thread, |detail| detail.queued = queued);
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

    /// The groups that still have something open, by name.
    #[must_use]
    pub fn groups(&self) -> Vec<String> {
        let open = self.snapshot.threads.iter().filter(|t| !t.settled && !t.archived);
        let names: std::collections::BTreeSet<&String> = open.filter_map(|t| t.group.as_ref()).collect();
        names.into_iter().cloned().collect()
    }

    fn waits(&self, thread: &str) -> bool {
        let asks = |t: &Thread| t.task && t.status == crate::Status::Approval && t.parent.as_deref() == Some(thread);
        self.snapshot.threads.iter().any(asks)
    }

    /// The threads that match `query`, in `project` when one is given, sorted into the sidebar's sections.
    #[must_use]
    pub fn sections(&self, query: &str, project: Option<&str>) -> Sections {
        let query = query.trim().to_lowercase();
        let hit = |t: &&Thread| {
            let named = self
                .project_of(t)
                .is_some_and(|p| p.name.to_lowercase().contains(&query));
            let branch = t.branch.as_ref().is_some_and(|b| b.to_lowercase().contains(&query));
            !t.archived
                && t.parent.is_none()
                && (project.is_none() || t.project.as_deref() == project)
                && (query.is_empty() || t.title.to_lowercase().contains(&query) || named || branch)
        };
        let mut all: Vec<&Thread> = self.snapshot.threads.iter().filter(hit).collect();
        crate::shelf::arrange(&mut all);
        let mut out = Sections::default();
        for thread in all {
            let mut thread = thread.clone();
            if self.waits(&thread.id) {
                thread.status = crate::Status::Approval;
            }
            let held = thread.status == crate::Status::Approval;
            let list = if thread.snoozed.is_some() && !held {
                &mut out.snoozed
            } else if thread.status.busy() && !held && !thread.pinned && thread.group.is_none() {
                &mut out.working
            } else if thread.settled && !held {
                &mut out.settled
            } else {
                &mut out.open
            };
            list.push(thread);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Status;

    fn thread(id: &str, status: Status, updated: u64) -> Thread {
        Thread {
            id: id.into(),
            title: id.into(),
            status,
            updated,
            ..Thread::default()
        }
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
        store.open(Detail {
            thread: thread("t", Status::Working, 0),
            items: vec![Item { id: 1, at: 0, body }],
            at: 2,
            ..Detail::default()
        });
        store.hear(2, said("b"));
        store.hear(4, said("d"));
        let body = Body::Assistant { text: "abcd".into() };
        assert_eq!(store.details["t"].items, [Item { id: 1, at: 0, body }]);
    }

    #[test]
    fn the_list_hears_what_the_open_thread_holds_already() {
        let mut store = Store::default();
        store.snapshot.threads = vec![thread("t", Status::Starting, 1)];
        store.open(Detail {
            thread: thread("t", Status::Idle, 3),
            at: 3,
            ..Detail::default()
        });
        for (n, status) in [(2, Status::Working), (3, Status::Idle)] {
            let thread = Box::new(thread("t", status, n));
            store.hear(n, Event::Thread { thread });
            assert_eq!(store.details["t"].thread.status, Status::Idle);
        }
        assert_eq!(store.thread("t").unwrap().status, Status::Idle);
    }

    #[test]
    fn the_list_shows_what_an_opened_thread_knows_and_what_came_later() {
        let mut store = Store::default();
        store.snapshot.threads = vec![thread("t", Status::Starting, 1)];
        let told = |status, updated| Event::Thread {
            thread: Box::new(thread("t", status, updated)),
        };
        let known = |status, at| Detail {
            thread: thread("t", status, at),
            at,
            ..Detail::default()
        };
        store.open(known(Status::Idle, 38));
        store.hear(38, told(Status::Idle, 38));
        assert_eq!(store.snapshot.threads[0].status, Status::Idle);
        store.hear(39, told(Status::Working, 39));
        store.open(known(Status::Idle, 38));
        assert_eq!(store.snapshot.threads[0].status, Status::Working);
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
        store.open(Detail {
            thread: thread("t", Status::Idle, 0),
            terminals: vec!["one".into(), "short".into()],
            at: 1,
            ..Detail::default()
        });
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
}
