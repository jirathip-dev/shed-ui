use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use super::{Record, Right};

/// What a prompt of the service to the control thread is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum News {
    Lines(Vec<u64>),
    Closing,
}

/// A prompt with what is attached to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Saved")]
pub struct Held {
    /// What tells it from every other one, also from one with the same words. It never changes.
    pub key: u64,
    pub text: String,
    pub files: Vec<String>,
    /// The name its client gave it, by which it knows one that comes twice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub once: Option<String>,
    /// It goes out only when the person sends it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub by_hand: bool,
    /// It was queued when the person stopped the thread, and stays until the person goes on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub rests: bool,
    /// What the service tells the control thread with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub news: Option<News>,
    /// The agent, the task or the app that sent it by itself. What waits of one sender goes in order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// What it may do at an agent that acts without asking.
    pub right: Right,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) link: Option<crate::outside::StartLink>,
    /// It waits for the person only because its sender has to ask first and the agent may not.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub barred: bool,
    /// The senders of the messages that were put together in it, one for each.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub all: Vec<String>,
    /// The key it had when it came, when it has another one by now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first: Option<u64>,
}

#[derive(Deserialize)]
struct Saved {
    #[serde(default)]
    key: u64,
    text: String,
    files: Vec<String>,
    #[serde(default)]
    once: Option<String>,
    #[serde(default)]
    by_hand: bool,
    #[serde(default)]
    alone: Option<bool>,
    #[serde(default)]
    rests: bool,
    #[serde(default)]
    news: Option<News>,
    #[serde(default)]
    by: Option<String>,
    #[serde(default)]
    right: Right,
    #[serde(default)]
    link: Option<crate::outside::StartLink>,
    #[serde(default)]
    barred: bool,
    #[serde(default)]
    all: Vec<String>,
    #[serde(default)]
    first: Option<u64>,
}

impl From<Saved> for Held {
    fn from(saved: Saved) -> Self {
        Self {
            key: saved.key,
            text: saved.text,
            files: saved.files,
            once: saved.once,
            by_hand: saved.by_hand || saved.alone == Some(true),
            rests: saved.rests,
            news: saved.news,
            right: saved.right,
            link: saved.link,
            barred: saved.barred,
            by: saved.by,
            all: saved.all,
            first: saved.first,
        }
    }
}

impl Default for Held {
    fn default() -> Self {
        Self {
            key: new_key(),
            text: String::new(),
            files: Vec::new(),
            once: None,
            by_hand: false,
            rests: false,
            news: None,
            by: None,
            right: Right::Asks,
            link: None,
            barred: false,
            all: Vec::new(),
            first: None,
        }
    }
}

const REPORT: &str = "report ";
const HELPERS: &str = "helpers";
const AGENT: &str = "agent ";
const AGENTS: &str = "agents";
const SECOND: u64 = 1_000_000;

const PRESSING: usize = 3;

/// Who sent urgent messages into a turn, one for each.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Urged {
    /// The turn, as `began` names it.
    pub turn: u64,
    pub by: Vec<String>,
}

/// A prompt on its way to the agent, with its entry in the timeline.
#[expect(clippy::struct_excessive_bools, reason = "each flag is set on its own")]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Out {
    pub prompt: Held,
    pub item: u64,
    /// Its place among those that waited, when it did.
    #[serde(default)]
    pub from: Option<usize>,
    /// The whole text as the agent gets it, once that is known.
    #[serde(default)]
    pub text: Option<String>,
    /// The agent has it, but did not start on it yet.
    #[serde(default)]
    pub handed: bool,
    /// Nobody can know whether the agent has it.
    #[serde(default)]
    pub unsure: bool,
    /// Its text brings what the agent had to hear first.
    #[serde(default)]
    pub brings: bool,
    /// It is in doubt, and a later message went after it.
    #[serde(default)]
    pub past: bool,
}

impl Out {
    /// Whether it stays in the timeline when nobody can know that the agent has it, since it never waited.
    pub const fn stays(&self) -> bool {
        self.unsure && self.from.is_none()
    }

    /// Whether the agent gets these words with it.
    pub fn says(&self, words: &str) -> bool {
        self.text.as_ref().is_some_and(|t| t.trim() == words.trim())
    }
}

pub(super) static LAST: AtomicU64 = AtomicU64::new(0);

/// A number higher than every one before, also than those of another run of the service. Never 0.
pub fn new_key() -> u64 {
    LAST.fetch_max(crate::moment(), Ordering::SeqCst);
    LAST.fetch_add(1, Ordering::SeqCst) + 1
}

/// Why a report does not go again, once its thread is not the control thread any more.
pub const fn astray(sent: bool) -> &'static str {
    if sent {
        "This thread is not the control thread any more. A report to it may not have arrived, and it does not go again"
    } else {
        "This thread is not the control thread any more, so the report did not go to it"
    }
}

impl Record {
    /// Whether this sender may send no more urgent messages into the running turn.
    pub fn pressed(&self, prompt: &Held) -> bool {
        let by = self.urged.by.iter().filter(|_| self.urged.turn == self.began);
        by.filter(|by| prompt.agent() == by.strip_prefix(AGENT)).count() >= PRESSING
    }

    /// Note that an urgent message goes into the running turn.
    pub fn urge(&mut self, prompt: &Held) {
        if self.urged.turn != self.began {
            self.urged = Urged {
                turn: self.began,
                by: Vec::new(),
            };
        }
        self.urged
            .by
            .extend(prompt.by.clone().filter(|_| prompt.agent().is_some()));
    }

    /// The same for one that the turn did not take after all.
    pub fn takes_back_urged(&mut self, prompt: &Held) {
        if let Some(at) = self.urged.by.iter().rposition(|by| prompt.by.as_ref() == Some(by)) {
            self.urged.by.remove(at);
        }
    }

    /// Let go of the reports that wait, as if nobody had sent them: they were for the control thread. Returns whether there were any.
    pub fn drop_reports(&mut self) -> bool {
        let (gone, held): (Vec<Held>, Vec<Held>) = std::mem::take(&mut self.held).into_iter().partition(Held::reports);
        self.held = held;
        self.took
            .retain(|name| gone.iter().all(|h| h.once.as_ref() != Some(name)));
        !gone.is_empty()
    }
}

impl Held {
    pub fn new(text: String, files: Vec<String>) -> Self {
        Self {
            text,
            files,
            ..Self::default()
        }
    }

    /// What the person sends themselves.
    pub fn of_person(text: String, files: Vec<String>) -> Self {
        Self {
            right: Right::Person,
            ..Self::new(text, files)
        }
    }

    /// What the service itself says. News of helpers and of the control thread is among it.
    pub fn of_service(text: String) -> Self {
        Self {
            right: Right::Full,
            ..Self::new(text, Vec::new())
        }
    }

    /// The name of the agent of a thread on this computer, as a sender.
    pub fn agent_of(thread: &str) -> String {
        format!("{AGENT}{thread}")
    }

    /// The same, sent by an agent, a task or an app.
    pub fn sent_by(self, sender: String) -> Self {
        Self {
            by: Some(sender),
            ..self
        }
    }

    /// News of the agents that work for the thread.
    pub fn of_helpers(text: String) -> Self {
        Self::of_service(text).sent_by(HELPERS.to_owned())
    }

    /// What an agent goes on with after its thread moved, with the right that it had.
    pub fn after_move(text: Option<String>, right: Right) -> Option<Self> {
        text.map(|text| Self {
            right,
            ..Self::new(text, Vec::new())
        })
    }

    /// Whether it is news of the agents that work for the thread.
    pub fn wakes(&self) -> bool {
        self.by.as_deref() == Some(HELPERS)
    }

    /// Whether both come from the same agent, task or app. What a person sends has no such order.
    pub fn follows(&self, earlier: &Self) -> bool {
        self.senders().any(|own| earlier.senders().any(|by| by == own))
    }

    /// Who sent it, one for each message in it. Nobody when a person did.
    pub fn senders(&self) -> impl Iterator<Item = &str> {
        let one = self.by.as_deref().filter(|_| self.all.is_empty());
        self.all.iter().map(String::as_str).chain(one)
    }

    /// The same, for messages of several agents that were put together.
    pub fn sent_by_agents(self) -> Self {
        self.sent_by(AGENTS.to_owned())
    }

    /// The thread on this computer whose agent sent it.
    pub fn agent(&self) -> Option<&str> {
        Self::agent_in(self.by.as_deref()?)
    }

    /// The same for the name of any sender.
    pub fn agent_in(sender: &str) -> Option<&str> {
        sender.strip_prefix(AGENT)
    }

    /// When it came, in seconds since 1970.
    pub fn came(&self) -> u64 {
        self.first_key() / SECOND
    }

    /// The key it had when it came, by which the oldest is known.
    pub fn first_key(&self) -> u64 {
        self.first.unwrap_or(self.key)
    }

    /// Whether it is the same prompt, whatever it waits for.
    pub const fn is(&self, other: &Self) -> bool {
        self.key == other.key
    }

    /// Whether it has to wait for the running turn to end.
    pub fn keeps_out(&self) -> bool {
        self.text.starts_with('/') || self.reports()
    }

    /// A report of a problem. It is for the control thread and nobody else, and nothing is added to it.
    pub fn report(id: &str, text: String) -> Self {
        Self {
            once: Some(format!("{REPORT}{id}")),
            ..Self::of_service(text)
        }
    }

    pub fn reports(&self) -> bool {
        self.once.as_ref().is_some_and(|once| once.starts_with(REPORT))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{from_value, json, to_value};

    use super::Held;

    #[test]
    fn a_saved_first_prompt_keeps_only_its_link_and_right() -> Result<(), serde_json::Error> {
        let saved = json!({"text":"Look","files":[]});
        let old: Held = from_value(saved)?;
        assert!(to_value(old)?.get("link").is_none());
        let link = json!({"id":"computer","level":"ask","by_hand":true});
        let saved = json!({"text":"Look","files":[],"link":link});
        let prompt: Held = from_value(saved)?;
        assert_eq!(to_value(prompt)?.get("link"), Some(&link));
        Ok(())
    }
}
