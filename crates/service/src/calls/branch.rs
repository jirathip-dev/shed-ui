use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use shed_client::Calls as _;
use shed_client::proto::{AcpSession, RunParams, TerminalInfo};
use shed_ui_core::call::StartThread;
use shed_ui_core::crew::TOOK_OVER;
use shed_ui_core::{Access, Body, Change, Event, Item, Reply, Thread, fmt};

use crate::db::{Carry, Record, Tip};
use crate::far::Ties;
use crate::hub::{Hub, Live, Seat, World};
use crate::{Error, crew, fail, moment, now};

const SIDE: &str =
    "This is a side question about that conversation. Answer it here and leave the work to the other session.";
const CARRY_LIMIT: usize = 60_000;
/// Why something that needs an idle thread waits.
pub const BUSY: &str = "Stop the agent first";
const READY_SECS: f64 = 120.0;
const FAR_SECS: f64 = 600.0;
const MODES: Duration = Duration::from_secs(20);
const LOOK: Duration = Duration::from_millis(50);

fn knows_modes(session: &AcpSession) -> bool {
    session.capabilities.mode != Some(true) || !session.modes.is_empty()
}

/// Who said an entry of a conversation, and what.
pub fn spoken(body: &Body) -> Option<(&'static str, &String)> {
    match body {
        Body::User { text, .. } => Some(("Me", text)),
        Body::Assistant { text } => Some(("You", text)),
        Body::Tool(tool) if tool.detail.is_empty() => Some(("You used a tool", &tool.title)),
        Body::Tool(tool) => Some(("You used a tool", &tool.detail)),
        _ => None,
    }
}

/// A conversation as the text that starts a new session.
pub fn told(items: &[Item]) -> Option<String> {
    let mut parts = Vec::new();
    let mut room = CARRY_LIMIT;
    for item in items.iter().rev() {
        let Some((who, text)) = spoken(&item.body) else {
            continue;
        };
        let Some(left) = room.checked_sub(text.len()) else {
            break;
        };
        room = left;
        parts.push(format!("{who}: {text}"));
    }
    if parts.is_empty() {
        return None;
    }
    parts.reverse();
    let start = "This is how our conversation went so far. Go on from it; nothing after it happened.";
    Some(format!("{start}\n\n{}\n\nMe, now:", parts.join("\n\n")))
}

fn ended(mut items: Vec<Item>, item: Option<u64>) -> Vec<Item> {
    let end = |i: &Item| matches!(i.body, Body::TurnEnd { .. });
    let last = match item {
        Some(item) => items.iter().find(|i| i.id >= item && end(i)),
        None => items.iter().rfind(|i| end(i)),
    };
    let last = last.map_or(0, |i| i.id);
    items.retain(|i| i.id <= last);
    items
}

fn forked(old: Thread, later: usize) -> Result<Thread, Error> {
    let access = old.next_access();
    let mut agents = old.agents;
    agents.truncate(agents.len().saturating_sub(later));
    let mut thread = Thread {
        id: crate::auth::new_id()?,
        project: old.project,
        title: old.title,
        agent: old.agent,
        model: old.model,
        effort: old.effort,
        access,
        cwd: old.cwd,
        branch: old.branch,
        linked: old.linked,
        parent: old.parent,
        task: old.task,
        created: now(),
        updated: now(),
        rank: Some(moment()),
        agents,
        ..Thread::default()
    };
    thread.sign_on();
    Ok(thread)
}

fn tip(thread: &str, items: &[Item]) -> Option<Tip> {
    let last = items.iter().rfind(|i| matches!(i.body, Body::TurnEnd { .. }))?;
    Some(Tip {
        thread: thread.to_owned(),
        item: last.id,
    })
}

fn moded(record: &Record) -> bool {
    record.mode.is_some() || record.thread.access == Access::Ask
}

fn is_fork(info: &TerminalInfo) -> bool {
    info.labels.get("lineage.kind").is_some_and(|k| k == "fork")
}

pub(super) fn both(carry: Option<String>, beside: Option<String>) -> Option<String> {
    let all = [carry, beside].into_iter().flatten();
    all.reduce(|a, b| format!("{b}\n\n{a}"))
}

impl Hub {
    fn session_at(&self, at: &Tip) -> Option<String> {
        let mut world = self.world();
        let now = tip(&at.thread, &world.fold(&at.thread).ok()?.items);
        let of = &world.live(&at.thread).ok()?.record;
        let (session, name) = (of.thread.session.clone()?, of.terminal.clone());
        if of.thread.cloud.is_some() || of.thread.status.busy() || now.as_ref() != Some(at) {
            return None;
        }
        drop(world);
        let agent = self.shed().get(&name).ok()?.session?;
        (agent.capabilities.fork == Some(true)).then_some(session)
    }

    fn recalled(&self, id: &str, carry: Carry, before: u64) -> Result<Option<String>, Error> {
        Ok(match carry {
            Carry::Text(text) => Some(text),
            Carry::Talk => {
                let mut world = self.world();
                let items = &world.fold(id)?.items;
                told(
                    items
                        .get(..items.partition_point(|i| i.id < before))
                        .unwrap_or_default(),
                )
            }
        })
    }

    pub(super) fn seated(
        &self,
        record: &Record,
        run: &RunParams,
        item: u64,
    ) -> Result<(AcpSession, Option<String>), Error> {
        let shed = self.shed();
        let name = &record.terminal;
        let moded = moded(record);
        if let Some(session) = record.tip.as_ref().and_then(|t| self.session_at(t)) {
            let branch = RunParams {
                fork: Some(session),
                replace: false,
                ..run.clone()
            };
            if let Ok(info) = shed.run(&branch)
                && is_fork(&info)
                && let Ok(session) = self.settled(name, moded)
            {
                return Ok((session, self.carried(record, &info, item)?));
            }
        }
        let info = self.run_there(&record.thread.id, run)?;
        let patience = if run.cloud.is_some() { FAR_SECS } else { READY_SECS };
        let session = self.settled_within(name, moded, patience)?;
        Ok((session, self.carried(record, &info, item)?))
    }

    fn carried(&self, record: &Record, info: &TerminalInfo, item: u64) -> Result<Option<String>, Error> {
        if record.carry.is_none() && record.tip.is_none() {
            return Ok(None);
        }
        if is_fork(info) {
            return Ok(record.thread.parent.as_ref().map(|_| SIDE.to_owned()));
        }
        let carry = record.carry.clone().map(|c| self.recalled(&record.thread.id, c, item));
        Ok(carry.transpose()?.flatten())
    }

    pub(super) fn at_hand(&self, id: &str, name: &str, item: u64) -> Result<Option<String>, Error> {
        let record = self.world().live(id)?.record.clone();
        let info = self.shed().get(name)?;
        let moded = moded(&record);
        let session = match info.session.clone() {
            Some(session) => self.known(name, session, moded)?,
            None => self.settled(name, moded).inspect_err(|_| self.let_go(name))?,
        };
        self.keep_mode(id, name, &session)?;
        Ok(both(self.carried(&record, &info, item)?, self.first_told(&record)))
    }

    pub(super) fn settled(&self, name: &str, moded: bool) -> Result<AcpSession, Error> {
        self.settled_within(name, moded, READY_SECS)
    }

    fn settled_within(&self, name: &str, moded: bool, secs: f64) -> Result<AcpSession, Error> {
        let session = self.shed().ready(name, secs)?;
        self.known(name, session, moded)
    }

    fn known(&self, name: &str, session: AcpSession, moded: bool) -> Result<AcpSession, Error> {
        if !moded {
            return Ok(session);
        }
        self.confirmed(name, session, knows_modes)
            .inspect_err(|_| self.let_go(name))
    }

    pub(super) fn confirmed(
        &self,
        name: &str,
        mut session: AcpSession,
        enough: impl Fn(&AcpSession) -> bool,
    ) -> Result<AcpSession, Error> {
        let until = Instant::now() + MODES;
        while !enough(&session) {
            if Instant::now() > until {
                return fail("The agent did not confirm when it asks for approval, so it got no prompt. Try again");
            }
            std::thread::sleep(LOOK);
            session = self.shed().get(name)?.session.unwrap_or(session);
        }
        Ok(session)
    }

    pub(super) fn fork(&self, id: &str, item: Option<u64>) -> Result<Reply, Error> {
        let mut world = self.world();
        let all = &world.fold(id)?.items;
        let items = ended(all.clone(), item);
        let later = crew::within(all.get(items.len()..).unwrap_or_default()).len();
        if items.is_empty() {
            return fail("There is no finished reply to go on from");
        }
        let old = world.thread(id)?.clone();
        let (group, there) = (old.group.clone(), old.cloud.is_some());
        let thread = forked(old, later)?;
        let record = Record {
            terminal: format!("ui-{}", thread.id),
            carry: Some(Carry::Talk),
            tip: tip(id, &items),
            thread: thread.clone(),
            start: world.live(id)?.record.start.clone(),
            ties: Ties {
                apart: true,
                ..Ties::default()
            },
            ..Record::default()
        };
        world.db.save(&record, &items)?;
        let live = Live {
            record,
            ..Live::default()
        };
        world.threads.insert(thread.id.clone(), live);
        self.emit(Event::Thread {
            thread: Box::new(thread.clone()),
        });
        drop(world);
        if there {
            self.says_here(&thread.id)?;
        }
        if group.is_some() {
            self.group_up(std::slice::from_ref(&thread.id), group.as_deref()).ok();
        }
        Ok(Reply::Thread {
            thread: Box::new(thread),
        })
    }

    pub(super) fn aside(
        self: &Arc<Self>,
        parent: &str,
        start: StartThread,
        once: Option<String>,
    ) -> Result<Reply, Error> {
        let mut world = self.world();
        let of = world.thread(parent)?.clone();
        let items = &world.fold(parent)?.items;
        let (carry, tip) = (
            told(items).map(|c| Carry::Text(format!("{SIDE}\n\n{c}"))),
            tip(parent, items),
        );
        drop(world);
        let access = of.next_access();
        let start = StartThread {
            project: of.project,
            agent: of.agent,
            model: of.model,
            effort: of.effort,
            access,
            worktree: false,
            beside: None,
            group: None,
            also: Vec::new(),
            ..start
        };
        let reply = self.launch_with(start, Seat::Beside(parent.to_owned()), |record| {
            (record.thread.parent, record.carry, record.tip) = (Some(parent.to_owned()), carry, tip);
            record.took.extend(once);
        })?;
        if let Reply::Thread { thread } = &reply
            && of.cloud.is_some()
        {
            self.says_here(&thread.id)?;
        }
        Ok(reply)
    }

    fn says_here(&self, id: &str) -> Result<(), Error> {
        let text = "This one works on this computer, not on the cloud machine of the thread it comes from".to_owned();
        self.world().say(id, &|e| self.emit(e), Body::Note { text }).map(drop)
    }

    pub fn clear(&self, id: &str) -> Result<Reply, Error> {
        self.clear_when(id, &|_| Ok(()))
    }

    /// The same, when `may` still allows it and no other turn began since. No turn starts the agent meanwhile.
    pub fn clear_when(&self, id: &str, may: &dyn Fn(&World) -> Result<(), Error>) -> Result<Reply, Error> {
        let (launching, turn) = {
            let mut world = self.world();
            let live = world.live(id)?;
            if live.record.thread.status.busy() {
                return fail(BUSY);
            }
            (Arc::clone(&live.launching), live.turn)
        };
        let _alone = launching.lock().unwrap_or_else(PoisonError::into_inner);
        let may = |world: &World| {
            may(world)?;
            let live = world.threads.get(id);
            if live.is_some_and(|l| l.turn == turn && !l.record.thread.status.busy()) {
                return Ok(());
            }
            fail(BUSY)
        };
        self.rest_when(id, &may)?;
        let mut world = self.world();
        may(&world)?;
        let emit = |e| self.emit(e);
        let old = world.live(id)?.record.thread.session.clone();
        world.hide(old)?;
        world.say(
            id,
            &emit,
            Body::Note {
                text: "New session".into(),
            },
        )?;
        let clear = |r: &mut Record| {
            r.owes(None, None);
            r.thread.session = None;
            r.thread.kept.retain(|k| k.change != Change::Session);
            (r.thread.used, r.thread.window) = (0, 0);
        };
        let thread = world.edit(id, &emit, clear)?;
        Ok(Reply::Thread {
            thread: Box::new(thread),
        })
    }

    pub(super) fn set_agent(&self, id: &str, agent: String, model: Option<String>) -> Result<Reply, Error> {
        if !self.world().agents.iter().any(|a| a.id == agent && a.installed) {
            return fail("That agent is not installed");
        }
        if self.world().thread(id)?.agent == agent {
            return fail("This thread already works with that agent");
        }
        self.rest(id)?;
        let mut world = self.world();
        let emit = |e| self.emit(e);
        let old = world.live(id)?.record.thread.session.clone();
        world.hide(old)?;
        world.live(id)?.forget_offers();
        let text = format!("{TOOK_OVER}{}", fmt::agent_name(&agent));
        world.say(id, &emit, Body::Note { text })?;
        let thread = world.edit(id, &emit, |r| {
            r.owes(Some(Carry::Talk), None);
            (r.mode, r.thread.session) = (None, None);
            (r.thread.agent, r.thread.model, r.thread.effort) = (agent, model, None);
            (r.thread.used, r.thread.window) = (0, 0);
            (r.thread.limit, r.thread.error) = (None, None);
        })?;
        let offers = world.live(id)?.offers(id);
        self.emit(offers);
        Ok(Reply::Thread {
            thread: Box::new(thread),
        })
    }

    pub fn rest(&self, id: &str) -> Result<Reply, Error> {
        self.rest_when(id, &|_| Ok(()))
    }

    fn rest_when(&self, id: &str, may: &dyn Fn(&World) -> Result<(), Error>) -> Result<Reply, Error> {
        if self.world().thread(id)?.active() {
            return fail(BUSY);
        }
        self.world().off_cloud(id)?;
        let running = self.running(id)?;
        may(&self.world())?;
        if let Some(name) = running {
            self.shed().close(&name)?;
        }
        Ok(Reply::Done)
    }

    pub(super) fn asides(&self, id: &str) -> Vec<String> {
        let world = self.world();
        let mut under: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for thread in world.threads.values().map(|l| &l.record.thread) {
            if let Some(parent) = &thread.parent {
                under.entry(parent).or_default().push(&thread.id);
            }
        }
        let mut left = under.remove(id).unwrap_or_default();
        let mut out = Vec::new();
        while let Some(next) = left.pop() {
            left.extend(under.remove(next).unwrap_or_default());
            out.push(next.to_owned());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shed_ui_core::Tool;

    #[test]
    fn a_fork_keeps_whole_turns() {
        let item = |id, body| Item { id, at: 0, body };
        let said = |id| item(id, Body::Assistant { text: id.to_string() });
        let end = |id| {
            item(
                id,
                Body::TurnEnd {
                    secs: 1,
                    reason: "end_turn".into(),
                },
            )
        };
        let all = vec![said(1), end(2), said(3), end(4), said(5)];
        let kept = |at| ended(all.clone(), at).len();
        assert_eq!((kept(None), kept(Some(1)), kept(Some(3)), kept(Some(5))), (4, 2, 4, 0));
    }

    #[test]
    fn a_retold_conversation_names_what_the_agent_ran() {
        let tool = Tool {
            title: "Terminal".into(),
            detail: "cargo test".into(),
            ..Tool::default()
        };
        let body = Body::Tool(tool);
        let told = told(&[Item { id: 1, at: 0, body }]).unwrap();
        assert!(told.contains("You used a tool: cargo test"));
    }
}
