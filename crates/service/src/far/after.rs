use std::collections::VecDeque;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use reqwest::StatusCode as Code;
use serde::{Deserialize, Serialize};
use shed_ui_core::{Body, Event, Moved};

use super::arrive::given;
use super::send::Arrived;
use super::{Computer, QUICK, client};
use crate::db::{Held, Record, Right};
use crate::hub::Hub;
use crate::outside::{MOST, Outsider};
use crate::{Error, fail, now};

const GIVEN_UP: &str = "moves given up";
const RECEIVED: &str = "moves received";
const KNOWN: usize = 300;
const PAUSE: u64 = 60;
const LONGEST: usize = 64;
const KEPT: u64 = 30 * 86_400;

/// A move that the other computer did not confirm yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Way {
    pub id: String,
    pub computer: String,
    /// When it was asked about last; never again at the largest number.
    pub asked: u64,
    /// What its agent goes on with over there, or here when it does not arrive.
    #[serde(default)]
    pub next: Option<String>,
    /// What its agent might do when it wrote that.
    #[serde(default)]
    pub right: Right,
}

impl Way {
    /// What its agent was to go on with, as it waits here when the thread stays.
    pub fn words(self) -> Option<Held> {
        Held::after_move(self.next, self.right)
    }
}

pub(super) enum Said {
    There(String),
    Never,
    Unknown,
}

pub(super) fn new_way() -> Result<String, Error> {
    Ok(format!("t{}-{}", now(), crate::auth::new_id()?))
}

fn begun(receipt: &str) -> Option<u64> {
    let id = receipt.rsplit(' ').next()?;
    id.strip_prefix('t')?.split_once('-')?.0.parse().ok()
}

pub(super) fn fresh(receipt: &str) -> bool {
    begun(receipt).is_none_or(|at| at + KEPT > now())
}

fn thin<T>(all: &mut VecDeque<T>, name: impl Fn(&T) -> &str) {
    all.retain(|one| fresh(name(one)));
    let old = all.iter().filter(|one| begun(name(one)).is_none()).count();
    let mut over = old.saturating_sub(KNOWN);
    all.retain(|one| {
        let goes = over > 0 && begun(name(one)).is_none();
        over -= usize::from(goes);
        !goes
    });
}

pub(super) fn moving(thread: &str) -> String {
    format!("move {thread}")
}

pub(super) fn receipt(who: &Outsider, id: &str) -> String {
    format!("came {} {id}", who.computer.as_deref().unwrap_or_default())
}

pub(super) fn unknown(name: &str) -> String {
    format!(
        "{name} cannot say whether this thread arrived. Look there. If it did not, choose Continue on another computer \
         and then Go on here"
    )
}

impl Computer {
    pub(super) fn silent(&self) -> String {
        format!(
            "{} did not say yet whether the thread arrived. It is asked once a minute",
            self.name
        )
    }

    pub(super) fn has(&self, thread: &str) -> Moved {
        Moved {
            name: self.name.clone(),
            place: format!("far/{}/{thread}", self.id),
        }
    }

    pub(super) fn ask_after(&self, id: &str) -> Result<Said, Error> {
        let sent = client(QUICK)?.post(format!("{}/outside/brought", self.url));
        let sent = sent.bearer_auth(&self.token).header(MOST, self.level.id());
        let answer = sent.body(id.to_owned()).send();
        let answer = answer.map_err(|_| Error(format!("{} does not answer", self.name)))?;
        match answer.status() {
            Code::OK => {
                let text = answer.text().map_err(|e| Error(e.to_string()))?;
                let arrived: Option<Arrived> = serde_json::from_str(&text)?;
                Ok(arrived.map_or(Said::Never, |a| Said::There(a.thread)))
            }
            Code::UNAUTHORIZED | Code::NOT_FOUND | Code::METHOD_NOT_ALLOWED => Ok(Said::Unknown),
            other => fail(format!("{} answers {other}", self.name)),
        }
    }
}

/// Say whether a thread arrived. One that did not is refused from now on.
pub async fn brought(State(hub): State<Arc<Hub>>, request: Request) -> Response {
    let (who, bytes) = match given(&hub, request, LONGEST).await {
        Ok(given) => given,
        Err(no) => return no,
    };
    let done = tokio::task::spawn_blocking(move || hub.arrival(&who, &String::from_utf8_lossy(&bytes))).await;
    match done {
        Ok(Ok(Said::There(thread))) => Json(Some(Arrived { thread })).into_response(),
        Ok(Ok(Said::Never)) => Json(None::<Arrived>).into_response(),
        Ok(Ok(Said::Unknown)) => StatusCode::NOT_FOUND.into_response(),
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

impl Hub {
    fn arrival(&self, who: &Outsider, id: &str) -> Result<Said, Error> {
        let name = receipt(who, id);
        let _alone = self.doing.alone(&name);
        if let Some(thread) = self.received(&name)? {
            return Ok(Said::There(thread));
        }
        if !fresh(&name) {
            return Ok(Said::Unknown);
        }
        let world = self.world();
        let mut all: VecDeque<String> = world.db.get(GIVEN_UP)?.unwrap_or_default();
        if !all.contains(&name) {
            all.push_back(name);
            thin(&mut all, |name| name);
            world.db.set(GIVEN_UP, &all)?;
        }
        Ok(Said::Never)
    }

    pub(super) fn received(&self, name: &str) -> Result<Option<String>, Error> {
        if let Some(thread) = self.taker(name) {
            return Ok(Some(thread.id));
        }
        let all: VecDeque<(String, String)> = self.world().db.get(RECEIVED)?.unwrap_or_default();
        Ok(all.into_iter().find(|(n, _)| n == name).map(|(_, thread)| thread))
    }

    pub(super) fn edit_with_receipt(
        &self,
        thread: &str,
        name: &str,
        change: impl FnOnce(&mut Record),
    ) -> Result<(), Error> {
        let mut world = self.world();
        world.catch_up()?;
        let mut all: VecDeque<(String, String)> = world.db.get(RECEIVED)?.unwrap_or_default();
        all.push_back((name.to_owned(), thread.to_owned()));
        thin(&mut all, |(name, _)| name);
        let mut record = world.live(thread)?.record.clone();
        change(&mut record);
        world.db.save_with(&record, RECEIVED, &all)?;
        self.emit(Event::Thread {
            thread: Box::new(record.thread.clone()),
        });
        world.live(thread)?.record = record;
        Ok(())
    }

    pub(super) fn gave_up(&self, name: &str) -> Result<bool, Error> {
        let all: VecDeque<String> = self.world().db.get(GIVEN_UP)?.unwrap_or_default();
        Ok(all.iter().any(|n| n == name))
    }

    pub(super) fn settle_move(
        &self,
        id: &str,
        way: &str,
        there: Option<Moved>,
        note: Option<String>,
    ) -> Result<bool, Error> {
        let mut world = self.world();
        if world.live(id)?.record.way.as_ref().is_none_or(|w| w.id != way) {
            return Ok(false);
        }
        let emit = |e| self.emit(e);
        world.edit(id, &emit, |r| {
            let next = r.way.take().and_then(Way::words);
            r.stay_with(next.filter(|_| there.is_none() && note.is_some()));
            r.thread.settled |= there.is_some();
            r.thread.unread &= there.is_none();
            r.thread.moved = there;
        })?;
        self.emit(world.live(id)?.waits(id));
        if let Some(text) = note {
            world.say(id, &emit, Body::Note { text })?;
        }
        Ok(true)
    }

    pub(super) fn ask_later(&self, id: &str, way: &str, asked: u64, note: Option<String>) -> Result<(), Error> {
        let mut world = self.world();
        if world.live(id)?.record.way.as_ref().is_none_or(|w| w.id != way) {
            return Ok(());
        }
        world.keep(id, |r| r.way.iter_mut().for_each(|w| w.asked = asked))?;
        match note {
            Some(text) => world.say(id, &|e| self.emit(e), Body::Note { text }).map(drop),
            None => Ok(()),
        }
    }

    /// Ask the other computers about the moves they did not confirm, each one once a minute.
    pub fn follow_moves(&self, now: u64) {
        let due = |r: &&Record| r.way.as_ref().is_some_and(|w| w.asked.saturating_add(PAUSE) <= now);
        let due: Vec<String> = {
            let world = self.world();
            let records = world.threads.values().map(|l| &l.record);
            records.filter(due).map(|r| r.thread.id.clone()).collect()
        };
        for id in due {
            self.follow_move(&id).ok();
        }
    }

    fn follow_move(&self, id: &str) -> Result<(), Error> {
        let Some(_alone) = self.doing.free(&moving(id)) else {
            return Ok(());
        };
        let record = self.world().live(id)?.record.clone();
        let Some(way) = record.way else { return Ok(()) };
        let computer = self.computers().into_iter().find(|c| c.id == way.computer);
        let said = computer.as_ref().map_or(Ok(Said::Unknown), |c| c.ask_after(&way.id));
        let name = record.thread.moved.map_or_default(|m| m.name);
        match (said, computer) {
            (Ok(Said::There(thread)), Some(computer)) => {
                self.settle_move(id, &way.id, Some(computer.has(&thread)), None)?;
            }
            (Ok(Said::Never), _) => {
                let text = format!("This thread did not arrive on {name}, so it goes on here");
                self.settle_move(id, &way.id, None, Some(text))?;
            }
            (Ok(_), _) => self.ask_later(id, &way.id, u64::MAX, Some(unknown(&name)))?,
            (Err(_), _) => self.ask_later(id, &way.id, now(), None)?,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_became_of_a_move_is_known_as_long_as_it_can_still_be_asked_for() {
        let name = |at: u64, n: usize| format!("came abc t{at}-{n:x}");
        let mut all: VecDeque<String> = (0..KNOWN + 5).map(|n| name(now(), n)).collect();
        all.push_front(name(now() - KEPT, 0));
        all.extend((0..KNOWN + 2).map(|n| format!("came abc {n:016}")));
        assert!(!fresh(&all[0]) && fresh(&all[1]) && fresh("came abc 1234567890123456"));
        thin(&mut all, |name| name);
        let (new, old): (Vec<_>, Vec<_>) = all.iter().partition(|name| begun(name).is_some());
        assert_eq!((new.len(), old.len()), (KNOWN + 5, KNOWN));
        assert_eq!(old[0], "came abc 0000000000000002");
    }
}
