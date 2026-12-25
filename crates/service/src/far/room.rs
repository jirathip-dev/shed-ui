use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shed_ui_core::{Event, Fleet, Named};

use super::{Computer, PLACE};
use crate::health::Reading;
use crate::hub::{Hub, World};
use crate::outside::Level;
use crate::{Error, now};

const SPREAD: &str = "spread";
const ONLINE: &str = "online";
const SLOT: u64 = 5 * 60;
const DAY: u64 = 24 * 60 * 60 / SLOT;
const DAYS: u64 = 3;
const MOST_OF_A_DAY: usize = 22 * 60 / 5;
const BUSY: f64 = 0.95;
const TIGHT: f64 = 5.;

/// How much a computer can take on, as it says itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Room {
    /// Free processors times the share of free memory; nothing: too busy.
    pub score: f64,
    /// It is rarely off.
    pub stays: bool,
}

/// How gladly new threads go to a computer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weight {
    Prefer,
    #[default]
    Normal,
    Less,
    Never,
}

impl Weight {
    pub const ALL: [(Self, &str, &str, f64); 4] = [
        (Self::Prefer, "prefer", "Preferred", 2.),
        (Self::Normal, "normal", "Normal", 1.),
        (Self::Less, "less", "Less often", 0.5),
        (Self::Never, "never", "Only when you choose it", 0.),
    ];

    pub fn named(id: &str) -> Option<Self> {
        Self::ALL.iter().find(|w| w.1 == id).map(|w| w.0)
    }

    fn known(self) -> (&'static str, &'static str, f64) {
        let found = Self::ALL.iter().find(|w| w.0 == self);
        found.map_or(("", "", 0.), |w| (w.1, w.2, w.3))
    }

    pub fn id(self) -> &'static str {
        self.known().0
    }

    pub fn name(self) -> &'static str {
        self.known().1
    }
}

/// How new threads are shared out. The empty id is this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spread {
    pub on: bool,
    weights: BTreeMap<String, Weight>,
}

impl Spread {
    pub fn weight(&self, id: &str) -> Weight {
        self.weights.get(id).copied().unwrap_or_default()
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Online {
    since: u64,
    slots: Vec<u64>,
}

impl Online {
    fn mark(&mut self, now: u64) -> bool {
        let slot = now / SLOT;
        if self.slots.last() == Some(&slot) {
            return false;
        }
        if self.slots.is_empty() || self.since > slot {
            self.since = slot;
        }
        self.slots.retain(|s| *s < slot && *s + DAYS * DAY >= slot);
        self.slots.push(slot);
        true
    }

    fn stays(&self, now: u64) -> bool {
        let end = now / SLOT;
        let days = (1..=DAYS).filter_map(|day| Some((end.checked_sub(day * DAY)?, day)));
        let known = days.filter(|(from, _)| *from >= self.since);
        let off = known.filter(|(from, _)| {
            let there = self.slots.iter().filter(|s| (*from..from + DAY).contains(s));
            there.count() < MOST_OF_A_DAY
        });
        off.count() < 2
    }
}

fn score(reading: &Reading) -> f64 {
    let (Some(memory), Some(load), Some(processors)) = (reading.memory, reading.lately, reading.processors) else {
        return 0.;
    };
    if load >= BUSY || memory <= TIGHT || reading.pressed {
        return 0.;
    }
    processors * (1. - load) * memory / 100.
}

/// The one with the most room; one that is often off only when no other has any.
pub fn best<T>(all: impl IntoIterator<Item = (T, Room, Weight)>) -> Option<T> {
    let fits = all
        .into_iter()
        .map(|(who, room, weight)| (who, room.stays, room.score * weight.known().2));
    let fits = fits.filter(|(_, _, score)| score.is_finite() && *score > 0.);
    let more = |a: &(T, bool, f64), b: &(T, bool, f64)| (a.1.cmp(&b.1)).then(a.2.total_cmp(&b.2));
    fits.max_by(more).map(|(who, ..)| who)
}

/// What the clients know about the linked computers.
pub fn fleet(world: &World) -> Fleet {
    let all: Vec<Computer> = world.db.get(PLACE).ok().flatten().unwrap_or_default();
    let spread: Spread = world.db.get(SPREAD).ok().flatten().unwrap_or_default();
    let may = all.into_iter().filter(|c| c.level > Level::Read);
    Fleet {
        computers: may.map(|c| Named { id: c.id, name: c.name }).collect(),
        spread: spread.on,
    }
}

impl Hub {
    pub fn spread(&self) -> Spread {
        self.world().db.get(SPREAD).ok().flatten().unwrap_or_default()
    }

    pub fn spread_out(&self, on: bool) -> Result<(), Error> {
        let spread = Spread { on, ..self.spread() };
        self.world().db.set(SPREAD, &spread)?;
        self.emit(Event::Resync);
        Ok(())
    }

    /// Say how gladly new threads go to a computer.
    pub fn weigh(&self, id: &str, weight: Weight) -> Result<(), Error> {
        let mut spread = self.spread();
        spread.weights.insert(id.to_owned(), weight);
        self.world().db.set(SPREAD, &spread)
    }

    /// Remember that this computer is on now.
    pub fn mark_online(&self, now: u64) -> Result<(), Error> {
        let world = self.world();
        let mut online: Online = world.db.get(ONLINE)?.unwrap_or_default();
        if online.mark(now) {
            world.db.set(ONLINE, &online)?;
        }
        Ok(())
    }

    /// How much more this computer can take on.
    pub fn room(&self) -> Room {
        let online: Option<Online> = self.world().db.get(ONLINE).ok().flatten();
        let last = self.health.past().back().map(|(_, reading)| reading.clone());
        Room {
            score: score(&last.unwrap_or_else(|| Reading::now(&self.config.data))),
            stays: online.is_none_or(|o| o.stays(now())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_that_is_off_every_night_does_not_stay() {
        let on = |from: u64, to: u64, hours: u64| {
            let mut online = Online::default();
            for slot in (from * DAY..to * DAY).filter(|s| s % DAY < hours * 12) {
                assert!(online.mark(slot * SLOT) && !online.mark(slot * SLOT));
            }
            online.stays(to * DAY * SLOT)
        };
        assert!(on(10, 13, 24) && on(10, 13, 23));
        assert!(!on(10, 13, 9));
        assert!(on(10, 11, 9), "one day says nothing yet");
    }

    #[test]
    fn a_busy_or_full_computer_has_no_room() {
        let calm = Reading {
            memory: Some(50.),
            lately: Some(0.5),
            processors: Some(8.),
            ..Reading::default()
        };
        assert!((score(&calm) - 2.).abs() < 0.001);
        let with = |change: fn(&mut Reading)| {
            let mut reading = calm.clone();
            change(&mut reading);
            score(&reading) > 0.
        };
        assert!(!with(|r| r.lately = Some(0.96)) && !with(|r| r.memory = Some(5.)));
        assert!(!with(|r| r.pressed = true) && !with(|r| r.memory = None));
    }

    #[test]
    fn the_one_with_the_most_room_wins_and_a_laptop_only_alone() {
        let room = |score, stays| Room { score, stays };
        let pick = |all: &[(&'static str, Room, Weight)]| best(all.iter().copied());
        let (server, laptop) = (room(2., true), room(9., false));
        assert_eq!(
            pick(&[("server", server, Weight::Normal), ("laptop", laptop, Weight::Prefer)]),
            Some("server")
        );
        assert_eq!(
            pick(&[("server", server, Weight::Never), ("laptop", laptop, Weight::Normal)]),
            Some("laptop")
        );
        assert_eq!(
            pick(&[("a", room(3., true), Weight::Less), ("b", server, Weight::Normal)]),
            Some("b")
        );
        assert_eq!(pick(&[("a", room(0., true), Weight::Prefer)]), None);
    }
}
