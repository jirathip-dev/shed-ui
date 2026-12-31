use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use shed_client::Shed;
use shed_client::proto::{EventKind, SteerOutcome};
use shed_ui_core::{
    Agent, Body, Defaults, Device, Event, Item, Limit, Named, Project, Screen, Snapshot, Status, Thread, folders,
};
use tokio::sync::broadcast;

use crate::auth::{LOCAL, Pairing, hash, local_token};
use crate::config::Config;
use crate::db::{DATABASE, Db, End, Joining, Record, astray, new_key};
use crate::fold::{self, Change, Fold};
use crate::health::{BUSY, Health};
use crate::own::{Ask, Asked};
use crate::terminals::App;
use crate::{Error, moment, now};

pub const SOURCE: &str = "shed-ui";

/// Where a new thread works.
pub enum Seat {
    New,
    Pull { number: u64, branch: String, link: String },
    Beside(String),
}

/// A thread with what is only kept in memory.
#[derive(Default)]
pub struct Live {
    pub record: Record,
    pub fold: Option<Fold>,
    /// The note that the start of its conversation is away, once that start came in after all.
    pub found: Option<u64>,
    pub asks: Vec<Ask>,
    /// The websites its agent may use.
    pub sites: BTreeSet<String>,
    pub modes: Vec<Named>,
    pub mode: Option<String>,
    pub commands: Vec<Named>,
    /// The skills its agent does without.
    pub hidden: BTreeSet<String>,
    pub shells: Vec<String>,
    /// Counts its turns and the stops of turns that had not begun, so that work for an earlier one ends itself.
    pub turn: u64,
    /// Lets one turn at a time prepare and start the agent.
    pub launching: Arc<Mutex<()>>,
    /// Lets one at a time make the changes that waited for the end of its turn.
    pub making: Arc<Mutex<()>>,
    /// Lets one at a time tell the running agent its effort and its access.
    pub setting: Arc<Mutex<()>>,
    /// Since when a change that waited fails without a refusal.
    pub tried: Option<u64>,
    /// The messages that the person sends although its agent has more access than they chose, by their first keys.
    pub anyway: BTreeSet<u64>,
    /// The last entry that was to begin a turn and found an agent which may act without asking, although its thread does not say so. None once a message went.
    pub puzzled: Option<u64>,
    /// Held while its agent is told to stop, so that no later turn is stopped instead.
    pub stopping: Arc<Mutex<()>>,
    /// Entries that still have to be saved.
    pub unsaved: Vec<Item>,
    /// Entries that still have to be deleted.
    pub gone: Vec<u64>,
    /// Shed was asked, or said by itself, what its agent left running since the service started.
    pub sure: bool,
    /// Whether the thread itself still has to be saved.
    pub dirty: bool,
    /// The last shed event taken, also while a message still grows.
    pub heard: u64,
    /// Its last turn was ended because its agent is gone, so news of that turn may still come.
    pub buried: bool,
    /// How an agent of it ended while its prompt was still being handed over.
    pub missed: Option<EventKind>,
    /// Counts what its agent's side did that can bring word about an open message.
    pub signs: u64,
    /// The stops of which the answer is still awaited, by the numbers of their marks.
    pub flying: BTreeSet<u64>,
    /// How many messages of a person look for a place, in its turn or in front of its queue.
    pub entering: usize,
    /// What the thread says when messages get lost with its agent.
    pub why: Option<&'static str>,
    /// How long it was silent since, while a message is open after the turn.
    pub silence: Option<crate::calls::Silence>,
    pub trail: crate::deeds::Trail,
    pub ground: crate::ground::Known,
    /// Lines of news about it that still have to be saved, with the change they tell of.
    pub fresh: Vec<crate::control::Line>,
    /// The helpers that read its work right now.
    pub reviewers: BTreeSet<String>,
}

pub struct World {
    pub db: Db,
    pub projects: Vec<Project>,
    pub threads: BTreeMap<String, Live>,
    /// The computers that do not answer, by their ids, and since when; none: the link may not watch there any more.
    pub away: BTreeMap<String, Option<u64>>,
    pub agents: Vec<Agent>,
    pub defaults: Defaults,
    pub shed: Option<String>,
    /// Whether shed's events come in right now.
    pub hears: bool,
    pub screens: BTreeMap<String, Screen>,
    /// Who watches each terminal that the service follows. Nobody does when the set is empty.
    pub watchers: BTreeMap<String, BTreeSet<String>>,
    /// The apps that listen right now.
    pub apps: BTreeMap<String, App>,
    /// The last shed event taken.
    pub seq: u64,
    /// How often an event had a thread looked at for what it does.
    pub looks: u64,
    /// What is kept for the control thread.
    pub ledger: crate::control::Ledger,
    /// Whether that still has to be saved.
    pub unwritten: bool,
    /// What is wrong with the computers.
    pub troubles: crate::trouble::Troubles,
}

/// The service's state and its stream to every client.
pub struct Hub {
    pub config: Config,
    pub(crate) pairing: Pairing,
    pub(crate) pulls: crate::calls::mention::Pulls,
    world: Mutex<World>,
    events: broadcast::Sender<(u64, Event)>,
    told: Mutex<u64>,
    pub(crate) local: String,
    pub(crate) tries: crate::schedule::Tries,
    asked: Mutex<BTreeMap<String, Asked>>,
    pub(crate) guides: crate::guide::Runs,
    pub(crate) lines: crate::relay::Lines,
    pub(crate) desk: crate::oauth::Desk,
    pub(crate) looks: crate::review::Looks,
    pub(crate) health: Health,
    pub(crate) spent: crate::spent::Ledger,
    pub(crate) vault: crate::vault::Vault,
    pub(crate) gate: crate::outside::Gate,
    pub(crate) chrome: crate::chrome::Desk,
    pub(crate) sizes: crate::device::Sizes,
    pub(crate) films: crate::device::Films,
    pub(crate) pushes: crate::push::Desk,
    pub(crate) doing: crate::calls::Doing,
    pub(crate) crew: crate::far::Desk,
    pub(crate) rounds: crate::far::Rounds,
    pub(crate) moving: crate::repos::Moving,
    pub(crate) control: Mutex<crate::control::Desk>,
}

impl Hub {
    pub fn open(config: Config) -> Result<Arc<Self>, Error> {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::create_dir_all(&config.data)?;
        std::fs::set_permissions(&config.data, std::fs::Permissions::from_mode(0o700))?;
        let mut db = Db::open(&config.data.join(DATABASE))?;
        crate::gone::clear(&db)?;
        let local = hash(&local_token(&config.data.join("token"))?);
        let threads = Live::all(&mut db)?;
        let health = Health::new(&config.data, db.get(BUSY)?.unwrap_or_default());
        let ledger = crate::control::Ledger::read_from(&db, &health.journal)?;
        let mut projects = db.projects()?;
        folders::line_up(&mut projects);
        let mut world = World {
            projects,
            defaults: db.get("defaults")?.unwrap_or_default(),
            seq: db.get("seq")?.unwrap_or(0),
            troubles: db.get(crate::trouble::KEY)?.unwrap_or_default(),
            db,
            threads,
            agents: Vec::new(),
            shed: None,
            hears: false,
            screens: BTreeMap::new(),
            watchers: BTreeMap::new(),
            away: BTreeMap::new(),
            apps: BTreeMap::new(),
            looks: 0,
            unwritten: false,
            ledger,
        };
        world.recover()?;
        world.hide_skills();
        let (events, _) = broadcast::channel(4_096);
        Ok(Arc::new(Self {
            health,
            spent: crate::spent::Ledger::new(&config.data)?,
            config,
            pairing: Pairing::default(),
            pulls: Mutex::default(),
            world: Mutex::new(world),
            events,
            told: Mutex::default(),
            local,
            tries: crate::schedule::Tries::default(),
            asked: Mutex::default(),
            guides: Mutex::default(),
            lines: Mutex::default(),
            desk: crate::oauth::Desk::default(),
            looks: crate::review::Looks::default(),
            vault: crate::vault::Vault::default(),
            gate: crate::outside::Gate::default(),
            chrome: crate::chrome::Desk::default(),
            sizes: crate::device::Sizes::default(),
            films: crate::device::Films::default(),
            pushes: crate::push::Desk::default(),
            doing: crate::calls::Doing::default(),
            crew: crate::far::Desk::default(),
            rounds: crate::far::Rounds::default(),
            moving: crate::repos::Moving::default(),
            control: Mutex::default(),
        }))
    }

    pub fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn asked(&self) -> MutexGuard<'_, BTreeMap<String, Asked>> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn shed(&self) -> Shed {
        Shed::at(&self.config.shed).client(SOURCE)
    }

    pub fn emit(&self, event: Event) {
        let mut told = self.told();
        *told += 1;
        self.events.send((*told, event)).ok();
    }

    /// The number of the last event every client was sent.
    pub fn told(&self) -> MutexGuard<'_, u64> {
        self.told.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn listen(&self) -> broadcast::Receiver<(u64, Event)> {
        self.events.subscribe()
    }

    /// The device a token belongs to.
    pub fn device(&self, token: &str) -> Option<String> {
        let hash = hash(token);
        if hash == self.local {
            return Some(LOCAL.to_owned());
        }
        let world = self.world();
        let mut device = world.db.device(&hash).ok()??;
        if now().saturating_sub(device.seen) > 60 {
            device.seen = now();
            world.db.save_device(&hash, &device).ok();
        }
        Some(device.id)
    }

    /// Whether a device may still listen.
    pub fn knows(&self, id: &str) -> bool {
        id == LOCAL
            || self
                .world()
                .db
                .devices()
                .is_ok_and(|all| all.iter().any(|d| d.id == id))
    }

    pub fn watches(&self, by: &str, terminal: &str) -> bool {
        self.world().watchers.get(terminal).is_some_and(|w| w.contains(by))
    }

    pub fn pair(&self, code: &str, name: &str) -> Result<String, Error> {
        self.pairing.redeem(code, now())?;
        let token = crate::auth::new_token()?;
        let device: Device = crate::auth::device(name)?;
        self.world().db.save_device(&hash(&token), &device)?;
        Ok(token)
    }

    pub fn snapshot(&self) -> Snapshot {
        let world = self.world();
        Snapshot {
            host: self.config.called(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            shed: world.shed.clone(),
            projects: world.projects.clone(),
            threads: world.threads.values().map(|l| l.record.thread.clone()).collect(),
            agents: world.agents.clone(),
            defaults: world.defaults.clone(),
            strains: self.health.strains(),
            fleet: crate::far::fleet(&world),
            warnings: world.warnings(),
        }
    }

    /// Take one shed event for a thread. When that fails it was not taken, and has to come again.
    pub fn take(self: &Arc<Self>, id: &str, seq: u64, kind: &EventKind, replay: bool) -> Result<(), Error> {
        let mut world = self.world();
        let busy = |w: &World| w.thread(id).is_ok_and(|t| t.status.busy());
        let ran = busy(&world);
        let next = world.take(id, seq, kind, replay, &mut |e| self.emit(e))?;
        let over = ran && !busy(&world);
        drop(world);
        if matches!(kind, EventKind::Turn { .. }) && self.world().thread(id).is_ok_and(|t| !t.kept.is_empty()) {
            let (hub, id) = (Arc::clone(self), id.to_owned());
            std::thread::spawn(move || hub.takes_late(&id));
        }
        let ended = matches!(
            kind,
            EventKind::Reply { .. } | EventKind::Exited { .. } | EventKind::Killed
        );
        if next || ended || over {
            self.go_further(id, next);
        }
        Ok(())
    }

    /// End a turn whose agent is gone.
    pub fn bury(self: &Arc<Self>, id: &str, turn: u64) -> Result<(), Error> {
        self.bury_as(id, turn, &EventKind::Killed)
    }

    /// End a turn whose agent is gone in the way that `kind` tells.
    pub fn bury_as(self: &Arc<Self>, id: &str, turn: u64, kind: &EventKind) -> Result<(), Error> {
        let next = self.world().bury(id, turn, kind, &mut |e| self.emit(e))?;
        self.go_further(id, next);
        Ok(())
    }

    pub(crate) fn go_further(self: &Arc<Self>, id: &str, next: bool) {
        let (hub, id) = (Arc::clone(self), id.to_owned());
        std::thread::spawn(move || {
            hub.make_kept(&id);
            hub.world().says_barred(&id, &|e| hub.emit(e)).ok();
            if hub.world().stays(&id) {
                return;
            }
            let went = hub.tells_between(&id, now())
                || hub.tells_helpers(&id, now())
                || (next && hub.send_due(&id).unwrap_or(false));
            if !went {
                hub.learn_limit(&id);
                hub.suggest(&id);
            }
        });
    }
}

impl Live {
    pub fn again(mut record: Record) -> Self {
        if record.thread.status == Status::Approval && record.approval.is_none() {
            record.thread.status = record.after_answer();
            record.has_answer(now());
        }
        let thread = record.thread.clone();
        record.line_up(&thread, now());
        Self {
            record,
            ..Self::default()
        }
    }

    /// Pass by the end of an earlier turn, when the prompt of the next one is on its way.
    pub fn pass(&mut self, seq: u64) {
        (self.record.seq, self.heard) = (seq, seq);
        if let Some(grown) = self.fold.as_mut().and_then(Fold::pause) {
            self.owe(vec![grown]);
        }
    }

    /// Whether the end of a turn that shed tells of can only be that of an earlier one.
    pub fn outlived(&mut self, kind: &EventKind) -> bool {
        self.buried &= !matches!(kind, EventKind::Session(_) | EventKind::Turn { .. });
        let status = self.record.thread.status;
        self.coming() || (self.buried && (status == Status::Starting || !status.busy()))
    }

    /// Note that the agent is gone: what it did not answer waits again, for the person to send it.
    pub fn lose(&mut self, id: &str, items: &mut Vec<Item>, emit: &mut dyn FnMut(Event)) {
        self.record.loading = false;
        let lost = std::mem::take(&mut self.record.joining);
        let control = self.record.thread.control;
        let unsure = lost.iter().filter(|j| j.prompt.news.is_none()).map(|j| {
            if j.prompt.reports() && !control {
                return astray(!j.text.is_empty()).to_owned();
            }
            let short = fold::short(&j.prompt.text);
            format!("The agent may not have got \u{201c}{short}\u{201d}. It waits here until you send it again")
        });
        let why = self.why.take().filter(|_| !lost.is_empty()).map(str::to_owned);
        let notes: Vec<String> = why.into_iter().chain(unsure).collect();
        self.turn += u64::from(lost.iter().any(|j| (j.next || j.passed) && !j.handed));
        if lost.iter().any(|j| !j.handed) {
            self.record.strays += 1;
            self.record.terminal = format!("ui-{id}-{}", self.record.strays);
        }
        let Some(fold) = self.fold.as_mut().filter(|_| !notes.is_empty()) else {
            return;
        };
        items.extend(fold.pause());
        for text in notes {
            let Change::Item(item) = fold.add(now(), Body::Note { text }) else {
                return;
            };
            items.push(item.clone());
            emit(Event::Item {
                thread: id.to_owned(),
                item,
            });
        }
        if !lost.is_empty() {
            self.record.wait_again(lost);
            emit(self.waits(id));
        }
    }

    /// Have entries saved with the thread, the newest state of each once.
    pub fn owe(&mut self, items: Vec<Item>) {
        self.unsaved.retain(|old| !items.iter().any(|new| new.id == old.id));
        self.unsaved.extend(items);
        self.dirty = true;
    }

    pub fn change(&mut self, id: &str, change: Change, items: &mut Vec<Item>, emit: &mut dyn FnMut(Event)) -> bool {
        let mut next = false;
        let thread = &mut self.record.thread;
        match change {
            Change::Item(item) => {
                emit(Event::Item {
                    thread: id.to_owned(),
                    item: item.clone(),
                });
                items.push(item);
            }
            Change::Delta(item, text) => emit(Event::Delta {
                thread: id.to_owned(),
                item,
                text,
            }),
            Change::Approval(mut approval) => {
                self.record.request = approval.as_ref().map(|asked| asked.id.clone());
                if let Some(asked) = &mut approval {
                    asked.id = self.record.name_request(&asked.id.clone(), &*asked);
                    if let Some(old) = &self.record.approval {
                        asked.asking = old.asking;
                    }
                    let thread = &mut self.record.thread;
                    (thread.status, thread.snoozed) = (Status::Approval, None);
                    thread.rise(moment());
                }
                if self.record.approval != approval {
                    if let Some(asked) = &mut approval {
                        asked.asking = self.record.next_asking();
                    }
                    self.record.approval = approval;
                    emit(self.asked(id));
                }
            }
            Change::Working => self.works(),
            Change::Resumed => {
                if thread.status == Status::Approval && !self.asks.iter().any(Ask::blocks) {
                    self.record.thread.status = self.record.after_answer();
                }
            }
            Change::Steered { item, outcome } => next = self.steered(id, item, outcome, emit),
            Change::Ended { failed, limited } => next = self.ends(id, End { failed, limited }, emit),
            Change::Session(s) => {
                self.adopt(&s);
                emit(self.offers(id));
            }
            Change::Mode(mode) => {
                self.hear_mode(Some(&mode));
                emit(self.offers(id));
            }
            Change::Question(q) => self.put_question(id, &q, emit),
            Change::Answered(question) => self.drop_question(id, &question, emit),
            Change::Usage(usage) => {
                (thread.used, thread.window) = (usage.used.unwrap_or(thread.used), usage.size.unwrap_or(thread.window));
            }
        }
        next
    }

    fn works(&mut self) {
        self.record.begins();
        if let (Some(fold), Some(next)) = (&mut self.fold, self.record.joining.iter().find(|j| j.next)) {
            fold.sent = Some(next.text.clone());
        }
        let thread = &mut self.record.thread;
        if thread.status != Status::Starting {
            self.record.began = new_key();
        }
        (thread.status, thread.working_since) = (Status::Working, Some(now()));
        (thread.updated, thread.settled, thread.error) = (now(), self.record.left.put_away, None);
    }

    fn steered(&mut self, id: &str, item: u64, outcome: SteerOutcome, emit: &mut dyn FnMut(Event)) -> bool {
        let open = &mut self.record.joining;
        if outcome == SteerOutcome::NewTurn {
            let late = open.iter_mut().filter(|j| j.item == item);
            late.for_each(|j| (j.handed, j.next) = (true, true));
            return false;
        }
        let settled: Vec<Joining> = open.extract_if(.., |j| j.item == item).collect();
        if settled.is_empty() {
            return false;
        }
        if outcome == SteerOutcome::Failed {
            self.record.wait_again(settled);
            emit(self.waits(id));
        }
        self.settled(id, emit)
    }

    /// End a turn that waited for word about its messages, once nothing is open. Returns whether the next prompt goes. Shed is asked again what the agent left running, since what it said in between was for a thread that still worked.
    pub fn settled(&mut self, id: &str, emit: &mut dyn FnMut(Event)) -> bool {
        let end = self.record.end.take_if(|_| self.record.joining.is_empty());
        self.sure &= end.is_none();
        end.is_some_and(|end| self.over(id, end, emit))
    }

    fn ends(&mut self, id: &str, end: End, emit: &mut dyn FnMut(Event)) -> bool {
        let busy = self.record.thread.status.busy();
        if end.failed && self.record.end.is_none() {
            self.record.why = self.fold.as_ref().and_then(Fold::last_note);
        }
        let end = *self.record.end.get_or_insert(end);
        if busy && !self.record.joining.is_empty() {
            self.record.thread.status = Status::Working;
            self.calm(id, emit);
            return false;
        }
        self.record.end = None;
        self.over(id, end, emit)
    }

    fn over(&mut self, id: &str, end: End, emit: &mut dyn FnMut(Event)) -> bool {
        let mut next = false;
        let (free, first) = (self.record.is_free(), self.record.first_free().is_some());
        let thread = &mut self.record.thread;
        if thread.status.busy() {
            (thread.updated, thread.snoozed) = (now(), None);
            thread.rise(moment());
            next = !end.limited && first;
            (self.record.due, self.record.out) = (!end.limited && free, None);
            thread.limit = end.limited.then(|| Limit {
                since: now(),
                resets: self.record.resets,
                ..Limit::default()
            });
            if !end.limited {
                self.record.resumed = 0;
            }
            let whole = !end.failed && !end.limited && self.fold.as_ref().is_some_and(Fold::finished);
            let held = whole && self.record.holds_end(now());
            if !held {
                self.record.left.since = now();
            }
            let thread = &mut self.record.thread;
            let away = self.record.left.put_away && whole;
            thread.settled &= !(self.record.left.put_away && (end.failed || end.limited));
            (thread.finished, thread.unread) = ((whole && !held).then(now), !held && !away);
            self.record.left.put_away &= held;
        }
        let thread = &mut self.record.thread;
        let why = self.record.why.take().filter(|_| end.failed);
        thread.error = thread.error.take().or(why);
        let status = match thread.status {
            _ if end.failed => Status::Failed,
            Status::Failed => Status::Failed,
            _ => Status::Idle,
        };
        if self.record.ends(status, !self.flying.is_empty()) {
            next = false;
        }
        self.calm(id, emit);
        next
    }

    fn calm(&mut self, id: &str, emit: &mut dyn FnMut(Event)) {
        let count = self.asks.len();
        self.asks.retain(|a| !a.blocks());
        self.record.questions.clear();
        if self.asks.len() < count {
            emit(self.asked(id));
        }
    }

    pub fn hush(&mut self, before: &Thread) {
        let silent = self.record.quiet && self.fold.as_ref().is_some_and(Fold::silent);
        self.record.hush(before, silent);
    }
}
