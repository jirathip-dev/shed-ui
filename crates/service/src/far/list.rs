use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use reqwest::StatusCode;
use shed_ui_core::place::{parted, within};
use shed_ui_core::{Contact, Elsewhere, Event, FOREVER, Named, Status, There, Thread};

use super::shown::{About, Line, PATIENCE, Sheet, Want};
use super::{Computer, client};
use crate::hub::{Hub, World};
use crate::now;

/// Under which name the threads of the linked computers are saved.
pub const KEY: &str = "there";
const LIMIT: u64 = 15;
const SILENT: u64 = 60;
const SOON: u64 = 15;
const TRIES: u32 = 2;
const LATER: u64 = 2 * 60;
const SELDOM: u64 = 10 * 60;
const SAVED: u64 = 30;
const EVEN: u64 = 10;

#[derive(Debug, Clone, Default)]
struct Page {
    born: u64,
    token: String,
    off: bool,
    next: Option<u64>,
    earliest: u64,
    known: BTreeMap<String, String>,
    asking: BTreeMap<String, u64>,
    seen: BTreeMap<String, BTreeSet<u64>>,
    about: About,
    places: BTreeMap<String, String>,
    projects: Vec<Named>,
    misses: u32,
}

/// The pages of all linked computers, and since when something of them is not saved.
#[derive(Default)]
pub struct Pages {
    all: Mutex<BTreeMap<String, Page>>,
    unsaved: Mutex<Option<u64>>,
}

enum No {
    Down,
    Old,
    Ended,
}

fn held<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Page {
    fn new(of: &Computer) -> Self {
        static BORN: AtomicU64 = AtomicU64::new(1);
        Self {
            born: BORN.fetch_add(1, Ordering::Relaxed),
            token: of.token.clone(),
            off: of.off,
            next: Some(0),
            ..Self::default()
        }
    }

    fn after(&self, of: &Computer) -> Self {
        Self {
            seen: self.seen.clone(),
            ..Self::new(of)
        }
    }

    fn failed(mut self, of: &Computer, no: &No, at: u64) -> Self {
        match no {
            No::Down => {
                self.misses += 1;
                self.earliest = at + SOON;
                self
            }
            No::Old | No::Ended => Self {
                born: self.born,
                earliest: at + SELDOM,
                ..self.after(of)
            },
        }
    }

    fn is_of(&self, of: &Computer) -> bool {
        self.token == of.token && self.off == of.off
    }
}

impl Pages {
    fn take(&self, of: &Computer, now: u64) -> bool {
        let mut all = held(&self.all);
        let page = all.entry(of.id.clone()).or_insert_with(|| Page::new(of));
        if !page.is_of(of) {
            *page = page.after(of);
        }
        page.next.take_if(|at| *at <= now).is_some()
    }

    fn rest(&self, of: &Computer, until: u64) {
        let mut all = held(&self.all);
        if let Some(page) = all.get_mut(&of.id).filter(|p| p.is_of(of)) {
            page.next = Some(until);
        }
    }

    /// Ask a computer for its whole list again, with nothing taken as known. What an earlier question still brings does not count.
    pub fn anew(&self, of: &Computer) {
        let mut all = held(&self.all);
        let page = all.get(&of.id).map_or_else(|| Page::new(of), |was| was.after(of));
        all.insert(of.id.clone(), page);
    }

    fn follow(&self, linked: &[Computer]) {
        held(&self.all).retain(|id, page| linked.iter().any(|c| c.id == *id && page.is_of(c)));
    }

    /// Bring the next request forward only as far as the last failure allows.
    pub fn hurry(&self) {
        for page in held(&self.all).values_mut() {
            page.next = page.next.map(|next| next.min(page.earliest));
        }
    }

    fn page(&self, of: &Computer) -> Page {
        let page = held(&self.all).get(&of.id).filter(|p| p.is_of(of)).cloned();
        page.unwrap_or_else(|| Page::new(of))
    }

    fn is_newest(&self, of: &Computer, page: u64) -> bool {
        held(&self.all)
            .get(&of.id)
            .is_none_or(|p| p.is_of(of) && p.born == page)
    }

    fn turn(&self, of: &Computer, new: Page) {
        self.turn_with_news(of, new, &mut []);
    }

    fn turn_with_news(&self, of: &Computer, mut new: Page, news: &mut [(Thread, Thread)]) {
        let mut all = held(&self.all);
        let page = all.entry(of.id.clone()).or_insert_with(|| new.clone());
        if !page.is_of(of) || page.born != new.born {
            return;
        }
        for (was, thread) in news {
            let asks = new.asking.get(&thread.id).filter(|_| thread.status == Status::Approval);
            if let Some((number, seen)) = asks.zip(page.seen.get(&thread.id)) {
                if seen.contains(number) {
                    was.status = Status::Approval;
                } else {
                    (was.status, thread.stood) = (Status::Working, Some(now()));
                }
            }
        }
        for (id, number) in &new.asking {
            new.seen.entry(id.clone()).or_default().insert(*number);
        }
        *page = Page { next: page.next, ..new };
    }
}

impl Computer {
    pub(super) fn asks_like(&self, other: &Self) -> bool {
        self.token == other.token && self.off == other.off
    }

    pub(super) fn takes_us(&self) -> bool {
        !matches!(self.listed(&Want::default()), Err(No::Ended))
    }

    fn listed(&self, want: &Want) -> Result<Sheet, No> {
        let client = client(Duration::from_secs(want.wait + LIMIT)).map_err(|_| No::Down)?;
        let asked = client.post(format!("{}/outside/list", self.url)).json(want);
        let answer = self.by_hand(asked).send().map_err(|_| No::Down)?;
        match answer.status() {
            StatusCode::OK => answer.json().map_err(|_| No::Down),
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => Err(No::Old),
            StatusCode::UNAUTHORIZED => Err(No::Ended),
            _ => Err(No::Down),
        }
    }

    fn named(&self, thread: &str) -> String {
        format!("far/{}/{thread}", self.id)
    }

    fn row(&self, line: Line, page: &Page, shift: i64) -> Option<Thread> {
        let mut thread: Thread = serde_json::from_value(line.thread).ok()?;
        let id = self.named(&line.id);
        let project = thread.project.as_deref().map(|p| {
            let (root, part) = parted(p);
            let root = page.places.get(root).cloned().unwrap_or_else(|| self.named(root));
            within(&root, part.as_deref())
        });
        shifted(&mut thread, shift);
        Some(Thread {
            elsewhere: Some(Elsewhere {
                computer: self.id.clone(),
                name: self.name.clone(),
                page: id.clone(),
                asleep: None,
                may: line.may,
                answers: line.answers,
                stays: line.stays,
            }),
            id,
            project,
            ..thread
        })
    }
}

fn shifted(thread: &mut Thread, by: i64) {
    let limit = thread.limit.as_mut();
    let [limit, resets, resume] = limit.map_or([None, None, None], |l| {
        [Some(&mut l.since), l.resets.as_mut(), l.resume.as_mut()]
    });
    let runs = thread.runs.as_mut().map(|r| &mut r.since);
    let some = [
        thread.working_since.as_mut(),
        thread.stood.as_mut(),
        thread.unsent.as_mut(),
        thread.finished.as_mut(),
        thread.merged.as_mut(),
        thread.snoozed.as_mut().filter(|at| **at != FOREVER),
        limit,
        resets,
        resume,
        runs,
    ];
    for at in some
        .into_iter()
        .flatten()
        .chain([&mut thread.created, &mut thread.updated])
    {
        *at = at.saturating_add_signed(by);
    }
    if let Some(rank) = &mut thread.rank {
        *rank = rank.saturating_add_signed(by.saturating_mul(1_000_000));
    }
}

fn apart(there: u64, here: u64) -> i64 {
    if there.abs_diff(here) < EVEN {
        return 0;
    }
    let signed = |at: u64| i64::try_from(at).unwrap_or_default();
    signed(here) - signed(there)
}

impl World {
    /// The linked computers with their threads, for the apps.
    pub fn others(&self) -> Vec<There> {
        self.there.values().cloned().collect()
    }

    fn note_there(
        &mut self,
        new: There,
        gone: &[String],
        following: bool,
        emit: &dyn Fn(Event),
    ) -> Vec<(Thread, Thread)> {
        let there = self.there.entry(new.id.clone()).or_default();
        let recent = following && there.contact == Contact::Online && new.since.saturating_sub(there.since) <= LATER;
        let known = |t: &Thread| {
            let first = || (recent && t.status == Status::Approval).then(Thread::default);
            there.threads.iter().find(|o| o.id == t.id).cloned().or_else(first)
        };
        let was: Vec<(Thread, Thread)> = new
            .threads
            .iter()
            .filter_map(|t| Some((known(t)?, t.clone())))
            .collect();
        let before = There {
            threads: Vec::new(),
            since: 0,
            ..there.clone()
        };
        let after = There {
            threads: Vec::new(),
            since: 0,
            ..new.clone()
        };
        let tells = before != after || !new.threads.is_empty() || !gone.is_empty();
        there.take(new.clone(), gone);
        if tells {
            emit(Event::There {
                there: Box::new(new),
                gone: gone.to_vec(),
            });
        }
        was
    }
}

impl Hub {
    fn shared_with(&self, there: &Computer, about: &About) -> (BTreeMap<String, String>, Vec<Named>) {
        let own = self.world().projects.clone();
        let own = own.into_iter().filter(|p| !p.archived);
        let own: Vec<(String, String)> = own.filter_map(|p| Some((self.repos.of(&p.path)?, p.id))).collect();
        let (mut places, mut projects) = (BTreeMap::new(), Vec::new());
        for place in &about.projects {
            let same = |(repo, _): &&(String, String)| Some(repo) == place.repo.as_ref();
            let id = own
                .iter()
                .find(same)
                .map_or_else(|| there.named(&place.id), |(_, id)| id.clone());
            places.insert(place.id.clone(), id.clone());
            projects.push(Named {
                id,
                name: place.name.clone(),
            });
        }
        (places, projects)
    }

    fn hears_list(&self, there: &Computer, mut page: Page, sheet: Sheet) {
        let following = !page.about.mark.is_empty();
        page.misses = 0;
        page.earliest = 0;
        if let Some(about) = &sheet.about {
            page.about.clone_from(about);
        }
        let (places, projects) = self.shared_with(there, &page.about);
        let anew = places != page.places && !page.known.is_empty();
        (page.places, page.projects) = (places, projects);
        let shift = apart(sheet.now, now());
        for id in &sheet.gone {
            page.known.remove(id);
        }
        for line in &sheet.lines {
            page.known.insert(line.id.clone(), line.mark.clone());
            let id = there.named(&line.id);
            if let Some(number) = line.asking {
                page.asking.insert(id, number);
            } else {
                page.asking.remove(&id);
            }
        }
        let rows = sheet.lines.into_iter().filter_map(|line| there.row(line, &page, shift));
        let new = There {
            id: there.id.clone(),
            name: there.name.clone(),
            contact: Contact::Online,
            since: now(),
            threads: rows.collect(),
            projects: page.projects.clone(),
            more: sheet.more,
        };
        let open: BTreeSet<String> = page.known.keys().map(|id| there.named(id)).collect();
        page.asking.retain(|id, _| open.contains(id));
        page.seen.retain(|id, _| open.contains(id));
        let phones = page.about.phones.clone();
        let news = {
            let mut world = self.world();
            if !world.still_links(there) || !self.pages.is_newest(there, page.born) {
                return;
            }
            let known = world.there.get(&there.id).map_or(&[][..], |t| &t.threads);
            let gone = known.iter().map(|t| t.id.clone()).filter(|id| !open.contains(id));
            let gone: Vec<String> = gone.collect();
            let mut news = world.note_there(new, &gone, following, &|e| self.emit(e));
            if anew {
                page.known.clear();
            }
            self.pages.turn_with_news(there, page, &mut news);
            news
        };
        if self.push_there(&there.name, &phones, &news) {
            *held(&self.pages.unsaved) = Some(0);
        }
        held(&self.pages.unsaved).get_or_insert_with(now);
    }

    fn hears_no_list(&self, there: &Computer, page: Page, no: &No) -> u64 {
        let at = now();
        let page = page.failed(there, no, at);
        let (misses, born, earliest) = (page.misses, page.born, page.earliest);
        self.pages.turn(there, page);
        let mut world = self.world();
        if !world.still_links(there) || !self.pages.is_newest(there, born) {
            return now() + LATER;
        }
        let known = world.there.get(&there.id).cloned().unwrap_or_default();
        let (contact, next) = match no {
            No::Down if misses < TRIES || at < known.since + SILENT => return earliest,
            No::Down => (Contact::Asleep, at + LATER),
            No::Old => (Contact::Old, earliest),
            No::Ended => (Contact::Ended, earliest),
        };
        let all = known.threads.iter().map(|t| t.id.clone());
        let gone: Vec<String> = all.filter(|_| contact != Contact::Asleep).collect();
        let new = There {
            id: there.id.clone(),
            name: there.name.clone(),
            contact,
            since: if known.since == 0 { now() } else { known.since },
            threads: Vec::new(),
            ..known
        };
        world.note_there(new, &gone, false, &|e| self.emit(e));
        drop(world);
        *held(&self.pages.unsaved) = Some(0);
        next
    }

    /// Ask a linked computer what is new in its list, and wait up to `wait` seconds for it. Returns when to ask again.
    pub fn look_at_list(&self, computer: &str, wait: u64) -> u64 {
        let Some(there) = self.computers().into_iter().find(|c| c.id == computer) else {
            return now() + LATER;
        };
        let page = self.pages.page(&there);
        let asks = Want {
            wait,
            known: page.known.clone(),
            about: page.about.mark.clone(),
            of: Vec::new(),
        };
        match there.listed(&asks) {
            Ok(sheet) => {
                self.hears_list(&there, page, sheet);
                now()
            }
            Err(no) => self.hears_no_list(&there, page, &no),
        }
    }

    /// The marks of the phones that hear of each of these threads from its own computer, as that says now. Without an answer of each there are none, since a phone hears rather twice than never.
    pub fn alerted_by(&self, threads: &[(String, String)]) -> Vec<String> {
        let linked = self.computers();
        let phones = |(id, thread): &(String, String)| {
            let there = linked.iter().find(|c| c.id == *id)?;
            let page = self.pages.page(there);
            let asks = Want {
                known: page.known,
                about: page.about.mark,
                of: vec![thread.clone()],
                ..Want::default()
            };
            there.listed(&asks).ok().map(|sheet| sheet.told)
        };
        let Some(all) = threads.iter().map(phones).collect::<Option<Vec<_>>>() else {
            return Vec::new();
        };
        let first = all.first().cloned().unwrap_or_default();
        first
            .into_iter()
            .filter(|m| all.iter().all(|p| p.contains(m)))
            .collect()
    }

    /// Whether what the person does here counts on that computer like their own hand, as it said last.
    pub fn answers_there(&self, there: &Computer) -> bool {
        self.pages.page(there).about.hand
    }

    fn save_lists(&self, now: u64) {
        let due = held(&self.pages.unsaved).take_if(|since| now >= *since + SAVED);
        let Some(since) = due else { return };
        let saved = {
            let world = self.world();
            world.db.set(KEY, &world.there)
        };
        if saved.is_err() {
            held(&self.pages.unsaved).get_or_insert(since);
        }
    }

    /// Keep the lists of all linked computers up to date, each at its own pace.
    pub fn mind_lists(self: &Arc<Self>) {
        let linked = self.computers();
        self.pages.follow(&linked);
        for computer in linked {
            if !self.pages.take(&computer, now()) {
                continue;
            }
            let hub = Arc::clone(self);
            std::thread::spawn(move || {
                let next = hub.look_at_list(&computer.id, PATIENCE);
                hub.pages.rest(&computer, next);
            });
        }
        self.save_lists(now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linked(token: &str) -> Computer {
        let json = serde_json::json!({"id": "a", "name": "Air", "url": "", "level": "ask", "token": token});
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn app_connections_never_shorten_the_wait_for_an_old_or_ended_link() {
        for no in [No::Old, No::Ended] {
            let (pages, a) = (Pages::default(), linked("one"));
            assert!(pages.take(&a, 10));
            pages.turn(&a, pages.page(&a).failed(&a, &no, 10));
            pages.rest(&a, 10 + SELDOM);
            for at in 11..10 + SELDOM {
                pages.hurry();
                assert!(!pages.take(&a, at));
            }
            assert!(pages.take(&a, 10 + SELDOM));
        }
    }

    #[test]
    fn repeated_connections_can_wake_a_sleeping_computer_only_once_per_short_wait() {
        let (pages, a) = (Pages::default(), linked("one"));
        assert!(pages.take(&a, 10));
        for at in [10, 10 + SOON, 10 + 2 * SOON] {
            pages.hurry();
            assert!(!pages.take(&a, 10_000), "a request is already in flight");
            pages.turn(&a, pages.page(&a).failed(&a, &No::Down, at));
            pages.rest(&a, at + LATER);
            assert!(!pages.take(&a, at));
            for tick in at..at + SOON {
                pages.hurry();
                assert!(!pages.take(&a, tick));
            }
            assert!(pages.take(&a, at + SOON));
        }
    }

    #[test]
    fn a_new_link_starts_anew_and_a_question_of_the_old_one_changes_nothing() {
        let (pages, old, new) = (Pages::default(), linked("one"), linked("two"));
        let knows = |of: &Computer| Page {
            known: BTreeMap::from([("t".to_owned(), "mark".to_owned())]),
            ..pages.page(of)
        };
        assert!(pages.take(&old, 10));
        pages.turn(&old, knows(&old));
        assert!(pages.take(&new, 10), "the old question is still under way");
        pages.turn(&old, knows(&old));
        pages.rest(&old, 9_000);
        assert!(pages.page(&new).known.is_empty() && !pages.take(&new, 10_000));
        pages.turn(&new, knows(&new));
        assert_eq!(pages.page(&new).known.len(), 1);
        let late = knows(&new);
        pages.anew(&new);
        pages.turn(&new, late);
        assert!(pages.page(&new).known.is_empty() && pages.take(&new, 10_000));
        pages.follow(&[]);
        assert!(pages.page(&new).known.is_empty());
    }

    #[test]
    fn times_of_a_computer_with_another_clock_are_put_right() {
        let mut thread = Thread {
            created: 100,
            updated: 200,
            stood: Some(150),
            rank: Some(200_000_000),
            snoozed: Some(FOREVER),
            ..Thread::default()
        };
        shifted(&mut thread, apart(1_000, 1_060));
        assert_eq!((thread.created, thread.updated, thread.stood), (160, 260, Some(210)));
        assert_eq!((thread.rank, thread.finished), (Some(260_000_000), None));
        assert_eq!(thread.snoozed, Some(FOREVER));
        assert_eq!((apart(1_000, 1_009), apart(1_060, 1_000)), (0, -60));
    }
}
