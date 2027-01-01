use std::sync::Arc;
use std::time::{Duration, Instant};

use shed_client::proto::{EventKind, EventsParams, LsParams, ReadParams, SessionsLsParams, TerminalInfo};
use shed_client::{Calls as _, Streamed};
use shed_ui_core::{Agent, Event, Named, Thread};

use crate::db::Record;
use crate::early::Start;
use crate::hub::{Hub, Live, SOURCE};
use crate::pages::accounts::signed_out;
use crate::{Error, fail, icons};

/// The label that ties a shed terminal to its thread.
pub const THREAD: &str = "shed-ui-thread";
/// The label of a thread's plain shells.
pub const SHELL: &str = "shed-ui-shell";
const ADOPT_LIMIT: usize = 500;
const SILENCE: Duration = Duration::from_millis(500);
const PATIENCE: Duration = Duration::from_secs(5);

impl Hub {
    /// Follow shed for as long as the service runs.
    pub fn follow(self: Arc<Self>) {
        let hub = Arc::clone(&self);
        std::thread::spawn(move || {
            loop {
                hub.draw_icons().ok();
                std::thread::sleep(Duration::from_mins(1));
            }
        });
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
            self.end_questions().ok();
            self.sweep_guides();
            self.sweep_writing();
            let mut from = None;
            loop {
                let ended = self.session(&mut from);
                self.world().hears = false;
                if let Err(e) = ended {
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

    fn session(self: &Arc<Self>, from: &mut Option<u64>) -> Result<(), Error> {
        let shed = self.shed();
        let hello = shed.hello()?;
        self.refresh_agents()?;
        let since = self.world().resume_from();
        let since = from.map_or(since, |from| since.map(|s| s.min(from)).or(Some(from)));
        *from = since;
        self.adopt()?;
        self.reconcile(since)?;
        let known = self.world().known_to();
        from.take_if(|from| *from >= known);
        self.send_left();
        let live = shed.timeout(None);
        let events = live.events(&EventsParams {
            since,
            ..EventsParams::default()
        })?;
        self.hears_again(hello.version);
        self.emit(Event::Resync);
        for item in events {
            match item {
                Streamed::Item(event) => {
                    self.on_event(&event)?;
                    from.take_if(|_| event.seq >= known);
                    let mut world = self.world();
                    world.seq = world.seq.max(event.seq);
                    if event.seq.is_multiple_of(64) {
                        world.save_seq()?;
                    }
                }
                Streamed::Reset(seq) => {
                    *from = None;
                    self.catch_up(seq)?;
                }
                Streamed::Lagged(_) => break,
                Streamed::Quiet | Streamed::Skipped(_) => {}
            }
        }
        self.world().save_seq()
    }

    fn hears_again(&self, version: String) {
        let mut world = self.world();
        (world.shed, world.hears) = (Some(version), true);
        world
            .threads
            .values_mut()
            .for_each(|l| (l.signs, l.sure) = (l.signs + 1, false));
    }

    fn on_event(self: &Arc<Self>, event: &shed_client::proto::Event) -> Result<(), Error> {
        let Some(thread) = event.labels.get(THREAD) else {
            return Ok(());
        };
        if event.labels.contains_key(SHELL) {
            if matches!(event.kind, EventKind::Exited { .. } | EventKind::Killed) {
                self.shell_closed(&event.name);
            }
            return Ok(());
        }
        self.take(thread, event.seq, &event.kind, event.replay)
    }

    fn catch_up(self: &Arc<Self>, lost: u64) -> Result<(), Error> {
        let shed = self.shed();
        let mut world = self.world();
        world.seq = world.seq.min(lost);
        for live in world.threads.values_mut() {
            (live.record.seq, live.heard) = (live.record.seq.min(lost), live.heard.min(lost));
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
                self.take(&id, logged.seq, &logged.kind, false)?;
            }
        }
        Ok(())
    }

    fn hear_out(self: &Arc<Self>, since: Option<u64>, gone: &[(String, u64)]) -> Result<(), Error> {
        let begun = Instant::now();
        let events = self.shed().events(&EventsParams {
            since,
            ..EventsParams::default()
        })?;
        let ours = |of: Option<&String>| gone.iter().any(|(id, _)| Some(id) == of);
        for item in events.tick(SILENCE) {
            match item {
                Streamed::Item(event) if ours(event.labels.get(THREAD)) => self.on_event(&event)?,
                Streamed::Item(_) | Streamed::Skipped(_) => {}
                Streamed::Reset(_) | Streamed::Quiet => return Ok(()),
                Streamed::Lagged(_) => break,
            }
            if begun.elapsed() > PATIENCE {
                return Ok(());
            }
        }
        fail("shed did not say to the end what happened meanwhile")
    }

    fn running_now(&self) -> Result<Vec<TerminalInfo>, Error> {
        let mut all = self.shed().ls(&LsParams::default())?;
        all.retain(|t| t.exit.is_none() && t.labels.contains_key(THREAD));
        Ok(all)
    }

    fn bury_gone(self: &Arc<Self>, since: Option<u64>, mut gone: Vec<(String, u64)>) -> Result<(), Error> {
        if gone.is_empty() {
            return Ok(());
        }
        self.hear_out(since, &gone)?;
        gone.retain(|(id, turn)| self.world().at_work(id, *turn));
        let running = self.running_now()?;
        for (id, turn) in gone {
            let own = |t: &TerminalInfo| t.labels.get(THREAD) == Some(&id) && !t.labels.contains_key(SHELL);
            if !running.iter().any(own) {
                self.bury(&id, turn)?;
            }
        }
        Ok(())
    }

    fn reconcile(self: &Arc<Self>, since: Option<u64>) -> Result<(), Error> {
        let running = self.running_now()?;
        let mut world = self.world();
        let (mut dead, mut open, mut more) = (Vec::new(), Vec::new(), Vec::new());
        for (id, live) in &mut world.threads {
            let same = |t: &&TerminalInfo| t.labels.get(THREAD) == Some(id);
            live.shells = running
                .iter()
                .filter(same)
                .filter(|t| t.labels.contains_key(SHELL))
                .map(|t| t.name.clone())
                .collect();
            let own = running.iter().filter(same).find(|t| t.name == live.record.terminal);
            if let Some(session) = own.and_then(|t| t.session.as_ref()) {
                live.learn(session);
                if live.record.has_more(session) {
                    more.push(id.clone());
                }
                open.push((id.clone(), session.questions.clone()));
            }
            if own.is_none() && live.record.thread.status.busy() {
                dead.push((id.clone(), live.turn));
            }
        }
        for id in &more {
            world.note(id, |r| r.may_full = true)?;
            world.says_barred(id, &|e| self.emit(e)).ok();
        }
        drop(world);
        for id in more {
            let hub = Arc::clone(self);
            std::thread::spawn(move || hub.takes_late(&id));
        }
        for (id, questions) in open {
            self.line_up_questions(&id, &questions)?;
        }
        self.bury_gone(since, dead)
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
            let record = Record {
                terminal: format!("ui-{id}"),
                thread,
                start: s.transcript.as_deref().map(Start::of),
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
        let accounts = shed.accounts(None).unwrap_or_default();
        let given = shed.agents()?;
        let named: Vec<Option<String>> = given.iter().map(|a| a.icon.clone()).collect();
        let mut agents: Vec<Agent> = given
            .into_iter()
            .map(|a| {
                let listed = seen.iter().filter(|s| s.agent == a.id && s.account == "default");
                let any = seen.iter().filter(|s| s.agent == a.id);
                let models = listed
                    .chain(any)
                    .find(|s| !s.models.is_empty())
                    .map(|s| s.models.clone());
                let named = |[id, name]: [String; 2]| Named { id, name };
                let signed_out = signed_out(&a, &accounts);
                let given = a.provider.as_ref().map_or_default(|p| p.efforts.clone());
                Agent {
                    name: a.name.unwrap_or_else(|| a.id.clone()),
                    installed: a.installed.is_some(),
                    models: models.unwrap_or_default().into_iter().map(named).collect(),
                    efforts: given,
                    modes: Vec::new(),
                    signed_out,
                    icon: None,
                    id: a.id,
                }
            })
            .collect();
        let mut world = self.world();
        let mut kept = world.known_modes()?;
        let icons = icons::kept(&world.db);
        for (agent, from) in agents.iter_mut().zip(named) {
            agent.icon = icons.of(&agent.id, from.as_deref());
            agent.modes = kept.remove(&agent.id).unwrap_or_default();
        }
        if world.agents != agents {
            world.agents.clone_from(&agents);
            self.emit(Event::Agents { agents });
        }
        Ok(())
    }
}
