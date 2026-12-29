use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use reqwest::StatusCode;
use serde_json::{Value, json};
use shed_ui_core::{Event, Helper, Stand, Status, Thread};
use shed_ui_forge::text as at;

use super::crew::{once, short};
use super::errand::{Entry, Errand};
use super::seen::{AT_ONCE, Found, Known, Look, Sight, Told};
use super::word::{Word, message};
use super::{Computer, PLACE, QUICK, client};
use crate::db::Held;
use crate::hub::{Hub, World};
use crate::now;
use crate::outside::{ENDED, Level};

const WAIT: u64 = 10;
const LATER: u64 = 20;

/// The computers that are asked right now, and when others may be asked again.
#[derive(Default)]
pub struct Desk(Mutex<BTreeMap<String, Option<u64>>>);

impl Desk {
    fn take(&self, computer: &str, now: u64) -> bool {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let free = all.get(computer).is_none_or(|next| next.is_some_and(|at| at <= now));
        if free {
            all.insert(computer.to_owned(), None);
        }
        free
    }

    fn rest(&self, computer: &str, until: u64) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.insert(computer.to_owned(), Some(until));
    }
}

enum No {
    Old,
    Down,
    Ended,
}

type Followed = (String, Helper, Errand);

fn known(helper: &Helper, errand: &Errand) -> Known {
    let sight = helper.thread.clone().map(|thread| Sight {
        thread,
        title: helper.title.clone(),
        agent: helper.agent.clone(),
        model: helper.model.clone(),
        stand: errand.seen,
        turn: helper.turn,
    });
    Known {
        sight,
        after: errand.heard,
        open: errand.open.iter().map(|s| s.name.clone()).collect(),
    }
}

fn plain(found: Found) -> Found {
    let Sight {
        title, agent, model, ..
    } = &found.sight;
    let sight = Sight {
        thread: short(&found.sight.thread),
        title: short(title),
        agent: short(agent),
        model: model.as_deref().map(short),
        ..found.sight
    };
    Found { sight, ..found }
}

impl Found {
    /// What the tool that reads a thread says of it, which is all that an older computer tells.
    pub fn read(thread: &str, told: &Value) -> Self {
        let since = told.get("updated").and_then(Value::as_u64).unwrap_or_else(now);
        let stand = match at(told, "/status").as_str() {
            "failed" => Stand::Failed,
            "starting" => Stand::Starting,
            "waits for the person" => Stand::NeedsYou,
            "done" | "settled" => Stand::Done,
            "stopped" => Stand::Stopped,
            _ => Stand::Working,
        };
        let sight = Sight {
            thread: thread.to_owned(),
            title: at(told, "/title"),
            agent: at(told, "/agent"),
            model: Some(at(told, "/model")).filter(|m| !m.is_empty()),
            stand,
            turn: 0,
        };
        Self {
            sight,
            secs: now().saturating_sub(since),
            ..Self::default()
        }
    }
}

impl Computer {
    fn seen(&self, look: &Look) -> Result<Told, No> {
        let client = client(QUICK).map_err(|_| No::Down)?;
        let asked = client.post(format!("{}/outside/helpers", self.url)).json(look);
        let answer = asked.bearer_auth(&self.token).send().map_err(|_| No::Down)?;
        match answer.status() {
            StatusCode::OK => answer.json().map_err(|_| No::Down),
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => Err(No::Old),
            StatusCode::UNAUTHORIZED => Err(No::Ended),
            _ => Err(No::Down),
        }
    }

    fn read_one(&self, thread: &str) -> Result<Option<Found>, No> {
        let asked = json!({"thread": thread, "messages": 1});
        let told = match self.begin(Level::Read, "thread_read", &asked).map_err(|_| No::Down)? {
            Ok(told) => told.get("structuredContent").cloned().unwrap_or_default(),
            Err(no) if no.0.contains("That thread is gone") => return Ok(None),
            Err(no) if no.0.contains(ENDED) => return Err(No::Ended),
            Err(_) => return Err(No::Down),
        };
        Ok(Some(Found::read(thread, &told)))
    }
}

impl World {
    pub fn still_links(&self, asked: &Computer) -> bool {
        let all: Option<Vec<Computer>> = self.db.get(PLACE).ok().flatten();
        let same = |c: &Computer| c.id == asked.id && c.token == asked.token;
        all.is_some_and(|all| all.iter().any(same))
    }

    fn tellable(&self, id: &str) -> Vec<Word> {
        let Some(live) = self.threads.get(id) else {
            return Vec::new();
        };
        let (record, thread) = (&live.record, &live.record.thread);
        let away = thread.archived || thread.settled || thread.moved.is_some() || thread.limit.is_some();
        if live.held_back() || away || thread.status != Status::Idle || record.goes_on().is_some() {
            return Vec::new();
        }
        record.words.iter().filter(|w| !w.rests).cloned().collect()
    }
}

impl Hub {
    fn show(&self, threads: Vec<Thread>) {
        for thread in threads {
            let thread = Box::new(thread);
            self.emit(Event::Thread { thread });
        }
    }

    fn followed(&self) -> BTreeMap<String, Vec<Followed>> {
        let mut out: BTreeMap<String, Vec<Followed>> = BTreeMap::new();
        let world = self.world();
        for (own, live) in &world.threads {
            let record = &live.record;
            for helper in &record.thread.helpers {
                if let Some(errand) = record.errands.get(&helper.id).filter(|_| helper.runs()) {
                    let all = out.entry(helper.computer.clone()).or_default();
                    all.push((own.clone(), helper.clone(), errand.clone()));
                }
            }
        }
        out
    }

    fn hear_of(
        &self,
        there: &Computer,
        (own, was, before): &Followed,
        news: impl FnOnce(&mut Helper, &mut Errand) -> Vec<Entry>,
    ) {
        let same = |helper: &mut Helper, errand: &mut Errand, _: &mut Vec<Word>| {
            let same = errand == before && !helper.apart && (helper.stand, helper.since) == (was.stand, was.since);
            if same { news(helper, errand) } else { Vec::new() }
        };
        let mut world = self.world();
        if world.still_links(there) {
            world.change_helper((own, &was.id), &|e| self.emit(e), same).ok();
        }
    }

    fn answers(&self, there: &Computer, no: Option<&No>) {
        let (mut world, computer) = (self.world(), there.id.as_str());
        let was = world.away.get(computer).copied();
        let is = match no {
            None => None,
            Some(No::Old) => was.filter(Option::is_none),
            Some(No::Ended) => Some(None),
            Some(No::Down) => was.or(Some(Some(now()))),
        };
        if is == was || !world.still_links(there) {
            return;
        }
        world.away.remove(computer);
        world.away.extend(is.map(|is| (computer.to_owned(), is)));
        let changed = world.follow_links().unwrap_or_default();
        drop(world);
        self.show(changed);
    }

    fn look_one_by_one(&self, computer: &Computer, all: &[Followed]) {
        for one in all {
            let found = one.1.thread.as_ref().map(|thread| computer.read_one(thread));
            match found.transpose() {
                Ok(found) => self.hear_of(computer, one, |h, e| {
                    e.learn(h, found.flatten().map(plain), true, now())
                }),
                Err(No::Ended) => return self.answers(computer, Some(&No::Ended)),
                Err(_) => {}
            }
        }
    }

    /// Ask a computer how all the agents stand that work there for threads here, for at most `wait` seconds. Returns when it may be asked again.
    pub fn look_there(&self, computer: &str, wait: u64) -> u64 {
        let all = self.followed().remove(computer).unwrap_or_default();
        let Some(there) = self.computers().into_iter().find(|c| c.id == computer) else {
            return now() + LATER;
        };
        let mut pages: Vec<&[Followed]> = all.chunks(AT_ONCE).collect();
        if pages.is_empty() {
            pages.push(&[]);
        }
        for (n, page) in pages.iter().enumerate() {
            let last = n + 1 == pages.len() && !page.is_empty();
            let look = Look {
                wait: if last { wait } else { 0 },
                known: page.iter().map(|(_, h, e)| (once(&h.id), known(h, e))).collect(),
            };
            let told = there.seen(&look);
            self.answers(&there, told.as_ref().err());
            match told {
                Ok(mut told) => {
                    for one in *page {
                        let found = told.found.remove(&once(&one.1.id)).map(plain);
                        self.hear_of(&there, one, |h, e| e.learn(h, found, false, now()));
                    }
                }
                Err(no) => {
                    if matches!(no, No::Old) {
                        self.look_one_by_one(&there, &all);
                    }
                    return now() + LATER;
                }
            }
        }
        now()
    }

    /// Tell the agents here what became of the ones that work for them elsewhere, once each.
    pub fn tell_of_helpers(self: &Arc<Self>) {
        let ids: Vec<String> = {
            let world = self.world();
            let with = world.threads.iter().filter(|(_, l)| !l.record.words.is_empty());
            with.map(|(id, _)| id.clone()).collect()
        };
        for id in ids {
            let mut world = self.world();
            let Ok(watched) = world.watched() else { return };
            let mut words = world.tellable(&id);
            words.retain(|w| watched.contains(&w.computer));
            let Ok(live) = world.live(&id) else { continue };
            if words.is_empty() {
                continue;
            }
            let prompt = Held::new(message(&words, &live.record), Vec::new());
            let told = world.edit(&id, &|e| self.emit(e), |r| {
                r.words.retain(|w| w.rests && watched.contains(&w.computer));
                r.held.insert(0, prompt);
                r.due = true;
            });
            drop(world);
            if told.is_ok() {
                self.send_due(&id).ok();
            }
        }
    }

    /// Ask every computer where agents work for threads here, each at its own pace, and tell what is new.
    pub fn mind_helpers(self: &Arc<Self>) {
        let changed = self.world().follow_links().unwrap_or_default();
        self.show(changed);
        let mut computers: BTreeSet<String> = self.followed().into_keys().collect();
        computers.extend(self.world().away.keys().cloned());
        for computer in computers {
            if !self.crew.take(&computer, now()) {
                continue;
            }
            let hub = Arc::clone(self);
            std::thread::spawn(move || {
                let next = hub.look_there(&computer, WAIT);
                hub.crew.rest(&computer, next);
                hub.tell_of_helpers();
            });
        }
        self.tell_of_helpers();
    }
}
