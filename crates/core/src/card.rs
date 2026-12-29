use serde::{Deserialize, Serialize};

use crate::page::Tone;

/// A card that an agent made before cards were removed. Only old conversations hold one, and it is there to read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// Not `id` in JSON, where it sits beside the one of its timeline entry.
    #[serde(rename = "board")]
    pub id: String,
    pub title: String,
    pub thread: String,
    pub written: u64,
    pub parts: Vec<Slab>,
}

/// One line of a card, from the top down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum Slab {
    Text {
        text: String,
        #[serde(default)]
        big: bool,
        #[serde(default)]
        tone: Tone,
    },
    Fact {
        name: String,
        value: String,
        #[serde(default)]
        tone: Tone,
    },
    Gauge {
        name: String,
        percent: u32,
        #[serde(default)]
        about: String,
        #[serde(default)]
        tone: Tone,
    },
    Check {
        name: String,
        #[serde(default)]
        on: bool,
    },
    Count {
        name: String,
        #[serde(default)]
        count: i64,
    },
    Button {
        name: String,
        push: Push,
    },
}

/// What a card's button did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Push {
    Open(String),
    Say(String),
    Run(String),
}

impl Slab {
    fn line(&self) -> Option<String> {
        Some(match self {
            Self::Text { text, .. } => text.clone(),
            Self::Fact { name, value, .. } => format!("{name}: {value}"),
            Self::Gauge {
                name, percent, about, ..
            } if about.is_empty() => format!("{name}: {percent}%"),
            Self::Gauge { name, about, .. } => format!("{name}: {about}"),
            Self::Check { name, on } => format!("{name}: {}", if *on { "done" } else { "not done" }),
            Self::Count { name, count } => format!("{name}: {count}"),
            Self::Button {
                name,
                push: Push::Open(url),
            } => format!("{name}: {url}"),
            Self::Button { .. } => return None,
        })
    }
}

impl Card {
    /// What it says, as plain text with its title first. A button that did something is left out.
    #[must_use]
    pub fn text(&self) -> String {
        let lines = self.parts.iter().filter_map(Slab::line);
        std::iter::once(self.title.clone())
            .chain(lines)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The same card with nothing but text in it, for an app that still draws cards.
    #[must_use]
    pub fn only_text(self) -> Self {
        let text = |text| Slab::Text {
            text,
            big: false,
            tone: Tone::default(),
        };
        Self {
            parts: self.parts.iter().filter_map(Slab::line).map(text).collect(),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::timeline::{Noise, Row, rows};
    use crate::{Body, Item};

    const SAVED: &str = r#"{"id":7,"at":1,"type":"board","board":"b1","title":"Trip","thread":"t","written":5,"parts":[
        {"part":"text","text":"All **set**","big":true,"tone":"good"},
        {"part":"fact","name":"Gate","value":"B4"},
        {"part":"gauge","name":"Packed","percent":75},{"part":"gauge","name":"Seats","percent":50,"about":"2 of 4"},
        {"part":"check","name":"Passport","on":true},{"part":"check","name":"Visa"},
        {"part":"count","name":"Bags","count":2},
        {"part":"button","name":"Refresh","push":{"say":"Look again"}},
        {"part":"button","name":"Map","push":{"open":"https://example.com/map"}}]}"#;
    const TEXT: &str = "Trip\nAll **set**\nGate: B4\nPacked: 75%\nSeats: 2 of 4\nPassport: done\nVisa: not done\n\
                        Bags: 2\nMap: https://example.com/map";

    #[test]
    fn a_saved_card_is_a_plain_text_of_its_conversation_also_where_the_work_is_folded() {
        let card: Item = serde_json::from_str(SAVED).unwrap();
        let again = serde_json::to_string(&card).unwrap();
        assert_eq!(serde_json::from_str::<Item>(&again).unwrap(), card);
        let item = |id, body| Item { id, at: 0, body };
        let user = Body::User {
            text: "Make one".into(),
            files: Vec::new(),
        };
        let end = Body::TurnEnd {
            secs: 5,
            reason: "end_turn".into(),
        };
        let work = Body::Tool(crate::Tool::default());
        let turn = [item(1, user), card, item(8, work), item(9, end)];
        let note = Row::Note {
            id: 7,
            text: TEXT.into(),
        };
        for noise in [Noise::All, Noise::Failed, Noise::Quiet, Noise::Zen] {
            let shown = rows(&turn, &BTreeSet::new(), noise);
            assert!(shown.contains(&note), "{noise:?} {shown:?}");
        }
    }

    #[test]
    fn an_app_that_still_draws_cards_gets_one_without_buttons() {
        let Body::Card(card) = serde_json::from_str::<Item>(SAVED).unwrap().body else {
            panic!()
        };
        let plain = card.clone().only_text();
        assert_eq!((plain.text(), plain.id.as_str()), (card.text(), "b1"));
        assert!(plain.parts.iter().all(|p| matches!(p, Slab::Text { .. })));
    }
}
