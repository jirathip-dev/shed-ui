mod post;
mod sign;

pub use sign::key;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shed_ui_core::{Event, Helper, Status, Thread, helped};
use tokio::sync::broadcast::error::RecvError;

use crate::health::Level;
use crate::hub::Hub;
use crate::{Error, fail, now};
use post::{Fate, Letter};

const SENDER: &str = "push sender";
const PHONES: &str = "push phones";
const FRESH: u64 = 50 * 60;
const TEST: &str = "test";
const LATE: u64 = 10 * 60;
const SAME: u64 = 2;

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

type Stands = BTreeMap<String, Thread>;

fn stand(thread: &Thread) -> Thread {
    Thread {
        status: thread.status,
        helpers: thread.helpers.clone(),
        runs: thread.runs.clone(),
        ..Thread::default()
    }
}

struct News {
    thread: String,
    title: String,
    text: String,
    now: Status,
    page: Option<String>,
    except: Vec<String>,
}

impl News {
    fn of(thread: &Thread, was: &Thread) -> Vec<Self> {
        let news = |(now, text)| Self {
            thread: thread.id.clone(),
            title: thread.title.clone(),
            text,
            now,
            page: None,
            except: Vec::new(),
        };
        thread.alerts(was).into_iter().map(news).collect()
    }

    fn body(&self, titles: bool) -> Value {
        let text = match self.text.split_at_checked(1) {
            _ if self.now == Status::Approval && !titles => "A thread needs your answer".to_owned(),
            Some((first, rest)) if !titles => {
                format!("A thread {}{rest}", first.to_lowercase())
            }
            _ => self.text.clone(),
        };
        let title = if titles { self.title.as_str() } else { "shed-ui" };
        let thread = self.page.is_none().then_some(self.thread.as_str());
        json!({
            "aps": {
                "alert": {"title": title, "body": text}, "sound": "default",
                "thread-id": self.thread, "content-available": 1,
            },
            "thread": thread, "asks": self.now == Status::Approval, "failed": self.now == Status::Failed,
            "page": self.page,
        })
    }
}

fn held<T>(slot: &Mutex<T>) -> MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Phone {
    /// What names it to another computer for each kind of alert that it wants, and is of no use to alert it.
    pub fn marks(&self) -> Vec<String> {
        let kinds = [(self.asks, "asks"), (self.done, "done")];
        let wanted = kinds.into_iter().filter(|(on, _)| *on);
        wanted.map(|(_, kind)| self.mark(kind)).collect()
    }

    fn mark(&self, kind: &str) -> String {
        let mut mark = crate::auth::hash(&format!("phone {kind} {}", self.token));
        mark.truncate(16);
        mark
    }

    fn hears_there(&self, news: &News) -> bool {
        let told = |kind: &str| news.except.contains(&self.mark(kind));
        match news.now {
            Status::Approval => told("asks"),
            Status::Failed | Status::Working => told("asks") || told("done"),
            _ => told("done"),
        }
    }

    pub fn check(&self) -> Result<(), Error> {
        let token = (32..=200).contains(&self.token.len()) && self.token.bytes().all(|b| b.is_ascii_hexdigit());
        let fits = |b: u8| b.is_ascii_alphanumeric() || b".-".contains(&b);
        if token && (1..=150).contains(&self.topic.len()) && self.topic.bytes().all(fits) {
            return Ok(());
        }
        fail("That is not a phone Apple knows")
    }

    const fn wants(&self, now: Status) -> bool {
        match now {
            Status::Approval => self.asks,
            Status::Failed | Status::Working => self.asks || self.done,
            _ => self.done,
        }
    }

    /// What it wants to hear, in words.
    pub const fn hears(&self) -> &'static str {
        match (self.asks, self.done) {
            (true, true) => "When a thread finishes, breaks or needs an answer",
            (true, false) => "When a thread breaks or needs an answer",
            (false, true) => "When a thread finishes or breaks",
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

    fn send_push(&self, all: &[News]) -> Result<usize, Error> {
        let Some(sender) = self.sender() else { return Ok(0) };
        let phones = self.push_phones()?;
        let first = |p: &Phone| {
            all.iter()
                .find(|news| news.thread == TEST || p.wants(news.now) && !p.hears_there(news))
        };
        let hear = phones.iter().filter_map(|(id, phone)| Some((id, phone, first(phone)?)));
        let hear: Vec<_> = hear.collect();
        if hear.is_empty() {
            return Ok(0);
        }
        let bearer = self.bearer(&sender)?;
        let (mut taken, mut wrong) = (0, None);
        for (id, phone, news) in hear {
            let body = news.body(sender.titles);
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

    fn push_and_note(&self, all: &[News]) -> Result<usize, Error> {
        let done = self.send_push(all);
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
        self.push_and_note(&[News {
            thread: TEST.into(),
            title: "shed-ui".into(),
            text: "A notification from your computer".into(),
            now: Status::Idle,
            page: None,
            except: Vec::new(),
        }])
    }

    /// The marks of the phones that hear from this computer itself.
    pub fn alerted(&self) -> Vec<String> {
        if self.sender().is_none() {
            return Vec::new();
        }
        self.push_phones()
            .unwrap_or_default()
            .values()
            .flat_map(Phone::marks)
            .collect()
    }

    /// The marks of the phones that hear from this computer itself that these threads, which another one started here, need the person. A usage limit is told to those that hear when a thread finishes.
    pub fn tells_of(&self, from: Option<&str>, threads: &[String]) -> Vec<String> {
        let mut kinds = Vec::new();
        for id in threads {
            let mut world = self.world();
            let live = world.live(id).ok().filter(|l| l.record.by.as_deref() == from);
            let Some(thread) = live.map(|l| &l.record.thread) else {
                return Vec::new();
            };
            let rests = thread.status == Status::Idle;
            kinds.push(match thread.limit {
                Some(_) if rests => Status::Idle,
                None if rests && thread.held_up().is_some() => return Vec::new(),
                _ => Status::Approval,
            });
        }
        if threads.is_empty() || self.sender().is_none() {
            return Vec::new();
        }
        let phones = self.push_phones().unwrap_or_default().into_values();
        let hear = phones.filter(|p| kinds.iter().all(|kind| p.wants(*kind)));
        hear.map(|p| p.mark("asks")).collect()
    }

    /// Tell phones what became of threads on a linked computer, but not the phones that it tells itself, and nothing that is over for long. Returns whether there was something to tell.
    pub fn push_there(&self, name: &str, except: &[String], threads: &[(Thread, Thread)]) -> bool {
        let mut told = false;
        let helped = helped(self.world().threads.values().map(|l| &l.record.thread));
        for (was, thread) in threads {
            let since = now().saturating_sub(thread.stand().1);
            if helped.contains(&thread.id) || since > LATE {
                continue;
            }
            let mut news = News::of(thread, was);
            let before = was.finished.unwrap_or_default();
            let ends = thread.finished.is_some_and(|at| at.abs_diff(before) > SAME)
                || (thread.limit.is_some() && thread.limit != was.limit);
            news.retain(|n| ends || n.now != Status::Idle || was.status != Status::Approval);
            for one in &mut news {
                one.text = format!("{} on {name}", one.text);
                one.page = Some(thread.id.clone());
                one.except = except.to_vec();
            }
            if !news.is_empty() {
                self.push_and_note(&news).ok();
                told = true;
            }
        }
        told
    }

    fn push_news(self: &Arc<Self>, thread: &Thread, stands: &mut Stands) {
        let was = stands.insert(thread.id.clone(), stand(thread));
        let Some(was) = was else { return };
        let mut news = News::of(thread, &was);
        if news.is_empty() {
            return;
        }
        let there = |h: &Helper| (h.computer.clone(), h.thread.clone().unwrap_or_default());
        let on: Vec<(String, String)> = thread.far_asks(&was).map(there).collect();
        let again = |h: &Helper| was.helpers.iter().any(|w| w.id == h.id && w.asks());
        if on.is_empty() || thread.far_asks(&was).any(again) {
            self.push_and_note(&news).ok();
            return;
        }
        let hub = Arc::clone(self);
        std::thread::spawn(move || {
            let except = hub.alerted_by(&on);
            news.iter_mut().take(1).for_each(|far| far.except.clone_from(&except));
            hub.push_and_note(&news).ok();
        });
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
                    if stands.get(&thread.id) != Some(&stand(&thread)) {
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
            text: "Needs your answer".into(),
            now: Status::Approval,
            page: None,
            except: Vec::new(),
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
