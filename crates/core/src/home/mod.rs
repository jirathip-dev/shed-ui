#[cfg(test)]
mod cases;
mod draw;

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::board::Board;
use crate::deed::Stand;
use crate::fmt;
use crate::page::Action;

pub use draw::{Given, Subject, home, troubles};

/// The first screen: what went wrong, what runs and what is done. It holds only what an app draws.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub headline: Headline,
    /// What went wrong, then what needs the person.
    pub wrong: Vec<Happening>,
    /// What runs, the longest first.
    pub now: Vec<Happening>,
    pub cards: Vec<Card>,
    /// What was finished today, the latest first.
    pub done: Vec<Happening>,
    /// How many there are of each, also when not all are listed.
    pub count: Tally,
    /// How many of each are not listed. A failure never takes the place of a question.
    pub more: Tally,
}

/// The sentence at the top of Home.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Headline {
    pub text: String,
    /// The service's own sentence, while something is wrong and `text` is an agent's.
    pub still: Option<String>,
    /// Who wrote it; none: the service itself, from how things stand.
    pub by: Option<String>,
    /// The thread of who wrote it.
    pub thread: Option<String>,
    pub at: Option<u64>,
    pub actions: Vec<Action>,
}

impl Headline {
    /// Who wrote it and how long ago; none: nobody did.
    #[must_use]
    pub fn wrote(&self, now: u64) -> Option<String> {
        let by = self.by.as_ref()?;
        Some(match self.at {
            Some(at) => format!("{by} wrote this {}", fmt::since(now, at)),
            None => format!("{by} wrote this"),
        })
    }
}

/// One line of Home. Its texts are plain text, never Markdown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Happening {
    pub id: String,
    /// What gives it its drawing and its colour.
    pub stand: Stand,
    /// Said in that colour, such as `Needs you` or `Merged`.
    pub word: String,
    pub project: String,
    pub title: String,
    /// What follows the word.
    pub line: String,
    /// The error or the question itself, when an agent's words stand in `line`.
    pub why: String,
    pub since: u64,
    pub thread: Option<String>,
    pub place: Option<String>,
    pub link: Option<String>,
    /// Who wrote it, when it does not come from a thread or a pull request.
    pub by: Option<String>,
    pub actions: Vec<Action>,
}

impl Happening {
    /// What to call the way to its `place`.
    #[must_use]
    pub fn leads_to(&self) -> &'static str {
        let far = self.place.as_ref().is_some_and(|p| p.starts_with("far/"));
        if far {
            "Open its agent there"
        } else {
            "Open the pull request"
        }
    }
}

/// A card an agent or an app made.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub board: Board,
    /// The project of its thread, or the app that made it.
    pub about: String,
    pub actions: Vec<Action>,
}

/// How many entries each part of Home has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tally {
    pub failed: u32,
    pub asking: u32,
    pub now: u32,
    pub done: u32,
}

impl Tally {
    /// The number to put beside the word Home: what went wrong or, when nothing did, what asks the person.
    #[must_use]
    pub const fn led(self) -> u32 {
        if self.failed > 0 { self.failed } else { self.asking }
    }

    /// What stands below the entries that wait for the person, those that run and those that are done, when more are left out.
    #[must_use]
    pub fn left_out(self) -> [Option<String>; 3] {
        [self.failed + self.asking, self.now, self.done].map(|n| (n > 0).then(|| format!("and {n} more")))
    }
}

impl Home {
    /// The one sentence below the headline while there is nothing else to show.
    #[must_use]
    pub fn calm(&self) -> Option<&'static str> {
        let quiet = self.wrong.is_empty() && self.now.is_empty() && self.cards.is_empty() && self.done.is_empty();
        quiet.then_some("Nothing runs and nothing waits for you.")
    }
}

/// Who wrote something on Home.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Who {
    pub name: String,
    pub thread: Option<String>,
    /// The id of an app outside.
    pub app: Option<String>,
}

/// A text on Home, until it ends.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saying {
    pub text: String,
    pub by: Who,
    pub at: u64,
    pub until: u64,
    /// The ids of what was wrong when it was written.
    pub knew: Vec<String>,
}

/// An entry for work that is no thread here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    pub id: String,
    pub wrong: bool,
    pub project: String,
    pub title: String,
    pub word: String,
    pub line: String,
    pub link: Option<String>,
    pub by: Who,
    pub at: u64,
    pub until: u64,
}

/// Everything agents and apps wrote on Home.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Written {
    pub headline: Option<Saying>,
    /// The lines under threads, by the thread's id.
    pub lines: BTreeMap<String, Saying>,
    pub entries: Vec<Own>,
    /// Who made the cards that belong to no thread, by the card's id.
    pub cards: BTreeMap<String, Who>,
}

/// Read a Home, or none when a newer service sends what this app does not know.
pub fn lenient<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Home>, D::Error> {
    let raw = Option::<serde_json::Value>::deserialize(from)?;
    Ok(raw.and_then(|raw| serde_json::from_value(raw).ok()))
}

/// A text as one line of plain words, at most `most` characters long.
#[must_use]
pub fn plain(text: &str, most: usize) -> String {
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let kept: String = text
        .chars()
        .filter(|c| c.is_whitespace() || !(c.is_control() || turns(*c)))
        .collect();
    let line = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= most {
        return line;
    }
    let cut: String = line.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, Snapshot, Store};

    #[test]
    fn text_of_an_agent_becomes_one_plain_line() {
        assert_eq!(plain(" All\n\t**fine** \u{202e}now\u{0} ", 40), "All **fine** now");
        assert_eq!(plain("abcdef ghi", 8), "abcdef…");
    }

    #[test]
    fn an_older_service_has_no_home_and_a_newer_one_never_breaks_the_rest() {
        let of = |home: &str| {
            let text = format!(
                r#"{{"host": "h", "version": "1", "projects": [], "threads": [], "agents": [],
                "defaults": {{"access": "ask", "worktree": false}}{home}}}"#
            );
            serde_json::from_str::<Snapshot>(&text).unwrap()
        };
        assert_eq!(of("").home, None);
        assert_eq!(of(r#", "home": {"wrong": 7}"#).home, None);
        let new = of(r#", "home": {"headline": {"text": "Hm", "mood": 1}, "now": [{"stand": "dreaming"}]}"#);
        let home = new.home.unwrap();
        assert_eq!((home.headline.text.as_str(), home.now[0].stand), ("Hm", Stand::Working));
        let mut store = Store::default();
        let event = Event::Home {
            home: Box::new(home.clone()),
        };
        let wire = serde_json::to_string(&event).unwrap();
        store.apply(serde_json::from_str(&wire).unwrap());
        assert_eq!(store.snapshot.home, Some(home));
    }

    #[test]
    fn home_says_who_wrote_when_and_one_sentence_when_nothing_happens() {
        let mut home = Home::default();
        assert!(home.calm().is_some() && home.headline.wrote(9).is_none());
        home.headline.by = Some("Control".into());
        home.headline.at = Some(1_000);
        assert_eq!(home.headline.wrote(1_120).as_deref(), Some("Control wrote this 2m ago"));
        home.done.push(Happening::default());
        assert_eq!(home.calm(), None);
        let tally = |failed, asking| Tally {
            failed,
            asking,
            ..Tally::default()
        };
        assert_eq!([tally(1, 3), tally(0, 3), tally(0, 0)].map(Tally::led), [1, 3, 0]);
    }
}
