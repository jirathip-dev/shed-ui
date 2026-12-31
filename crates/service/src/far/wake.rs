use std::sync::Arc;

use serde::{Deserialize, Serialize};
use shed_ui_core::{Body, Event, Stand, Status};

use super::crew::short;
use super::errand::{Entry, What};
use super::word::{Word, message};
use crate::Error;
use crate::db::{Held, Record};
use crate::hub::{Hub, World};
use crate::now;

const TOGETHER: u64 = 15;
const LONG: u64 = 60;
const MOST: u32 = 30;
const ENOUGH: &str = "This thread went on 30 times in a row only because of news of its agents. More of it waits now. Send a \
                      message to go on";

/// How a thread and the agents that work for it on this computer stand to each other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ties {
    /// The number of the last stop, until the person goes on. What the agents do that worked for it before is not told until then.
    pub rested: u64,
    /// The number under which another agent handed it work, which tells whether that was before a stop.
    pub handed: u64,
    /// The turn that was stopped by the agent it works for, or together with that one, so that nobody is told of that end.
    pub hushed: u64,
    /// How many turns in a row began with news of its agents, one more once the thread said that this is enough.
    pub woken: u32,
    /// Its last turn began with such news.
    pub heard: bool,
    /// The person made it from an agent of another thread, so that thread is not told how it ends.
    pub apart: bool,
}

impl Ties {
    /// Note that a turn begins with a prompt. One that comes from an agent that works for it, or from the service, leaves the count as it is.
    pub fn begins(&mut self, prompt: &Held, by_person: bool, from_hand: bool) {
        if by_person || !(from_hand || prompt.wakes() || prompt.news.is_some()) {
            self.woken = 0;
        }
        self.heard = prompt.wakes();
        self.woken += u32::from(self.heard);
    }
}

struct Near {
    id: String,
    line: String,
    due: bool,
}

#[derive(Default)]
struct News {
    near: Vec<Near>,
    far: Vec<Word>,
}

impl Record {
    /// Whether another thread on this computer handed it work and is told what becomes of it.
    pub const fn is_hand(&self) -> bool {
        self.thread.task && self.thread.parent.is_some() && !self.ties.apart
    }

    fn to_tell(&self, now: u64) -> Option<(&Entry, bool)> {
        let (stand, since) = (self.outlook(), self.thread.stand().1);
        let old = |secs: u64| since > now || now - since >= secs;
        let mut all = self.log.iter().rev();
        if stand == Stand::NeedsYou {
            let asks = all.next().filter(|e| e.what == What::Asks);
            return asks.filter(|_| old(LONG)).map(|e| (e, true));
        }
        let end = all.find(|e| e.what != What::Asks);
        let end = end.filter(|e| stand.over() && e.turn == self.began);
        end.map(|e| (e, old(TOGETHER)))
    }

    fn hears_nothing(&self) -> bool {
        let thread = &self.thread;
        let away = thread.archived || thread.settled || thread.moved.is_some();
        away || thread.limit.is_some() || thread.status == Status::Failed
    }

    fn line(&self, what: &What) -> Option<String> {
        let thread = &self.thread;
        let how = match what {
            What::Asks if thread.limit.is_some() => "reached its usage limit and waits for the person",
            What::Asks => "needs the person, who answers it in its own thread",
            What::Failed => "failed. Read why with thread_read",
            What::Done => "is done. Read its answer with thread_read",
            What::Stopped => "was stopped before it was done",
            What::Gone | What::Never(_) | What::Unknown(_) => return None,
        };
        let title = short(&thread.title);
        Some(format!("\u{201c}{title}\u{201d} {how} (thread {})", thread.id))
    }
}

impl World {
    /// Whether a message comes only from agents that work for the thread on this computer.
    pub fn comes_from_hand(&self, id: &str, prompt: &Held) -> bool {
        let hands: Vec<String> = self.hands(id).map(|h| Held::agent_of(&h.thread.id)).collect();
        prompt.by.is_some() && prompt.senders().all(|by| hands.iter().any(|h| h == by))
    }

    fn hands(&self, id: &str) -> impl Iterator<Item = &Record> {
        let all = self.threads.values().map(|l| &l.record);
        all.filter(move |r| r.is_hand() && r.thread.parent.as_deref() == Some(id))
    }

    /// What the agent of a thread was not told of the ones that work for it here, also when it would not hear it now.
    pub fn not_told(&self, id: &str) -> Vec<String> {
        let line = |r: &Record| r.to_tell(now()).and_then(|(e, _)| r.line(&e.what));
        self.hands(id).filter_map(line).collect()
    }

    fn near(&self, id: &str, now: u64) -> Vec<Near> {
        let rested = self.threads.get(id).map_or(0, |l| l.record.ties.rested);
        let hands = self.hands(id).filter(|r| rested == 0 || r.ties.handed > rested);
        let tell = |hand: &Record| {
            let (entry, due) = hand.to_tell(now)?;
            Some(Near {
                id: hand.thread.id.clone(),
                line: hand.line(&entry.what)?,
                due,
            })
        };
        hands.filter_map(tell).collect()
    }

    /// Whether the agent of a thread is told soon what became of one that works for it on this computer. What waits for the person, or for the end of a usage limit, does not count.
    pub fn owes_news(&self, id: &str) -> bool {
        let live = self.threads.get(id);
        let hears = live.is_some_and(|l| l.record.ties.woken < MOST && !l.record.hears_nothing());
        hears && !self.near(id, now()).is_empty()
    }

    fn may_wake(&self, id: &str, now: u64) -> bool {
        let Some(live) = self.threads.get(id).filter(|l| self.hears && !l.held_back()) else {
            return false;
        };
        let record = &live.record;
        let rests = record.thread.status == Status::Idle && !record.hears_nothing();
        if !rests || live.waiting().is_some() || !self.may_be_told(id, now) {
            return false;
        }
        let next = record.goes_on().and_then(|at| record.held.get(at));
        let turns = !record.ties.heard && !self.was_told(id);
        let person = |h: &Held| h.by.is_none() && !h.by_hand && !h.rests;
        let may_pass = next.is_none() || (turns && !record.held.iter().any(person));
        may_pass && !record.held.iter().any(Held::wakes)
    }

    fn helper_news(&self, id: &str, now: u64) -> Result<Option<News>, Error> {
        if !self.may_wake(id, now) {
            return Ok(None);
        }
        let watched = self.watched()?;
        let words = self.threads.get(id).map(|l| l.record.words.iter());
        let far = words.into_iter().flatten().filter(|w| !w.rests);
        let news = News {
            near: self.near(id, now),
            far: far.filter(|w| watched.contains(&w.computer)).cloned().collect(),
        };
        let due = !news.far.is_empty() || news.near.iter().any(|n| n.due);
        Ok(due.then_some(news))
    }

    fn say_enough(&mut self, id: &str, emit: &dyn Fn(Event)) -> Result<(), Error> {
        if self.live(id)?.record.ties.woken == MOST {
            self.say(id, emit, Body::Note { text: ENOUGH.into() })?;
            self.edit(id, emit, |r| (r.ties.woken, r.thread.unread) = (MOST + 1, true))?;
        }
        Ok(())
    }

    fn wake(&mut self, id: &str, news: &News, emit: &dyn Fn(Event)) -> Result<(), Error> {
        let record = &self.live(id)?.record;
        let far = news.far.iter().map(|w| w.for_agent(record));
        let lines: Vec<String> = news.near.iter().map(|n| n.line.clone()).chain(far).collect();
        let prompt = Held::new(message(&lines), Vec::new()).sent_by_helpers();
        let own = std::iter::once(id.to_owned());
        let ids: Vec<String> = own.chain(news.near.iter().map(|n| n.id.clone())).collect();
        self.store_all(&ids, |r| {
            if r.thread.id == id {
                r.words.retain(|w| !news.far.contains(w));
                r.put_first(prompt.clone());
                r.due = true;
            } else {
                r.log.clear();
            }
        })?;
        emit(self.live(id)?.waits(id));
        let thread = Box::new(self.thread(id)?.clone());
        emit(Event::Thread { thread });
        Ok(())
    }

    /// Note that a thread is about to be stopped by the agent it works for, which need not be told of that.
    pub fn hush(&mut self, own: &str, id: &str) -> Result<(), Error> {
        self.reach(own, id)?;
        let ours = self.thread(id)?.parent.as_deref() == Some(own);
        if ours {
            self.keep(id, |r| r.ties.hushed = r.began)?;
        }
        Ok(())
    }

    /// Note that the agent of `own` knows how a thread stands now, so that it is not told of that.
    pub fn knows_of(&mut self, own: &str, id: &str) -> Result<(), Error> {
        let record = &self.live(id)?.record;
        let new = record.is_hand() && record.thread.parent.as_deref() == Some(own) && !record.log.is_empty();
        if new { self.keep(id, |r| r.log.clear()) } else { Ok(()) }
    }
}

impl Hub {
    /// Tell the agent of a thread what became of the ones that work for it, here and elsewhere, once each. That it was told is noted in the save that queues the message. Returns whether a turn began with it.
    pub fn tells_helpers(self: &Arc<Self>, id: &str, now: u64) -> bool {
        let mut world = self.world();
        let Ok(Some(news)) = world.helper_news(id, now) else {
            return false;
        };
        let emit = |e| self.emit(e);
        if world.live(id).is_ok_and(|l| l.record.ties.woken >= MOST) {
            world.say_enough(id, &emit).ok();
            return false;
        }
        let told = world.wake(id, &news, &emit);
        drop(world);
        told.is_ok() && self.send_due(id).unwrap_or(false)
    }

    /// The same for every thread at rest.
    pub fn tell_of_helpers(self: &Arc<Self>, now: u64) {
        let ids: std::collections::BTreeSet<String> = {
            let world = self.world();
            let all = world.threads.values().map(|l| &l.record);
            let hands = all.clone().filter(|r| r.is_hand() && !r.log.is_empty());
            let near = hands.filter_map(|r| r.thread.parent.clone());
            let far = all.filter(|r| !r.words.is_empty()).map(|r| r.thread.id.clone());
            near.chain(far).collect()
        };
        for id in ids {
            self.tells_helpers(&id, now);
        }
    }
}
