use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use shed_client::Shed;
use shed_client::proto::{AcpSession, EventKind};
use shed_ui_core::{
    Agent, Body, Defaults, Detail, Device, Event, Item, Limit, Named, Project, Screen, Snapshot, Status, Thread,
    folders,
};
use tokio::sync::broadcast;

use crate::auth::{LOCAL, Pairing, hash, local_token};
use crate::config::Config;
use crate::db::{DATABASE, Db, Held, Record};
use crate::fold::{Change, Fold};
use crate::own::{Ask, Asked};
use crate::{Error, fail, moment, now};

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
    pub asks: Vec<Ask>,
    /// The websites its agent may use.
    pub sites: BTreeSet<String>,
    pub modes: Vec<Named>,
    pub mode: Option<String>,
    pub commands: Vec<Named>,
    /// The skills its agent does without.
    pub hidden: BTreeSet<String>,
    pub shells: Vec<String>,
    /// The user stopped the turn, so nothing held goes out when it ends.
    pub halted: bool,
}

pub struct World {
    pub db: Db,
    pub projects: Vec<Project>,
    pub threads: BTreeMap<String, Live>,
    pub agents: Vec<Agent>,
    pub defaults: Defaults,
    pub shed: Option<String>,
    pub screens: BTreeMap<String, Screen>,
    /// The devices that watch each terminal.
    pub watchers: BTreeMap<String, BTreeSet<String>>,
    /// The last shed event taken.
    pub seq: u64,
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
    pub(crate) runs: crate::flows::Desk,
    asked: Mutex<BTreeMap<String, Asked>>,
    pub(crate) guides: crate::guide::Runs,
    pub(crate) lines: crate::relay::Lines,
    pub(crate) desk: crate::oauth::Desk,
    pub(crate) looks: crate::review::Looks,
    pub(crate) health: crate::health::Health,
    pub(crate) spent: crate::spent::Ledger,
    pub(crate) vault: crate::vault::Vault,
    pub(crate) gate: crate::outside::Gate,
    pub(crate) chrome: crate::chrome::Desk,
    pub(crate) sizes: crate::device::Sizes,
    pub(crate) films: crate::device::Films,
}

impl Hub {
    pub fn open(config: Config) -> Result<Arc<Self>, Error> {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::create_dir_all(&config.data)?;
        std::fs::set_permissions(&config.data, std::fs::Permissions::from_mode(0o700))?;
        let db = Db::open(&config.data.join(DATABASE))?;
        let local = hash(&local_token(&config.data.join("token"))?);
        let threads = db
            .records()?
            .into_iter()
            .map(|record| (record.thread.id.clone(), Live::again(record)))
            .collect();
        let mut projects = db.projects()?;
        folders::line_up(&mut projects);
        let mut world = World {
            projects,
            defaults: db.get("defaults")?.unwrap_or_default(),
            seq: db.get("seq")?.unwrap_or(0),
            db,
            threads,
            agents: Vec::new(),
            shed: None,
            screens: BTreeMap::new(),
            watchers: BTreeMap::new(),
        };
        world.hide_skills();
        let (events, _) = broadcast::channel(4_096);
        Ok(Arc::new(Self {
            health: crate::health::Health::new(&config.data),
            spent: crate::spent::Ledger::new(&config.data)?,
            config,
            pairing: Pairing::default(),
            pulls: Mutex::default(),
            world: Mutex::new(world),
            events,
            told: Mutex::default(),
            local,
            runs: crate::flows::Desk::default(),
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

    pub fn watches(&self, device: &str, terminal: &str) -> bool {
        self.world().watchers.get(terminal).is_some_and(|w| w.contains(device))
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
            host: host(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            shed: world.shed.clone(),
            projects: world.projects.clone(),
            threads: world.threads.values().map(|l| l.record.thread.clone()).collect(),
            agents: world.agents.clone(),
            defaults: world.defaults.clone(),
            strains: self.health.strains(),
            fleet: crate::far::fleet(&world),
        }
    }

    /// Take one shed event for a thread.
    pub fn take(self: &Arc<Self>, id: &str, seq: u64, kind: &EventKind, replay: bool) {
        let mut world = self.world();
        let next = world.take(id, seq, kind, replay, &mut |e| self.emit(e));
        drop(world);
        let ended = matches!(
            kind,
            EventKind::Reply { .. } | EventKind::Exited { .. } | EventKind::Killed
        );
        if next.is_some() || ended {
            let (hub, id) = (Arc::clone(self), id.to_owned());
            std::thread::spawn(move || {
                let waits = next.is_none();
                if let Some(held) = next {
                    hub.send(&id, &held.text, held.files).ok();
                }
                hub.step_runs();
                if waits {
                    hub.learn_limit(&id);
                    hub.suggest(&id);
                }
            });
        }
    }
}

pub fn host() -> String {
    let out = std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "ComputerName"])
        .output();
    let name = out
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    name.filter(|n| !n.is_empty())
        .unwrap_or_else(|| "This computer".to_owned())
}

impl Live {
    fn again(mut record: Record) -> Self {
        let thread = &mut record.thread;
        if thread.status == Status::Approval && record.approval.is_none() {
            thread.status = Status::Working;
        }
        Self {
            record,
            ..Self::default()
        }
    }

    fn change(&mut self, id: &str, change: Change, items: &mut Vec<Item>, emit: &mut dyn FnMut(Event)) -> Option<Held> {
        let mut next = None;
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
            Change::Approval(approval) => {
                if approval.is_some() {
                    (thread.status, thread.snoozed) = (Status::Approval, None);
                    thread.rise(moment());
                }
                if self.record.approval != approval {
                    self.record.approval = approval;
                    emit(self.asked(id));
                }
            }
            Change::Working => {
                (thread.status, thread.working_since) = (Status::Working, Some(now()));
                (thread.updated, thread.settled, thread.error) = (now(), false, None);
            }
            Change::Resumed => {
                if thread.status == Status::Approval && !self.asks.iter().any(Ask::blocks) {
                    thread.status = Status::Working;
                }
            }
            Change::Ended { failed, limited } => next = self.ended(id, failed, limited, emit),
            Change::Session(s) => {
                self.adopt(&s);
                emit(self.offers(id));
            }
            Change::Mode(mode) => {
                self.mode = Some(mode);
                emit(self.offers(id));
            }
            Change::Usage(usage) => (thread.used, thread.window) = (usage.used, usage.size),
        }
        next
    }

    fn ended(&mut self, id: &str, failed: bool, limited: bool, emit: &mut dyn FnMut(Event)) -> Option<Held> {
        let thread = &mut self.record.thread;
        let mut next = None;
        if thread.status.busy() {
            (thread.unread, thread.updated, thread.snoozed) = (true, now(), None);
            thread.rise(moment());
            let go = !std::mem::take(&mut self.halted) && !limited && !self.record.held.is_empty();
            next = go.then(|| self.record.held.remove(0));
            thread.limit = limited.then(|| Limit {
                since: now(),
                ..Limit::default()
            });
            if !limited {
                self.record.resumed = 0;
            }
        }
        thread.status = if failed { Status::Failed } else { Status::Idle };
        thread.working_since = None;
        let count = self.asks.len();
        self.asks.retain(|a| !a.blocks());
        if self.asks.len() < count {
            emit(self.asked(id));
        }
        next
    }

    fn hush(&mut self, before: &Thread) {
        let thread = &mut self.record.thread;
        if !before.status.busy() || thread.status.busy() || !std::mem::take(&mut self.record.quiet) {
            return;
        }
        let kept = thread.pinned || thread.watched || before.snoozed.is_some() || !self.record.held.is_empty();
        let silent = self.fold.as_ref().is_some_and(Fold::silent);
        if silent && !kept && thread.status == Status::Idle {
            (thread.settled, thread.unread) = (true, false);
        }
    }

    fn asked(&self, id: &str) -> Event {
        Event::Approval {
            thread: id.to_owned(),
            approval: self.waiting(),
        }
    }

    /// Forget what the agent offered, before another one takes its place.
    pub fn forget_offers(&mut self) {
        (self.modes, self.mode, self.commands) = (Vec::new(), None, Vec::new());
    }

    pub fn offers(&self, id: &str) -> Event {
        Event::Offers {
            thread: id.to_owned(),
            modes: self.modes.clone(),
            mode: self.mode.clone(),
            commands: self.offered(),
        }
    }

    fn offered(&self) -> Vec<Named> {
        let hidden = |c: &Named| c.id.strip_prefix('$').is_some_and(|n| self.hidden.contains(n));
        self.commands.iter().filter(|c| !hidden(c)).cloned().collect()
    }

    fn adopt(&mut self, s: &AcpSession) {
        let thread = &mut self.record.thread;
        thread.session = Some(s.id.clone()).filter(|i| !i.is_empty()).or(thread.session.take());
        thread.model = s.model.clone().or(thread.model.take());
        thread.effort = s.effort.clone().or(thread.effort.take());
        let named = |[id, name, ..]: &[String; 3]| Named {
            id: id.clone(),
            name: name.clone(),
        };
        self.modes = s.modes.iter().map(named).collect();
        self.commands = s.commands.iter().map(named).collect();
        self.mode = s.mode.clone().or(self.mode.take());
    }
}

impl World {
    pub fn live(&mut self, id: &str) -> Result<&mut Live, Error> {
        self.threads
            .get_mut(id)
            .ok_or_else(|| Error("That thread is gone".into()))
    }

    pub fn thread(&self, id: &str) -> Result<&Thread, Error> {
        self.threads
            .get(id)
            .map(|l| &l.record.thread)
            .ok_or_else(|| Error("That thread is gone".into()))
    }

    pub fn project(&self, id: &str) -> Result<&Project, Error> {
        self.projects
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| Error("That project is gone".into()))
    }

    /// The values of a project as they were written down.
    pub fn values_of(&self, project: Option<&str>) -> Result<BTreeMap<String, String>, Error> {
        let Some(project) = project else {
            return Ok(BTreeMap::new());
        };
        Ok(self.db.get(&format!("values/{project}"))?.unwrap_or_default())
    }

    /// Never offer a session as a thread of its own again.
    pub fn hide(&self, session: Option<String>) -> Result<(), Error> {
        let Some(session) = session else { return Ok(()) };
        let mut hidden: Vec<String> = self.db.get("hidden")?.unwrap_or_default();
        hidden.push(session);
        self.db.set("hidden", &hidden)
    }

    /// The most specific project that holds `path`.
    pub fn project_at(&self, path: &Path) -> Option<String> {
        let holds = |p: &&Project| path.starts_with(&p.path);
        self.projects
            .iter()
            .filter(holds)
            .max_by_key(|p| p.path.len())
            .map(|p| p.id.clone())
    }

    /// The thread's timeline, read from disk on first use.
    pub fn fold(&mut self, id: &str) -> Result<&mut Fold, Error> {
        if self.threads.get(id).is_some_and(|l| l.fold.is_none()) {
            let mut items = self.db.items(id)?;
            let live = self.live(id)?;
            if items.is_empty()
                && let Some(file) = &live.record.transcript
            {
                items = import(Path::new(file), live.record.thread.updated);
            }
            live.fold = Some(Fold::new(items, live.record.thread.working_since));
        }
        self.live(id)?
            .fold
            .as_mut()
            .ok_or_else(|| Error("That thread is gone".into()))
    }

    pub fn detail(&mut self, id: &str) -> Result<Detail, Error> {
        let items = self.fold(id)?.items.clone();
        let live = self.live(id)?;
        Ok(Detail {
            thread: live.record.thread.clone(),
            items,
            approval: live.waiting(),
            modes: live.modes.clone(),
            mode: live.mode.clone(),
            commands: live.offered(),
            terminals: live.shells.clone(),
            queued: live.record.queued(),
            at: 0,
        })
    }

    /// Change a thread, save it and tell every client.
    pub fn edit(&mut self, id: &str, emit: &dyn Fn(Event), change: impl FnOnce(&mut Record)) -> Result<Thread, Error> {
        let live = self.live(id)?;
        change(&mut live.record);
        let record = live.record.clone();
        self.db.save(&record, &[])?;
        emit(Event::Thread {
            thread: Box::new(record.thread.clone()),
        });
        Ok(record.thread)
    }

    /// Add an entry to a thread's timeline, save it and tell every client.
    pub fn say(&mut self, id: &str, emit: &dyn Fn(Event), body: Body) -> Result<u64, Error> {
        let Change::Item(item) = self.fold(id)?.add(now(), body) else {
            return fail("no item");
        };
        let record = self.live(id)?.record.clone();
        self.db.save(&record, std::slice::from_ref(&item))?;
        let at = item.id;
        emit(Event::Item {
            thread: id.to_owned(),
            item,
        });
        Ok(at)
    }

    /// The modes each agent offered last.
    pub fn known_modes(&self) -> Result<BTreeMap<String, Vec<Named>>, Error> {
        Ok(self.db.get("modes")?.unwrap_or_default())
    }

    fn learn_modes(&mut self, id: &str, modes: &[Named]) -> bool {
        let mut known = self.known_modes().unwrap_or_default();
        if modes.is_empty() || known.get(id).is_some_and(|k| k == modes) {
            return false;
        }
        for agent in self.agents.iter_mut().filter(|a| a.id == id) {
            agent.modes = modes.to_vec();
        }
        known.insert(id.to_owned(), modes.to_vec());
        self.db.set("modes", &known).is_ok()
    }

    /// Fold one shed event in. Returns the next held prompt when the turn it ends lets one go.
    pub fn take(
        &mut self,
        id: &str,
        seq: u64,
        kind: &EventKind,
        replay: bool,
        emit: &mut dyn FnMut(Event),
    ) -> Option<Held> {
        self.fold(id).ok()?;
        let live = self.threads.get_mut(id)?;
        if seq <= live.record.seq {
            return None;
        }
        if replay {
            live.record.seq = seq;
            return None;
        }
        let fold = live.fold.as_mut()?;
        let before = live.record.thread.clone();
        let modes = live.modes.clone();
        let mut items: Vec<Item> = Vec::new();
        let mut next = None;
        for change in fold.apply(kind, now()) {
            next = live.change(id, change, &mut items, emit).or(next);
        }
        let modes = (live.modes != modes).then(|| live.modes.clone());
        live.hush(&before);
        if live.record.thread != before {
            emit(Event::Thread {
                thread: Box::new(live.record.thread.clone()),
            });
        }
        if next.is_some() {
            emit(Event::Queue {
                thread: id.to_owned(),
                queued: live.record.queued(),
            });
        }
        if live.fold.as_ref().is_some_and(|f| !f.growing()) {
            live.record.seq = seq;
            let record = live.record.clone();
            if let Err(e) = self.db.save(&record, &items) {
                emit(Event::Thread {
                    thread: Box::new(Thread {
                        error: Some(e.0),
                        ..record.thread
                    }),
                });
            }
        }
        if modes.is_some_and(|m| self.learn_modes(&before.agent, &m)) {
            emit(Event::Agents {
                agents: self.agents.clone(),
            });
        }
        next
    }

    /// Where to take up shed's events again after a restart: before any message that was still growing.
    pub fn resume_from(&self) -> Option<u64> {
        let last = self.threads.values().map(|l| l.record.seq).chain([self.seq]).max();
        let busy = self
            .threads
            .values()
            .filter(|l| l.record.thread.status.busy())
            .map(|l| l.record.seq);
        busy.chain(last.filter(|s| *s > 0)).min()
    }
}

fn import(file: &Path, at: u64) -> Vec<Item> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let mut fold = Fold::new(Vec::new(), None);
    for line in text.lines() {
        if let Ok(kind) = serde_json::from_str::<EventKind>(line) {
            fold.apply(&kind, at);
        }
    }
    fold.items
}
