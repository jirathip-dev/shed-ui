use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use shed_client::proto::{EventKind, EventsParams, LsParams, ReadParams, SessionsLsParams};
use shed_client::{Calls as _, Streamed};
use shed_ui_core::{Agent, Event, Named, Status, Thread};

use crate::db::Record;
use crate::health::Level;
use crate::hub::{Hub, Live, SOURCE};
use crate::{Error, now};

/// The label that ties a shed terminal to its thread.
pub const THREAD: &str = "shed-ui-thread";
/// The label of a thread's plain shells.
pub const SHELL: &str = "shed-ui-shell";
const ADOPT_LIMIT: usize = 500;

impl Hub {
    /// Follow shed for as long as the service runs.
    pub fn follow(self: Arc<Self>) {
        let hub = Arc::clone(&self);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_mins(1));
                hub.refresh_agents().ok();
            }
        });
        let hub = Arc::clone(&self);
        std::thread::spawn(move || hub.mind_tidings());
        let hub = Arc::clone(&self);
        std::thread::spawn(move || hub.mind_pushes());
        std::thread::spawn(move || {
            self.offer_letters();
            self.end_questions().ok();
            self.sweep_guides();
            self.sweep_writing();
            loop {
                if let Err(e) = self.session() {
                    let was = self.world().shed.take();
                    if was.is_some() {
                        self.emit(Event::Resync);
                    }
                    drop(e);
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
    }

    fn session(self: &Arc<Self>) -> Result<(), Error> {
        let shed = self.shed();
        let hello = shed.hello()?;
        self.refresh_agents()?;
        self.adopt()?;
        self.reconcile()?;
        self.world().shed = Some(hello.version);
        self.emit(Event::Resync);
        let since = self.world().resume_from();
        let live = shed.timeout(None);
        for item in live.events(&EventsParams {
            since,
            ..EventsParams::default()
        })? {
            match item {
                Streamed::Item(event) => {
                    self.on_event(&event);
                    let mut world = self.world();
                    world.seq = event.seq;
                    if event.seq.is_multiple_of(64) {
                        world.db.set("seq", &event.seq)?;
                    }
                }
                Streamed::Reset(seq) => self.catch_up(seq),
                Streamed::Lagged(_) => break,
                Streamed::Quiet | Streamed::Skipped(_) => {}
            }
        }
        let world = self.world();
        world.db.set("seq", &world.seq)
    }

    fn on_event(self: &Arc<Self>, event: &shed_client::proto::Event) {
        let Some(thread) = event.labels.get(THREAD) else { return };
        if event.labels.contains_key(SHELL) {
            if matches!(event.kind, EventKind::Exited { .. } | EventKind::Killed) {
                self.shell_closed(&event.name);
            }
            return;
        }
        self.take(thread, event.seq, &event.kind, event.replay);
    }

    fn catch_up(self: &Arc<Self>, lost: u64) {
        let shed = self.shed();
        let mut world = self.world();
        for live in world.threads.values_mut() {
            live.record.seq = live.record.seq.min(lost);
        }
        let threads: Vec<(String, String)> = world
            .threads
            .iter()
            .filter(|(_, l)| l.record.thread.status.busy())
            .map(|(id, l)| (id.clone(), l.record.terminal.clone()))
            .collect();
        drop(world);
        for (id, name) in threads {
            let params = ReadParams {
                name,
                events: true,
                n: Some(2_000),
                ..ReadParams::default()
            };
            let Ok(read) = shed.read(&params) else { continue };
            for logged in read.events.iter().filter(|e| e.seq <= lost) {
                self.take(&id, logged.seq, &logged.kind, false);
            }
        }
    }

    fn reconcile(self: &Arc<Self>) -> Result<(), Error> {
        let labels = BTreeMap::new();
        let running = self.shed().ls(&LsParams {
            labels,
            ..LsParams::default()
        })?;
        let mut world = self.world();
        let (mut dead, mut open) = (Vec::new(), Vec::new());
        for (id, live) in &mut world.threads {
            let same = |t: &&shed_client::proto::TerminalInfo| t.labels.get(THREAD) == Some(id) && t.exit.is_none();
            live.shells = running
                .iter()
                .filter(same)
                .filter(|t| t.labels.contains_key(SHELL))
                .map(|t| t.name.clone())
                .collect();
            let own = running.iter().filter(same).find(|t| t.name == live.record.terminal);
            if let Some(session) = own.and_then(|t| t.session.as_ref()) {
                open.push((id.clone(), session.questions.clone()));
            }
            if own.is_none() && live.record.thread.status.busy() {
                dead.push((id.clone(), live.record.seq));
            }
        }
        drop(world);
        for (id, questions) in open {
            self.line_up_questions(&id, &questions)?;
        }
        for (id, seq) in dead {
            self.take(&id, seq + 1, &EventKind::Killed, false);
        }
        Ok(())
    }

    fn adopt(self: &Arc<Self>) -> Result<(), Error> {
        let sessions = self.shed().sessions_ls(&SessionsLsParams::default())?;
        let mut world = self.world();
        let hidden: Vec<String> = world.db.get("hidden")?.unwrap_or_default();
        for s in sessions.into_iter().filter(|s| s.turns > 0).take(ADOPT_LIMIT) {
            let ours = s.source.as_deref() == Some(SOURCE) || s.labels.contains_key(THREAD);
            let known = world
                .threads
                .values()
                .any(|l| l.record.thread.session.as_ref() == Some(&s.id));
            if ours || known || hidden.contains(&s.id) {
                continue;
            }
            let id = crate::auth::new_id()?;
            let title = if s.title.trim().is_empty() {
                "Earlier session".to_owned()
            } else {
                s.title
            };
            let thread = Thread {
                id: id.clone(),
                project: world.project_at(&s.cwd),
                title,
                agent: s.agent,
                cwd: s.cwd.display().to_string(),
                created: s.updated,
                updated: s.updated,
                settled: true,
                session: Some(s.id),
                ..Thread::default()
            };
            let transcript = s.transcript.map(|p| p.display().to_string());
            let record = Record {
                terminal: format!("ui-{id}"),
                thread,
                transcript,
                ..Record::default()
            };
            world.db.save(&record, &[])?;
            world.threads.insert(
                id,
                Live {
                    record,
                    ..Live::default()
                },
            );
        }
        Ok(())
    }

    pub fn refresh_agents(&self) -> Result<(), Error> {
        let shed = self.shed();
        let seen = shed.models(&shed_client::proto::ModelsParams::default())?;
        let mut agents: Vec<Agent> = shed
            .agents()?
            .into_iter()
            .map(|a| {
                let listed = seen.iter().filter(|s| s.agent == a.id && s.account == "default");
                let any = seen.iter().filter(|s| s.agent == a.id);
                let models = listed
                    .chain(any)
                    .find(|s| !s.models.is_empty())
                    .map(|s| s.models.clone());
                let named = |[id, name]: [String; 2]| Named { id, name };
                let given = a.provider.as_ref().map_or_default(|p| p.efforts.clone());
                Agent {
                    name: a.name.unwrap_or_else(|| a.id.clone()),
                    installed: a.installed.is_some(),
                    models: models.unwrap_or_default().into_iter().map(named).collect(),
                    efforts: given,
                    modes: Vec::new(),
                    id: a.id,
                }
            })
            .collect();
        let mut world = self.world();
        let mut kept = world.known_modes()?;
        for agent in &mut agents {
            agent.modes = kept.remove(&agent.id).unwrap_or_default();
        }
        if world.agents != agents {
            world.agents.clone_from(&agents);
            drop(world);
            self.emit(Event::Agents { agents });
        }
        Ok(())
    }

    /// A thread's launch or prompt failed.
    pub fn failed(&self, id: &str, why: &Error) {
        self.health
            .journal
            .write(Level::Bad, &format!("A thread failed: {}", why.0));
        let mut world = self.world();
        let emit = |e| self.emit(e);
        if let Ok(fold) = world.fold(id) {
            (fold.turn_at, fold.sent) = (None, None);
        }
        world
            .edit(id, &emit, |r| {
                r.thread.status = Status::Failed;
                r.thread.error = Some(why.0.clone());
                r.thread.working_since = None;
                r.thread.updated = now();
            })
            .ok();
    }
}
