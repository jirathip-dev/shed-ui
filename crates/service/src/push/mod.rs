mod post;
mod sign;

pub use sign::key;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shed_ui_core::{Event, Status, Thread};
use tokio::sync::broadcast::error::RecvError;

use crate::health::Level;
use crate::hub::Hub;
use crate::{Error, fail, now};
use post::{Fate, Letter};

const SENDER: &str = "push sender";
const PHONES: &str = "push phones";
const FRESH: u64 = 50 * 60;
const TEST: &str = "test";

/// Who this computer is to Apple, or to a server that stands before it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sender {
    pub id: String,
    pub team: String,
    pub key: String,
    /// Empty for Apple itself.
    pub address: String,
    /// Whether an alert says which thread it is about.
    pub titles: bool,
}

/// Where a paired phone hears, and of what.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Phone {
    pub token: String,
    pub topic: String,
    pub sandbox: bool,
    pub done: bool,
    pub asks: bool,
}

/// The token for Apple, which may not be a new one each time, and what went wrong last.
#[derive(Default)]
pub struct Desk {
    bearer: Mutex<Option<(u64, Sender, String)>>,
    trouble: Mutex<Option<String>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stand {
    status: Status,
    guest: Option<u32>,
}

type Stands = BTreeMap<String, Stand>;

struct News {
    thread: String,
    title: String,
    text: &'static str,
    asks: bool,
}

impl News {
    fn of(thread: &Thread, was: Stand) -> Option<Self> {
        let wrote = thread.guest_wrote(was.guest);
        let text = if wrote {
            "A guest wrote"
        } else {
            thread.news(was.status)?
        };
        Some(Self {
            thread: thread.id.clone(),
            title: thread.title.clone(),
            text,
            asks: wrote || thread.status == Status::Approval,
        })
    }

    fn body(&self, titles: bool) -> Value {
        let text = match self.text.split_at_checked(1) {
            Some((first, rest)) if !titles && !self.text.starts_with("A ") => {
                format!("A thread {}{rest}", first.to_lowercase())
            }
            _ => self.text.to_owned(),
        };
        let title = if titles { self.title.as_str() } else { "shed-ui" };
        json!({
            "aps": {
                "alert": {"title": title, "body": text}, "sound": "default",
                "thread-id": self.thread, "content-available": 1,
            },
            "thread": self.thread, "asks": self.asks,
        })
    }
}

fn stand(thread: &Thread) -> Stand {
    Stand {
        status: thread.status,
        guest: thread.guest,
    }
}

fn held<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Phone {
    pub fn check(&self) -> Result<(), Error> {
        let token = (32..=200).contains(&self.token.len()) && self.token.bytes().all(|b| b.is_ascii_hexdigit());
        let fits = |b: u8| b.is_ascii_alphanumeric() || b".-".contains(&b);
        if token && (1..=150).contains(&self.topic.len()) && self.topic.bytes().all(fits) {
            return Ok(());
        }
        fail("That is not a phone Apple knows")
    }

    /// What it wants to hear, in words.
    pub const fn hears(&self) -> &'static str {
        match (self.asks, self.done) {
            (true, true) => "When a thread finishes or needs an answer",
            (true, false) => "When a thread needs an answer",
            (false, true) => "When a thread finishes",
            (false, false) => "Nothing",
        }
    }
}

impl Hub {
    pub fn sender(&self) -> Option<Sender> {
        self.world().db.get(SENDER).ok().flatten()
    }

    pub fn set_sender(&self, sender: Option<&Sender>) -> Result<(), Error> {
        *held(&self.pushes.trouble) = None;
        let world = self.world();
        match sender {
            Some(sender) => world.db.set(SENDER, sender),
            None => world.db.remove(SENDER),
        }
    }

    pub fn push_trouble(&self) -> Option<String> {
        held(&self.pushes.trouble).clone()
    }

    /// The paired phones that hear something, by the id of the device.
    pub fn push_phones(&self) -> Result<BTreeMap<String, Phone>, Error> {
        let world = self.world();
        let mut all: BTreeMap<String, Phone> = world.db.get(PHONES)?.unwrap_or_default();
        let paired = world.db.devices()?;
        all.retain(|id, _| paired.iter().any(|d| d.id == *id));
        Ok(all)
    }

    /// Take where a device hears from now on, and say whether alerts reach it.
    pub fn hear_at(&self, device: &str, phone: Option<Phone>) -> Result<bool, Error> {
        let mut all = self.push_phones()?;
        match phone.filter(|p| p.done || p.asks) {
            Some(phone) => {
                phone.check()?;
                all.retain(|_, p| p.token != phone.token);
                all.insert(device.to_owned(), phone);
            }
            None => drop(all.remove(device)),
        }
        self.world().db.set(PHONES, &all)?;
        Ok(all.contains_key(device) && self.sender().is_some() && self.push_trouble().is_none())
    }

    fn bearer(&self, sender: &Sender) -> Result<String, Error> {
        let mut kept = held(&self.pushes.bearer);
        if let Some((at, of, token)) = &*kept
            && of == sender
            && now() < at + FRESH
        {
            return Ok(token.clone());
        }
        let key = key(&self.opened(&sender.key)?)?;
        let token = sign::token(&key, &sender.id, &sender.team, now(), &self.config.data)?;
        *kept = Some((now(), sender.clone(), token.clone()));
        Ok(token)
    }

    fn send_push(&self, news: &News) -> Result<usize, Error> {
        let Some(sender) = self.sender() else { return Ok(0) };
        let mut phones = self.push_phones()?;
        phones.retain(|_, p| news.thread == TEST || if news.asks { p.asks } else { p.done });
        if phones.is_empty() {
            return Ok(0);
        }
        let (bearer, body) = (self.bearer(&sender)?, news.body(sender.titles));
        let (mut taken, mut wrong) = (0, None);
        for (id, phone) in &phones {
            let letter = Letter {
                phone,
                address: &sender.address,
                bearer: &bearer,
                name: &news.thread,
                body: &body,
            };
            match letter.send()? {
                Fate::Taken => taken += 1,
                Fate::Gone => {
                    self.hear_at(id, None)?;
                }
                Fate::Refused(why) => wrong = Some(why),
            }
        }
        wrong.map_or(Ok(taken), fail)
    }

    fn push_and_note(&self, news: &News) -> Result<usize, Error> {
        let done = self.send_push(news);
        let why = done.as_ref().err().map(|e| e.0.clone());
        if let Some(why) = &why {
            self.health
                .journal
                .write(Level::Bad, &format!("Phone notifications: {why}"));
        }
        *held(&self.pushes.trouble) = why;
        done
    }

    /// Send every phone an alert that says nothing but that it works.
    pub fn push_test(&self) -> Result<usize, Error> {
        self.push_and_note(&News {
            thread: TEST.into(),
            title: "shed-ui".into(),
            text: "A notification from your computer",
            asks: false,
        })
    }

    fn push_news(&self, thread: &Thread, stands: &mut Stands) {
        let was = stands.insert(thread.id.clone(), stand(thread));
        if let Some(news) = was.and_then(|was| News::of(thread, was)) {
            self.push_and_note(&news).ok();
        }
    }

    /// Tell phones what becomes of the threads, for as long as the service runs.
    pub fn mind_pushes(self: Arc<Self>) {
        let mut events = self.listen();
        let all = |hub: &Self| -> Vec<Thread> {
            let world = hub.world();
            world.threads.values().map(|l| l.record.thread.clone()).collect()
        };
        let mut stands: Stands = all(&self).iter().map(|t| (t.id.clone(), stand(t))).collect();
        loop {
            match events.blocking_recv() {
                Ok((_, Event::Thread { thread })) => {
                    let new = stand(&thread);
                    if stands.get(&thread.id) != Some(&new) {
                        self.push_news(&thread, &mut stands);
                    }
                }
                Ok((_, Event::ThreadRemoved { id })) => drop(stands.remove(&id)),
                Ok(_) => {}
                Err(RecvError::Lagged(_)) => all(&self).iter().for_each(|t| self.push_news(t, &mut stands)),
                Err(RecvError::Closed) => return,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_alert_names_the_thread_only_when_it_may() {
        let news = News {
            thread: "a1".into(),
            title: "Secret plan".into(),
            text: "Needs your answer",
            asks: true,
        };
        let quiet = news.body(false);
        assert!(!quiet.to_string().contains("Secret"));
        assert_eq!(quiet["aps"]["alert"]["body"], "A thread needs your answer");
        let open = news.body(true);
        assert_eq!(
            open["aps"]["alert"],
            json!({"title": "Secret plan", "body": "Needs your answer"})
        );
        assert_eq!(open["thread"], "a1");
    }

    #[test]
    fn a_phone_is_a_token_and_the_name_of_an_app() {
        let phone = |token: &str, topic: &str| Phone {
            token: token.into(),
            topic: topic.into(),
            ..Phone::default()
        };
        assert!(phone(&"ab".repeat(32), "com.jirathip.shedui").check().is_ok());
        for (token, topic) in [("zz", "a.b"), (&*"ab".repeat(32), "a b"), (&*"../x".repeat(10), "a.b")] {
            assert!(phone(token, topic).check().is_err(), "{token} {topic}");
        }
    }
}
