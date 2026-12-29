use shed_ui_core::card::Card;
use shed_ui_core::{Body, Item};

use crate::auth::hash;
use crate::db::Db;
use crate::fold::{Change, Fold};
use crate::{Error, now};

const SAVED: &str = "boards";
const MISSED: &str = "cards without an entry";
const SETTLED: &str = "cards settled";

/// The cards that a version before this one saved, and that it would still have brought into their conversations when it showed them.
pub struct Late {
    cards: Vec<Card>,
    missed: Vec<String>,
    seal: Option<String>,
}

fn is(item: &Item, id: &str) -> bool {
    matches!(&item.body, Body::Card(card) if card.id == id)
}

impl Late {
    /// None once they were brought in, until an older version changes one again.
    pub fn read(db: &Db) -> Result<Self, Error> {
        let raw = db.raw(SAVED)?.unwrap_or_default();
        let seal = hash(&String::from_utf8_lossy(&raw));
        if raw.is_empty() || db.legible(SETTLED)?.is_some_and(|s| s == seal.as_str()) {
            return Ok(Self {
                cards: Vec::new(),
                missed: Vec::new(),
                seal: None,
            });
        }
        let all: Vec<serde_json::Value> = serde_json::from_slice(&raw).unwrap_or_default();
        let missed = db.legible(MISSED)?.and_then(|m| serde_json::from_value(m).ok());
        Ok(Self {
            cards: all.into_iter().filter_map(|c| serde_json::from_value(c).ok()).collect(),
            missed: missed.unwrap_or_default(),
            seal: Some(seal),
        })
    }

    /// The entries of a thread that change, or that are new.
    pub fn of(&self, db: &Db, thread: &str) -> Result<Vec<Item>, Error> {
        let mut own = self.cards.iter().filter(|c| c.thread == thread).peekable();
        if own.peek().is_none() {
            return Ok(Vec::new());
        }
        let (mut fold, mut changed) = (Fold::new(db.items(thread)?, None), Vec::new());
        for card in own {
            let body = Body::Card(card.clone());
            let mut there = fold.items.iter().filter(|i| is(i, &card.id)).peekable();
            if there.peek().is_some() {
                let old = there.filter(|i| i.body != body);
                changed.extend(old.map(|i| Item {
                    body: body.clone(),
                    ..i.clone()
                }));
            } else if self.missed.contains(&card.id)
                && let Change::Item(item) = fold.add(now(), body)
            {
                changed.push(item);
            }
        }
        Ok(changed)
    }

    /// Remember that all of them were brought in.
    pub fn settled(&self, db: &Db) -> Result<(), Error> {
        self.seal.as_ref().map_or(Ok(()), |seal| db.set(SETTLED, seal))
    }
}
