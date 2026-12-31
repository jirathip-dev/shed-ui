use std::collections::BTreeSet;

use serde_json::{Value, json};
use shed_ui_core::{Event, Helper, Stand, Thread};

use super::errand::{Entry, Errand, Sent};
use super::seen::Found;
use super::word::Word;
use super::{Computer, PLACE};
use crate::calls::Since;
use crate::control::Line;
use crate::db::{Record, Right};
use crate::hub::{Hub, World};
use crate::outside::Level;
use crate::own::AgentCall;
use crate::{Error, fail, now};

const KEPT: usize = 50;
const LONG: usize = 200;

type Emit<'a> = &'a dyn Fn(Event);
type Named = Option<(String, Helper)>;

/// The name under which that computer knows the work of a helper.
pub fn once(id: &str) -> String {
    format!("helper {id}")
}

/// Words of another computer, short and in one line.
pub fn short(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(LONG).collect()
}

impl World {
    /// The computers whose agents may be watched from here: the link is there, it may do more than read, and it was not ended there.
    pub fn watched(&self) -> Result<BTreeSet<String>, Error> {
        let all: Vec<Computer> = self.db.get(PLACE)?.unwrap_or_default();
        let may = |c: &Computer| c.level > Level::Read && self.away.get(&c.id) != Some(&None);
        Ok(all.into_iter().filter(may).map(|c| c.id).collect())
    }

    /// Have every helper stand as the link to its computer does, and let go of what nobody is told any more because that may not be watched. It may run at any time, and changes nothing when the links cannot be read. Returns the threads that look different.
    pub fn follow_links(&mut self) -> Result<Vec<Thread>, Error> {
        let watched = self.watched()?;
        let gone = |r: &Record| r.words.iter().any(|w| !watched.contains(&w.computer));
        let gone = self.threads.iter().filter(|(_, l)| gone(&l.record));
        let gone: Vec<String> = gone.map(|(id, _)| id.clone()).collect();
        for id in gone {
            self.keep(&id, |r| r.words.retain(|w| watched.contains(&w.computer)))?;
        }
        self.rule(|ledger| ledger.follow_links(&watched))?;
        let mut changed = Vec::new();
        for live in self.threads.values_mut() {
            let mut new = false;
            for helper in &mut live.record.thread.helpers {
                let away = self.away.get(&helper.computer).copied().flatten();
                new |= helper.tie(watched.contains(&helper.computer), away);
            }
            if new {
                changed.push(live.record.thread.clone());
            }
        }
        Ok(changed)
    }

    /// Why a thread has to stay on this computer because of its helpers on others.
    pub fn held_by_helpers(&self, id: &str) -> Result<(), Error> {
        let Some(live) = self.threads.get(id) else {
            return Ok(());
        };
        let record = &live.record;
        let mut runs = record.thread.helpers.iter().filter(|h| h.runs());
        if let Some(helper) = runs.clone().find(|h| h.lost.is_some()).or_else(|| runs.next()) {
            let (title, on) = (&helper.title, &helper.on);
            let away = if helper.lost.is_some() {
                ", which does not answer now"
            } else {
                ""
            };
            return fail(format!(
                "Agents still work for this thread: \u{201c}{title}\u{201d} on {on}{away}. Wait for it, or stop it"
            ));
        }
        if record.words.is_empty() && !self.owes_news(id) {
            return Ok(());
        }
        fail("Its agent was not told yet what became of its agents. Wait until it was")
    }

    /// Change what is known of a helper and note what is new, all in one save: for its thread, for the agent there and for the control thread.
    pub fn change_helper(
        &mut self,
        (own, id): (&str, &str),
        emit: Emit<'_>,
        change: impl FnOnce(&mut Helper, &mut Errand, &mut Vec<Word>) -> Vec<Entry>,
    ) -> Result<(), Error> {
        let was = self.live(own)?.record.clone();
        let mut record = was.clone();
        let place = record.thread.helpers.iter().position(|h| h.id == id);
        let helper = place.and_then(|at| record.thread.helpers.get_mut(at));
        let Some((helper, errand)) = helper.zip(record.errands.get_mut(id)) else {
            return Ok(());
        };
        let new = change(helper, errand, &mut record.words);
        let told = |entry: &Entry| Word::new(helper, entry.clone());
        let words: Vec<Word> = new.iter().filter(|e| errand.untold(e)).map(told).collect();
        let away = was.thread.archived || was.thread.moved.is_some();
        let heard = new.iter().filter(|_| !away);
        let top = self.top_of(&was.thread).id.clone();
        let lines: Vec<Line> = heard.filter_map(|e| Line::from_afar(own, &top, told(e))).collect();
        record.words.extend(words);
        if record == was && lines.is_empty() {
            return Ok(());
        }
        let shown = record.thread != was.thread;
        self.store_with(own, record, &[], |ledger| lines.into_iter().for_each(|l| ledger.add(l)))?;
        if shown {
            let thread = Box::new(self.thread(own)?.clone());
            emit(Event::Thread { thread });
        }
        Ok(())
    }

    fn helper_at(&self, own: &str, computer: &str, thread: &str) -> Option<&Helper> {
        let mut all = self.thread(own).ok()?.helpers.iter();
        all.find(|h| h.computer == computer && h.thread.as_deref() == Some(thread))
    }
}

impl Hub {
    /// The same, telling the apps.
    pub fn change_helper(
        &self,
        named: (&str, &str),
        change: impl FnOnce(&mut Helper, &mut Errand, &mut Vec<Word>) -> Vec<Entry>,
    ) -> Result<(), Error> {
        self.world().change_helper(named, &|e| self.emit(e), change)
    }

    /// List an agent of a thread before another computer is asked to start it. Returns the name of its work, which is saved with it.
    pub fn enlist(
        &self,
        (own, since): (&Thread, Since),
        computer: &Computer,
        (title, agent): (&str, &str),
    ) -> Result<String, Error> {
        let id = crate::auth::new_id()?;
        let mut helper = Helper {
            id: id.clone(),
            computer: computer.id.clone(),
            on: computer.name.clone(),
            title: short(title),
            agent: agent.to_owned(),
            stand: Stand::Starting,
            since: now(),
            ..Helper::default()
        };
        let mut world = self.world();
        world.may_begin(&own.id, own.next_access(), true, since)?;
        helper.tie(true, world.away.get(&computer.id).copied().flatten());
        let sent = Errand {
            open: vec![Sent {
                name: once(&id),
                words: String::new(),
                at: now(),
            }],
            seen: Stand::Starting,
            ..Errand::default()
        };
        world.edit(&own.id, &|e| self.emit(e), |r| {
            r.errands.insert(id.clone(), sent);
            r.thread.helpers.push(helper);
            let spare = r.thread.helpers.len().saturating_sub(KEPT);
            let old = r.thread.helpers.iter().filter(|h| !h.runs()).take(spare);
            let old: Vec<String> = old.map(|h| h.id.clone()).collect();
            r.thread.helpers.retain(|h| !old.contains(&h.id));
            r.errands.retain(|id, _| !old.contains(id));
        })?;
        Ok(id)
    }

    /// Take an agent off the list that did not start.
    pub fn dismiss(&self, own: &str, id: &str) -> Result<(), Error> {
        let off = |r: &mut Record| {
            r.errands.remove(id);
            r.thread.helpers.retain(|h| h.id != id);
        };
        self.edit(own, off).map(drop)
    }

    /// Note the thread that a computer started for a helper, and the number of its turn.
    pub fn began(&self, own: &str, id: &str, thread: &str, turn: u64) -> Result<(), Error> {
        self.change_helper((own, id), |helper, errand, _| {
            errand.open.retain(|s| s.name != once(id));
            if helper.thread.is_none() {
                (helper.thread, helper.turn) = (Some(thread.to_owned()), turn);
            }
            Vec::new()
        })
    }

    fn note_message(
        &self,
        by: Option<(&str, Since)>,
        computer: &str,
        thread: &str,
        sent: Sent,
    ) -> Result<Named, Error> {
        let mut world = self.world();
        if let Some((own, since)) = by {
            world.still(own, since)?;
        }
        let all = world.threads.keys().cloned().collect::<Vec<_>>();
        let found = all
            .into_iter()
            .find_map(|own| Some((world.helper_at(&own, computer, thread)?.clone(), own)));
        let Some((helper, own)) = found else {
            drop(world);
            self.tried(&sent.name, true)?;
            return Ok(None);
        };
        if !helper.runs() {
            world.room_under(&own)?;
        }
        world.change_helper((&own, &helper.id), &|e| self.emit(e), |helper, errand, _| {
            errand.open.push(sent);
            if !helper.runs() {
                (helper.stand, helper.since, helper.unknown) = (Stand::Starting, now(), false);
            }
            Vec::new()
        })?;
        Ok(Some((own, helper)))
    }

    /// Send a message to a thread on another computer, `by` the agent of a thread here or the person. All of them go this way: it is saved under a name before it goes, for whichever thread here has that agent as its helper. One that wakes it takes a place there like a new one.
    pub fn send_there(
        &self,
        by: Option<(&str, Since)>,
        (there, most): (&Computer, Level),
        thread: &str,
        words: &str,
    ) -> Result<(), Error> {
        let name = format!("message {}", crate::auth::new_id()?);
        let (sent, at) = (name.clone(), now());
        let sent = Sent {
            name: sent,
            words: short(words),
            at,
        };
        let named = self.note_message(by, &there.id, thread, sent)?;
        let ask = json!({"thread": thread, "text": words, "once": name});
        let done = match by {
            None => there.begin_by_hand(most, "thread_send", &ask),
            Some((me, _)) => {
                let right = self.world().live(me)?.record.sends_as();
                let right = if most == Level::Full { right } else { Right::Asks };
                there.begin_as(right, "thread_send", &ask)
            }
        };
        if let (Some((own, was)), Ok(answer)) = (&named, &done) {
            let told = answer.as_ref().ok();
            let last = told.and_then(|t| t.pointer("/structuredContent/last")?.as_u64());
            self.change_helper((own, &was.id), |_, errand, _| {
                errand.open.retain(|s| s.name != name);
                if told.is_some() && errand.seen.over() {
                    errand.seen = Stand::Starting;
                }
                errand.heard = errand.heard.max(last.filter(|_| !was.runs()).unwrap_or(0));
                Vec::new()
            })?;
        }
        let next = match (&named, by) {
            (Some((own, _)), Some((me, _))) if own == me => "This thread is told what becomes of it",
            (Some(_), _) => "The thread that it works for is told what becomes of it",
            _ => "Look at that thread first",
        };
        let lost = |e: Error| {
            Error(format!(
                "{}. Nobody knows yet whether it arrived, so do not send it again. {next}",
                e.0
            ))
        };
        done.map_err(lost)?.map(drop)
    }

    pub(crate) fn read_there(
        &self,
        caller: &AgentCall<'_>,
        computer: &str,
        thread: &str,
        told: &Value,
    ) -> Result<(), Error> {
        let mut world = self.world();
        if caller.waits {
            caller.check(&world)?;
        }
        let own = caller.own;
        let Some(id) = world.helper_at(own, computer, thread).map(|h| h.id.clone()) else {
            return Ok(());
        };
        let read = told.get("read").and_then(Value::as_u64);
        let knows = |helper: &mut Helper, errand: &mut Errand, words: &mut Vec<Word>| {
            let new = match read {
                Some(_) => Vec::new(),
                None => errand.learn(helper, Some(Found::read(thread, told)), true, now()),
            };
            errand.unread = read.unwrap_or(errand.heard) + 1;
            words.retain(|w| w.helper != id || w.entry.found_out() || w.entry.n >= errand.unread);
            new
        };
        world.change_helper((own, &id), &|e| self.emit(e), knows).ok();
        Ok(())
    }

    /// Note that the turn of a helper is stopped from here, so that nobody here is told of that end.
    pub fn stopped_there(&self, own: &str, computer: &str, thread: &str) {
        let mut world = self.world();
        let Some(id) = world.helper_at(own, computer, thread).map(|h| h.id.clone()) else {
            return;
        };
        let note = |helper: &mut Helper, errand: &mut Errand, _: &mut Vec<Word>| {
            errand.halted = Some(helper.turn);
            Vec::new()
        };
        world.change_helper((own, &id), &|e| self.emit(e), note).ok();
    }

    /// Stop the agents on other computers that an offer named, each only in the turn it named and while it is still left behind. Returns how many were told to.
    pub fn stop_helpers(&self, own: &str, turns: &str) -> Result<usize, Error> {
        let named: BTreeSet<(&str, u64)> = turns
            .split_whitespace()
            .filter_map(|one| {
                one.rsplit_once(':')
                    .and_then(|(id, turn)| Some((id, turn.parse().ok()?)))
            })
            .collect();
        let all: Vec<Helper> = self.world().thread(own)?.helpers.clone();
        let still = |h: &Helper| h.left && h.runs() && named.contains(&(h.id.as_str(), h.turn));
        let (mut stopped, mut wrong) = (0, BTreeSet::new());
        for helper in all.into_iter().filter(still) {
            let there = self.computers().into_iter().find(|c| c.id == helper.computer);
            let told = there.zip(helper.thread.as_ref()).map(|(computer, thread)| {
                let stop = json!({"thread": thread, "turn": helper.turn});
                self.stopped_there(own, &helper.computer, thread);
                computer.call(computer.level, "thread_stop", &stop)
            });
            if matches!(told, Some(Ok(_))) {
                stopped += 1;
            } else {
                wrong.insert(helper.on);
            }
        }
        if wrong.is_empty() {
            return Ok(stopped);
        }
        let places: Vec<String> = wrong.into_iter().collect();
        fail(format!(
            "Not everything could be stopped. Look on {}",
            places.join(" and ")
        ))
    }
}
