use serde::{Deserialize, Serialize};

use crate::page::Tone;

/// The most parts a widget has room for.
pub const ROOM: usize = 20;
const LONGEST: usize = 300;

/// A widget an agent made, for a thread and the phone's Home Screen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    /// Not `id` in JSON, where it sits beside the one of its timeline entry.
    #[serde(rename = "board")]
    pub id: String,
    pub title: String,
    /// The thread it belongs to.
    pub thread: String,
    pub written: u64,
    pub parts: Vec<Slab>,
}

/// One line of a widget, from the top down.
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

/// What a widget's button does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Push {
    Open(String),
    Say(String),
    Run(String),
}

/// What a person changes on a widget without its agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Poke {
    Tick(bool),
    Add(i32),
}

impl Slab {
    /// What it is called, or says.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Text { text: name, .. }
            | Self::Fact { name, .. }
            | Self::Gauge { name, .. }
            | Self::Check { name, .. }
            | Self::Count { name, .. }
            | Self::Button { name, .. } => name,
        }
    }

    fn wrong(&self) -> Option<&'static str> {
        let far = |text: &str| text.chars().count() > LONGEST;
        match self {
            _ if self.name().trim().is_empty() => Some("needs a name or a text"),
            _ if far(self.name()) => Some("is too long"),
            Self::Fact { value: text, .. } | Self::Gauge { about: text, .. } if far(text) => Some("is too long"),
            Self::Gauge { percent, .. } if *percent > 100 => Some("goes from 0 to 100 percent"),
            Self::Button {
                push: Push::Open(url), ..
            } if !url.starts_with("https://") && !url.starts_with("http://") => Some("can open web pages only"),
            Self::Button {
                push: Push::Say(text) | Push::Run(text),
                ..
            } if text.trim().is_empty() => Some("has nothing to do"),
            _ => None,
        }
    }
}

impl Board {
    /// What is wrong with it, for the agent that wrote it.
    #[must_use]
    pub fn wrong(&self) -> Option<String> {
        if self.title.trim().is_empty() {
            return Some("Give it a title".into());
        }
        if self.parts.is_empty() || self.parts.len() > ROOM {
            return Some(format!("Give it 1 to {ROOM} parts"));
        }
        let wrong = self.parts.iter().find_map(|p| Some((p.name(), p.wrong()?)));
        wrong.map(|(name, why)| format!("“{name}” {why}"))
    }

    /// Change a part that still has its name and its place. The answer says whether it was there.
    pub fn poke(&mut self, at: u32, name: &str, poke: Poke) -> bool {
        let part = usize::try_from(at).ok().and_then(|at| self.parts.get_mut(at));
        match (part.filter(|p| p.name() == name), poke) {
            (Some(Slab::Check { on, .. }), Poke::Tick(now)) => *on = now,
            (Some(Slab::Count { count, .. }), Poke::Add(by)) => *count = count.saturating_add(i64::from(by)),
            _ => return false,
        }
        true
    }

    /// What its button does, while it still has its name and its place.
    #[must_use]
    pub fn push(&self, at: u32, name: &str) -> Option<&Push> {
        match usize::try_from(at).ok().and_then(|at| self.parts.get(at))? {
            Slab::Button { name: own, push } if own == name => Some(push),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(parts: &str) -> Board {
        Board {
            title: "Trip".into(),
            parts: serde_json::from_str(parts).unwrap(),
            ..Board::default()
        }
    }

    #[test]
    fn a_tap_counts_only_where_the_part_still_is() {
        let mut trip = board(
            r#"[{"part":"check","name":"Passport"},{"part":"count","name":"Bags","count":2},
                {"part":"button","name":"Refresh","push":{"say":"Look again"}}]"#,
        );
        assert_eq!(trip.wrong(), None);
        assert!(trip.poke(0, "Passport", Poke::Tick(true)) && trip.poke(1, "Bags", Poke::Add(-1)));
        assert!(!trip.poke(1, "Passport", Poke::Tick(false)) && !trip.poke(9, "Bags", Poke::Add(1)));
        assert!(!trip.poke(0, "Passport", Poke::Add(1)));
        assert_eq!(
            trip.parts[0],
            Slab::Check {
                name: "Passport".into(),
                on: true
            }
        );
        assert!(matches!(trip.parts[1], Slab::Count { count: 1, .. }));
        assert_eq!(trip.push(2, "Refresh"), Some(&Push::Say("Look again".into())));
        assert_eq!(trip.push(2, "Other"), None);
    }

    #[test]
    fn a_timeline_entry_keeps_its_own_number() {
        let entry = crate::Item {
            id: 7,
            at: 1,
            body: crate::Body::Board(Board {
                id: "b".into(),
                ..Board::default()
            }),
        };
        let wire = serde_json::to_string(&entry).unwrap();
        assert_eq!(serde_json::from_str::<crate::Item>(&wire).unwrap(), entry);
    }

    #[test]
    fn a_widget_that_cannot_be_shown_is_refused() {
        for (parts, why) in [
            ("[]", "1 to 20"),
            (r#"[{"part":"text","text":" "}]"#, "needs"),
            (r#"[{"part":"gauge","name":"Disk","percent":140}]"#, "0 to 100"),
            (
                r#"[{"part":"button","name":"Go","push":{"open":"file:///etc"}}]"#,
                "web pages",
            ),
            (r#"[{"part":"button","name":"Go","push":{"run":""}}]"#, "nothing to do"),
        ] {
            assert!(board(parts).wrong().unwrap().contains(why), "{parts}");
        }
    }
}
