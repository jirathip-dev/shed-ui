use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;

use shed_client::proto::{EventKind, Phase, SteerOutcome};
use shed_ui_core::{Body, Contact, Detail, Event, Item, Named, Project, Status, Thread, folders};

use crate::control::{KEY, Ledger};
use crate::db::{Change, Db, Record, astray};
use crate::fold::{self, Fold};
use crate::hub::{Live, World};
use crate::{Error, fail, left, now};

impl Live {
    /// Every thread as it was saved.
    pub fn all(db: &mut Db) -> Result<BTreeMap<String, Self>, Error> {
        let mut records = db.records()?;
        db.learn_crews(&mut records)?;
        let live = |record: Record| {
            let live = Self {
                record,
                ..Self::default()
            };
            (live.record.thread.id.clone(), live)
        };
        Ok(records.into_iter().map(live).collect())
    }
}

impl World {
    /// Everything as it was saved.
    pub fn opened(db: Db, threads: BTreeMap<String, Live>, ledger: Ledger) -> Result<Self, Error> {
        let mut projects = db.projects()?;
        folders::line_up(&mut projects);
        let mut world = Self {
            projects,
            defaults: db.get("defaults")?.unwrap_or_default(),
            seq: db.get("seq")?.unwrap_or(0),
            troubles: db.get(crate::trouble::KEY)?.unwrap_or_default(),
            there: db.get(crate::far::LISTED)?.unwrap_or_default(),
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
        for saved in world.there.values_mut() {
            if saved.contact == Contact::Online {
                saved.contact = Contact::Asleep;
            }
            saved.tie();
        }
        world.recover()?;
        world.hide_skills();
        Ok(world)
    }

    /// Put right where the service stopped in the middle of something. Each thread is saved with the news in that.
    pub fn recover(&mut self) -> Result<(), Error> {
        let ids: Vec<String> = self.threads.keys().cloned().collect();
        let late = crate::gone::Late::read(&self.db)?;
        for id in ids {
            let cards = late.of(&self.db, &id)?;
            let mut record = self.live(&id)?.record.clone();
            let was = record.thread.clone();
            let unlinked = crate::gone::unlink_trackers(&mut record.thread);
            let alone = !record.thread.archived && self.is_left(&record.thread);
            if alone {
                record.thread.stand_alone();
            }
            let named = record.name_prompts();
            let out = record.recovered();
            let lost = !self.ledger.in_charge(&id) && record.drop_reports();
            if let Some(out) = out.as_ref().filter(|o| lost && o.prompt.reports()) {
                record.thread.error = Some(astray(out.text.is_some()).into());
            }
            let gone: Vec<u64> = out.iter().map(|o| o.item).collect();
            let new = named | unlinked | alone | !cards.is_empty() | out.is_some() | lost;
            if record.older_holds() | record.cut_short() | record.unanswered() | new {
                let mut ledger = self.ledger.clone();
                record.line_up(&was, now());
                self.notice(&was, &mut record).into_iter().for_each(|l| ledger.add(l));
                ledger.sees(&was, &mut record.thread);
                let change = Change {
                    record: &record,
                    items: &cards,
                    gone: &gone,
                };
                self.write(&[change], ledger)?;
            }
            let mut live = Live::again(record);
            live.record.thread.control = self.ledger.in_charge(&id);
            self.threads.insert(id, live);
        }
        late.settled(&self.db)?;
        self.follow_links().ok();
        Ok(())
    }

    /// Save threads and what is kept for the control thread, all or nothing. Nothing else writes the latter.
    pub fn write(&mut self, changes: &[Change<'_>], ledger: Ledger) -> Result<(), Error> {
        let new = self.unwritten || ledger != self.ledger;
        let kept = new.then(|| serde_json::to_string(&ledger)).transpose()?;
        self.db.write(changes, kept.map(|json| (KEY, json)))?;
        (self.ledger, self.unwritten) = (ledger, false);
        Ok(())
    }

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

    /// Whether the thread above it is gone or put away, so that no list shows this one.
    pub fn is_left(&self, thread: &Thread) -> bool {
        let above = thread.parent.as_ref().map(|p| self.thread(p));
        above.is_some_and(|above| above.map_or(true, |t| t.archived))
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
            if live.record.start.is_some() {
                live.bring_in(&mut items);
            }
            let record = &live.record;
            let since = record.thread.working_since.filter(|_| record.end.is_none());
            let mut fold = Fold::new(items, since);
            if let Some(turns) = record.turns {
                fold.in_turns(turns);
            }
            fold.sent = record.joining.iter().find(|j| j.next).map(|j| j.text.clone());
            let doubt = record
                .doubt
                .as_ref()
                .filter(|o| o.stays() && !o.past && record.out.is_none());
            if let Some(out) = doubt.filter(|_| fold.sent.is_none()) {
                fold.awaits(out.text.clone(), out.item);
            }
            if let Some(out) = live.record.out.as_ref().filter(|o| o.handed) {
                fold.awaits(out.text.clone(), out.item);
            }
            (live.fold, live.heard) = (Some(fold), live.record.seq);
            self.catch_up().ok();
        }
        self.live(id)?
            .fold
            .as_mut()
            .ok_or_else(|| Error("That thread is gone".into()))
    }

    pub fn detail(&mut self, id: &str) -> Result<Detail, Error> {
        self.catch_up().ok();
        self.live(id)?.look_again();
        let items = self
            .fold(id)?
            .items
            .iter()
            .cloned()
            .map(crate::gone::readable)
            .collect();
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
            keys: live.record.keys(),
            at: 0,
        })
    }

    /// Change a thread, save it and tell every client.
    pub fn edit(&mut self, id: &str, emit: &dyn Fn(Event), change: impl FnOnce(&mut Record)) -> Result<Thread, Error> {
        self.keep(id, change)?;
        if self.look(id, now()) {
            self.note(id, |_| {})?;
        }
        let thread = self.thread(id)?.clone();
        emit(Event::Thread {
            thread: Box::new(thread.clone()),
        });
        Ok(thread)
    }

    /// Change a thread and save it, without a word to the clients.
    pub fn keep(&mut self, id: &str, change: impl FnOnce(&mut Record)) -> Result<(), Error> {
        self.keep_with(id, change, |_| ())
    }

    /// The same together with a change of what is kept for the control thread.
    pub fn keep_with(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Record),
        rule: impl FnOnce(&mut Ledger),
    ) -> Result<(), Error> {
        let mut record = self.live(id)?.record.clone();
        change(&mut record);
        self.store_with(id, record, &[], rule)
    }

    /// Save a thread as `record`, with the entries that changed. When the disk refuses, nothing changes here either.
    pub fn store(&mut self, id: &str, record: Record, items: &[Item]) -> Result<(), Error> {
        self.store_with(id, record, items, |_| ())
    }

    /// The same together with a change of what is kept for the control thread.
    pub fn store_with(
        &mut self,
        id: &str,
        mut record: Record,
        items: &[Item],
        rule: impl FnOnce(&mut Ledger),
    ) -> Result<(), Error> {
        self.catch_up()?;
        let mut ledger = self.ledger.clone();
        rule(&mut ledger);
        self.lined_up(id, &mut record, &mut ledger)?;
        let change = Change {
            record: &record,
            items,
            gone: &[],
        };
        self.write(&[change], ledger)?;
        self.saved(id, record)
    }

    fn lined_up(&mut self, id: &str, record: &mut Record, ledger: &mut Ledger) -> Result<(), Error> {
        let live = self.live(id)?;
        let (was, fresh) = (live.record.thread.clone(), live.fresh.clone());
        record.line_up(&was, now());
        ledger.sees(&was, &mut record.thread);
        let news = self.notice(&was, record);
        fresh.into_iter().chain(news).for_each(|l| ledger.add(l));
        Ok(())
    }

    fn saved(&mut self, id: &str, record: Record) -> Result<(), Error> {
        let live = self.live(id)?;
        live.record = record;
        live.fresh.clear();
        Ok(())
    }

    /// Change several threads and save them in one go. When the disk refuses, none of them changes.
    pub fn store_all(&mut self, ids: &[String], change: impl Fn(&mut Record)) -> Result<(), Error> {
        self.catch_up()?;
        let (mut ledger, mut records) = (self.ledger.clone(), Vec::new());
        for id in ids {
            let mut record = self.live(id)?.record.clone();
            change(&mut record);
            self.lined_up(id, &mut record, &mut ledger)?;
            records.push(record);
        }
        let changes: Vec<Change<'_>> = records.iter().map(Change::of).collect();
        self.write(&changes, ledger)?;
        ids.iter()
            .zip(records)
            .try_for_each(|(id, record)| self.saved(id, record))
    }

    /// Save what the disk refused before, so that nothing newer is ever saved without it.
    pub fn catch_up(&mut self) -> Result<(), Error> {
        self.flush().map_err(|(_, why)| why)
    }

    fn flush(&mut self) -> Result<(), (String, Error)> {
        let owing = self.threads.iter().filter(|(_, l)| l.dirty);
        let ids: Vec<String> = owing.map(|(id, _)| id.clone()).collect();
        for id in ids {
            let Some(mut live) = self.threads.remove(&id) else {
                continue;
            };
            let mut ledger = self.ledger.clone();
            live.fresh.iter().for_each(|line| ledger.add(line.clone()));
            let change = Change {
                record: &live.record,
                items: &live.unsaved,
                gone: &live.gone,
            };
            let done = self.write(&[change], ledger);
            if done.is_ok() {
                live.fresh.clear();
                (live.unsaved, live.gone, live.dirty) = (Vec::new(), Vec::new(), false);
            }
            self.threads.insert(id.clone(), live);
            done.map_err(|why| (id, why))?;
        }
        if self.unwritten {
            let ledger = self.ledger.clone();
            self.write(&[], ledger).map_err(|why| (String::new(), why))?;
        }
        Ok(())
    }

    /// Change a thread for something that happened already. What the disk refuses is saved later.
    pub fn note(&mut self, id: &str, change: impl FnOnce(&mut Record)) -> Result<(), Error> {
        let live = self.live(id)?;
        let was = live.record.thread.clone();
        change(&mut live.record);
        live.record.line_up(&was, now());
        live.dirty = true;
        self.notice_on(id, &was);
        self.catch_up().ok();
        Ok(())
    }

    /// Remember how far shed's events were taken.
    pub fn save_seq(&mut self) -> Result<(), Error> {
        self.catch_up()?;
        self.db.set("seq", &self.seq)
    }

    /// Add an entry to a thread's timeline, save it and tell every client.
    pub fn say(&mut self, id: &str, emit: &dyn Fn(Event), body: Body) -> Result<u64, Error> {
        let fold::Change::Item(item) = self.fold(id)?.add(now(), body) else {
            return fail("no item");
        };
        let (at, record) = (item.id, self.live(id)?.record.clone());
        if let Err(e) = self.store(id, record, std::slice::from_ref(&item)) {
            self.fold(id)?.take_off(at);
            return Err(e);
        }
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

    /// Fold one shed event in. Returns whether the turn it ends lets a waiting prompt go. An event that fails has to come again.
    pub fn take(
        &mut self,
        id: &str,
        seq: u64,
        kind: &EventKind,
        replay: bool,
        emit: &mut dyn FnMut(Event),
    ) -> Result<bool, Error> {
        let new = self.threads.get(id).is_some_and(|l| seq > l.record.seq.max(l.heard));
        if !new {
            return Ok(false);
        }
        self.fold(id)?;
        let live = self.live(id)?;
        if replay {
            live.record.seq = seq;
            return Ok(false);
        }
        let ends = matches!(
            kind,
            EventKind::Reply { .. } | EventKind::Exited { .. } | EventKind::Killed
        );
        if live.outlived(kind) && ends {
            if over(kind) {
                live.missed = Some(kind.clone());
            }
            live.pass(seq);
            return Ok(false);
        }
        live.heard = seq;
        let early = live.record.thread.status == Status::Starting && matches!(kind, EventKind::Killed);
        if early && !live.record.asked.is_empty() {
            let emit = RefCell::new(emit);
            self.stopped(id, &|e| (*emit.borrow_mut())(e))?;
            return Ok(false);
        }
        Ok(self.absorb(id, kind, emit))
    }

    /// Whether the agent has the prompt of this turn and did not finish it.
    pub fn at_work(&self, id: &str, turn: u64) -> bool {
        let live = self.threads.get(id);
        live.is_some_and(|l| l.turn == turn && l.record.thread.status.busy() && !l.coming())
    }

    /// End a turn whose agent is gone. No number of shed's events is used up for it.
    pub fn bury(&mut self, id: &str, turn: u64, kind: &EventKind, emit: &mut dyn FnMut(Event)) -> Result<bool, Error> {
        if !self.at_work(id, turn) {
            return Ok(false);
        }
        self.fold(id)?;
        let known = self.threads.get_mut(id).and_then(|live| {
            live.buried = true;
            live.missed.clone().filter(|_| live.lost_early())
        });
        Ok(self.absorb(id, known.as_ref().unwrap_or(kind), emit))
    }

    fn absorb(&mut self, id: &str, kind: &EventKind, emit: &mut dyn FnMut(Event)) -> bool {
        if let Some(prompt) = heard(kind) {
            self.takes_off(id, prompt);
        }
        let spared = self.spared_by(id, kind);
        let Some(live) = self.threads.get_mut(id) else {
            return false;
        };
        let kind = live.record.meant(kind);
        let (before, modes) = (live.record.thread.clone(), live.modes.clone());
        let mut items: Vec<Item> = Vec::new();
        let mut next = false;
        if let Some(prompt) = heard(kind) {
            live.recognise(id, prompt, &mut items, emit);
        }
        live.signs += u64::from(signs(kind));
        live.record.loading = loads(kind).unwrap_or(live.record.loading);
        if matches!(kind, EventKind::Killed) && !live.record.asked.is_empty() {
            live.why = Some(live.why_stopped());
        }
        if over(kind) {
            live.lose(id, &mut items, emit);
        }
        let Some(fold) = live.fold.as_mut() else { return false };
        let changes = fold.apply(kind, now());
        live.record.left.turns = Some(fold.turns());
        for change in changes {
            next |= live.change(id, change, &mut items, emit);
        }
        if let Some(spared) = &spared {
            live.sure |= left::lists(kind);
            live.record.hears_left(kind, spared, now());
            next |= left::answers(kind) && live.record.goes_itself();
        }
        live.hush(&before);
        live.record.line_up_left();
        live.record.thread.asks = live.question();
        let turn = matches!(kind, EventKind::Turn { .. });
        self.follow(id, &items, (&before, turn), now(), emit);
        let Some(live) = self.threads.get_mut(id) else {
            return next;
        };
        let modes = (live.modes != modes).then(|| live.modes.clone());
        if live.record.thread != before {
            emit(Event::Thread {
                thread: Box::new(live.record.thread.clone()),
            });
        }
        if let Some(turns) = live.fold.as_ref().filter(|f| !f.growing()).map(Fold::turns) {
            live.record.turns = Some(turns);
            live.record.seq = live.record.seq.max(live.heard);
            live.owe(items);
            self.flush_or_say(emit);
        }
        self.look_above(&before, now(), emit);
        if modes.is_some_and(|m| self.learn_modes(&before.agent, &m)) {
            emit(Event::Agents {
                agents: self.agents.clone(),
            });
        }
        next
    }

    fn flush_or_say(&mut self, emit: &mut dyn FnMut(Event)) {
        if let Err((unsaved, why)) = self.flush()
            && let Ok(shown) = self.thread(&unsaved).cloned()
        {
            emit(Event::Thread {
                thread: Box::new(Thread {
                    error: Some(why.0),
                    ..shown
                }),
            });
        }
    }

    /// The highest number of shed's events that any thread has taken.
    pub fn known_to(&self) -> u64 {
        let all = self.threads.values().map(|l| l.record.seq.max(l.heard));
        all.max().unwrap_or(0)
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

const fn over(kind: &EventKind) -> bool {
    matches!(kind, EventKind::Exited { .. } | EventKind::Killed)
}

fn loads(kind: &EventKind) -> Option<bool> {
    match kind {
        EventKind::Phase { phase, .. } if *phase == Phase::Spawned => Some(true),
        EventKind::Phase { phase, .. } if *phase == Phase::Ready => Some(false),
        EventKind::Turn { .. } => Some(false),
        _ => None,
    }
}

const fn signs(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Phase { .. }
            | EventKind::Account { .. }
            | EventKind::Session(_)
            | EventKind::Turn { .. }
            | EventKind::Reply { .. }
            | EventKind::Steer { .. }
    )
}

fn heard(kind: &EventKind) -> Option<&str> {
    match kind {
        EventKind::Turn { prompt, .. } => Some(prompt),
        EventKind::Steer { prompt, outcome, .. } if *outcome != SteerOutcome::Failed => Some(prompt),
        _ => None,
    }
}
