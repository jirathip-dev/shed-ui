mod fill;
mod hold;
mod serve;

pub use fill::{Call, Sent, check};
pub use hold::{Fetch, Fetched, Held, fetch, release};
pub use serve::{hold, serve};

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::auth::{hash, sealed};
use crate::hub::Hub;
use crate::schedule::{Schedule, When};
use crate::{Error, now};

const A_MINUTE: usize = 60;
const REMEMBERED: u64 = 7 * 86_400;
const KEYS: usize = 5_000;
const LISTED: usize = 20;
const SHOWN: usize = 20_000;

/// How other programs start a task.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hook {
    /// The secret end of its address.
    pub key: String,
    /// What the sender signs with; none when it does not sign.
    pub secret: Option<String>,
    pub header: String,
    pub filters: String,
    /// What tells one event from another, so that it counts once.
    pub once: String,
    /// What events have in common that make one run together.
    pub merge: String,
    pub window: u64,
    /// How many minutes late a held call may be; 0 for any.
    pub late: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Started,
    Failed,
    Waiting,
    Filtered,
    Repeated,
    Late,
}

/// One time another program called.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivery {
    pub id: String,
    pub at: u64,
    pub end: End,
    pub body: String,
    pub prompt: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Waiting {
    due: u64,
    prompt: String,
}

/// What a hook remembers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Log {
    pub deliveries: Vec<Delivery>,
    calls: Vec<u64>,
    seen: BTreeMap<String, u64>,
    waiting: BTreeMap<String, Waiting>,
}

/// Why a call is not taken.
#[derive(Debug, PartialEq, Eq)]
pub enum No {
    Unknown,
    Unsigned,
    Often,
    Broken(String),
}

impl From<Error> for No {
    fn from(e: Error) -> Self {
        Self::Broken(e.0)
    }
}

impl Hook {
    fn signed(&self, call: &Call) -> bool {
        let Some(secret) = &self.secret else { return true };
        let given = call.headers.get(&self.header.to_ascii_lowercase());
        let given = given.map(|g| g.strip_prefix("sha256=").unwrap_or(g).to_ascii_lowercase());
        given.is_some_and(|g| hash(&g) == hash(&sealed(secret.as_bytes(), &call.body)))
    }

    fn missed(&self, came: u64, now: u64) -> bool {
        self.late > 0 && now.saturating_sub(came) > self.late.saturating_mul(60)
    }
}

impl Log {
    pub fn often(&mut self, now: u64) -> bool {
        self.calls.retain(|at| now.saturating_sub(*at) < 60);
        self.calls.push(now);
        self.calls.len() > A_MINUTE
    }

    pub fn repeated(&mut self, key: String, now: u64) -> bool {
        self.seen.retain(|_, at| now.saturating_sub(*at) < REMEMBERED);
        if key.is_empty() {
            return false;
        }
        if self.seen.len() >= KEYS
            && let Some(oldest) = self.seen.iter().min_by_key(|(_, at)| **at).map(|(k, _)| k.clone())
        {
            self.seen.remove(&oldest);
        }
        self.seen.insert(key, now).is_some()
    }

    fn take(&mut self, hook: &Hook, sent: &Sent, prompt: &str, now: u64) -> Result<End, Error> {
        if !sent.passes(&hook.filters)? {
            return Ok(End::Filtered);
        }
        if self.repeated(sent.key(&hook.once), now) {
            return Ok(End::Repeated);
        }
        let merge = sent.key(&hook.merge);
        if merge.is_empty() {
            return Ok(End::Started);
        }
        let due = now + hook.window;
        let waiting = self.waiting.entry(merge).or_insert_with(|| Waiting {
            due,
            prompt: String::new(),
        });
        prompt.clone_into(&mut waiting.prompt);
        Ok(End::Waiting)
    }

    fn due(&mut self, now: u64) -> Vec<String> {
        let (due, rest) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|(_, w)| w.due <= now);
        self.waiting = rest;
        let due: BTreeMap<String, Waiting> = due;
        due.into_values().map(|w| w.prompt).collect()
    }
}

fn short(text: &str) -> String {
    text.chars().take(SHOWN).collect()
}

impl Hub {
    pub fn hook_log(&self, task: &str) -> Log {
        let kept = self.world().db.get(&format!("hook/{task}"));
        kept.ok().flatten().unwrap_or_default()
    }

    pub fn with_hook_log<T>(&self, task: &str, change: impl FnOnce(&mut Log) -> T) -> Result<T, Error> {
        let world = self.world();
        let key = format!("hook/{task}");
        let mut log: Log = world.db.get(&key)?.unwrap_or_default();
        let out = change(&mut log);
        world.db.set(&key, &log)?;
        Ok(out)
    }

    pub fn forget_hook(&self, task: &str) -> Result<(), Error> {
        self.world().db.remove(&format!("hook/{task}"))
    }

    fn hooked(&self, key: &str) -> Option<(Schedule, Hook)> {
        let ours = |t: &Schedule| t.on && t.when == When::Called;
        let mut all = self.schedules().into_iter().filter(ours);
        all.find_map(|t| {
            let hook = t.hook.clone().filter(|h| hash(&h.key) == hash(key))?;
            Some((t, hook))
        })
    }

    /// Deal with what another program sent to the address that ends with `key`.
    pub fn called(self: &Arc<Self>, key: &str, call: &Call) -> Result<End, No> {
        let Some((task, hook)) = self.hooked(key) else {
            return self.flow_called(key, call);
        };
        if !hook.signed(call) {
            return Err(No::Unsigned);
        }
        let now = now();
        let came = call.held.unwrap_or(now);
        if self.with_hook_log(&task.id, |log| log.often(came))? {
            return Err(No::Often);
        }
        let sent = Sent::new(call);
        let prompt = sent.prompt(&task.prompt, &crate::auth::new_id()?);
        let mut end = if hook.missed(came, now) {
            End::Late
        } else {
            self.with_hook_log(&task.id, |log| log.take(&hook, &sent, &prompt, now))??
        };
        if end == End::Started && self.run_task(&task.id, now, Some(prompt.clone()))?.error.is_some() {
            end = End::Failed;
        }
        let delivery = Delivery {
            id: crate::auth::new_id()?,
            at: came,
            end,
            body: short(&String::from_utf8_lossy(&call.body)),
            prompt: short(&prompt),
        };
        self.with_hook_log(&task.id, |log| {
            log.deliveries.insert(0, delivery);
            log.deliveries.truncate(LISTED);
        })?;
        Ok(end)
    }

    /// Start the runs that gathered events until now.
    pub fn run_gathered(self: &Arc<Self>, now: u64) {
        let ours = |t: &Schedule| t.on && t.hook.as_ref().is_some_and(|h| !h.merge.is_empty());
        for task in self.schedules().into_iter().filter(ours) {
            if self.hook_log(&task.id).waiting.values().all(|w| w.due > now) {
                continue;
            }
            let due = self.with_hook_log(&task.id, |log| log.due(now));
            for prompt in due.unwrap_or_default() {
                self.run_task(&task.id, now, Some(prompt)).ok();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(text: &str) -> Sent {
        Sent::new(&Call {
            body: text.into(),
            ..Call::default()
        })
    }

    #[test]
    fn events_count_once_and_gather() {
        let mut log = Log::default();
        let once = Hook {
            once: "{{body.id}}".into(),
            ..Hook::default()
        };
        let mut take = |hook: &Hook, text: &str, at| log.take(hook, &sent(text), text, at).unwrap();
        assert_eq!(take(&once, r#"{"id": 1}"#, 10), End::Started);
        assert_eq!(take(&once, r#"{"id": 1}"#, 20), End::Repeated);
        assert_eq!(take(&once, "{}", 20), End::Started);
        assert_eq!(take(&once, r#"{"id": 1}"#, 21 + REMEMBERED), End::Started);
        let merge = Hook {
            merge: "{{body.pull}}".into(),
            window: 120,
            ..Hook::default()
        };
        assert_eq!(take(&merge, r#"{"pull": 4, "n": 1}"#, 100), End::Waiting);
        assert_eq!(take(&merge, r#"{"pull": 4, "n": 2}"#, 200), End::Waiting);
        assert_eq!(log.due(219), [""; 0]);
        assert_eq!(log.due(220), [r#"{"pull": 4, "n": 2}"#]);
        assert_eq!(log.due(900), [""; 0]);
    }

    #[test]
    fn a_program_may_call_sixty_times_a_minute() {
        let mut log = Log::default();
        assert!((0..60).all(|_| !log.often(100)));
        assert!(log.often(159) && !log.often(220));
    }

    #[test]
    fn a_held_call_can_be_too_late() {
        let hook = Hook {
            late: 5,
            ..Hook::default()
        };
        assert!(!hook.missed(100, 400) && hook.missed(100, 401));
        assert!(!Hook::default().missed(100, 90_000));
    }

    #[test]
    fn a_signature_must_be_the_secrets_own() {
        let hook = Hook {
            secret: Some("key".into()),
            header: "X-Hub-Signature-256".into(),
            ..Hook::default()
        };
        let text = "The quick brown fox jumps over the lazy dog";
        let seal = "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8";
        let call = |given: &str| Call {
            headers: [("x-hub-signature-256".to_owned(), given.to_owned())].into(),
            body: text.into(),
            ..Call::default()
        };
        assert!(hook.signed(&call(seal)) && hook.signed(&call(&format!("sha256={seal}"))));
        assert!(!hook.signed(&call("sha256=00")) && !hook.signed(&Call::default()));
    }
}
