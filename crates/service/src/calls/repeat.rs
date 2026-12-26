use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use serde::Serialize;
use serde::de::DeserializeOwned;
use shed_ui_core::{Command, Reply, Thread, ThreadCall};

use crate::Error;
use crate::db::{Held, Record};
use crate::hub::{Hub, World};

const HEARD: &str = "heard once";
const PLANNED: &str = "planned once";
const TRIED: &str = "tried once";
const STARTED: &str = "started once";
const KNOWN: usize = 300;

/// The named commands that are being done now, and those done of which the disk took no note.
#[derive(Default)]
pub struct Doing(Mutex<BTreeSet<String>>, Condvar, Mutex<BTreeSet<String>>);

/// The right to do something under a name, until it is dropped.
pub struct Mine<'a>(&'a Doing, String);

impl Doing {
    /// Wait until nobody else does something under this name.
    pub fn alone(&self, name: &str) -> Mine<'_> {
        let names = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let names = self.1.wait_while(names, |n| n.contains(name));
        names.unwrap_or_else(PoisonError::into_inner).insert(name.to_owned());
        Mine(self, name.to_owned())
    }

    /// The same without waiting; none when somebody does.
    pub fn free(&self, name: &str) -> Option<Mine<'_>> {
        let mut names = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        names.insert(name.to_owned()).then(|| Mine(self, name.to_owned()))
    }
}

fn push<T: Serialize + DeserializeOwned>(world: &World, key: &str, one: T) -> Result<(), Error> {
    let mut all: VecDeque<T> = world.db.get(key)?.unwrap_or_default();
    all.push_back(one);
    all.drain(..all.len().saturating_sub(KNOWN));
    world.db.set(key, &all)
}

impl Drop for Mine<'_> {
    fn drop(&mut self) {
        let mut names = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
        names.remove(&self.1);
        self.0.1.notify_all();
    }
}

impl World {
    pub(super) fn outlive(&self, record: &Record) -> Result<(), Error> {
        let first = record.took.first().filter(|name| name.starts_with("start "));
        first.map_or(Ok(()), |name| {
            push(self, STARTED, (name.clone(), record.thread.id.clone()))
        })
    }
}

impl Hub {
    /// Do it one time, however often a client that lost the answer asks again under the same name.
    pub fn call_once(self: &Arc<Self>, command: Command, device: &str, once: &str) -> Result<Reply, Error> {
        let name = format!("{device} {}", once.chars().take(80).collect::<String>());
        let _mine = self.doing.alone(&name);
        if let Some(reply) = self.did(&name)? {
            return Ok(reply);
        }
        let reply = match self.planned(&name, command)? {
            Command::Thread(ThreadCall::Send {
                thread,
                text,
                files,
                now,
            }) => {
                let once = Some(name.clone());
                let prompt = Held {
                    text,
                    files,
                    once,
                    ..Held::default()
                };
                self.send_call(&thread, prompt, now)
            }
            Command::Thread(ThreadCall::Start(start)) => self.start_call(start, Some(name.clone())),
            Command::Thread(ThreadCall::Snooze { thread, until }) => self.snooze(&thread, until, Some(&name)),
            Command::Thread(ThreadCall::SnoozeTill { thread, when }) => self.snooze_till(&thread, &when, Some(&name)),
            other => self.call(other, device),
        }?;
        if push(&self.world(), HEARD, name.clone()).is_err() {
            let mut untold = self.doing.2.lock().unwrap_or_else(PoisonError::into_inner);
            untold.insert(name);
        }
        Ok(reply)
    }

    fn planned(&self, name: &str, command: Command) -> Result<Command, Error> {
        let known: Option<VecDeque<(String, Command)>> = self.world().db.get(PLANNED)?;
        if let Some((_, plan)) = known.into_iter().flatten().find(|(n, _)| n == name) {
            return Ok(plan);
        }
        let plan: Command = match command {
            Command::Thread(ThreadCall::Start(start)) if start.on.is_some() && start.beside.is_none() => {
                ThreadCall::Start(self.pinned(start)?).into()
            }
            other => return Ok(other),
        };
        push(&self.world(), PLANNED, (name.to_owned(), plan.clone()))?;
        Ok(plan)
    }

    /// The thread that took a prompt or a move under this name.
    pub fn taker(&self, name: &str) -> Option<Thread> {
        let world = self.world();
        let mut records = world.threads.values().map(|l| &l.record);
        let found = records.find(|r| r.took.iter().any(|n| n == name))?;
        Some(found.thread.clone())
    }

    /// Whether a start was asked of a computer that could not tell a repeated one. One that cannot (`!repeats`) is noted.
    pub fn tried(&self, name: &str, repeats: bool) -> Result<bool, Error> {
        let world = self.world();
        let known: VecDeque<String> = world.db.get(TRIED)?.unwrap_or_default();
        let tried = known.iter().any(|n| n == name);
        if tried || repeats {
            return Ok(tried);
        }
        push(&world, TRIED, name.to_owned()).map(|()| false)
    }

    /// The thread that a start by another computer made, or what is left of it.
    pub fn started(&self, name: &str) -> Result<Option<Thread>, Error> {
        if let Some(thread) = self.taker(name) {
            return Ok(Some(thread));
        }
        let known: VecDeque<(String, String)> = self.world().db.get(STARTED)?.unwrap_or_default();
        let found = known.into_iter().find(|(n, _)| n == name);
        Ok(found.map(|(_, id)| Thread {
            id,
            title: "Deleted".into(),
            ..Thread::default()
        }))
    }

    fn did(&self, name: &str) -> Result<Option<Reply>, Error> {
        if let Some(thread) = self.taker(name).map(Box::new) {
            return Ok(Some(Reply::Thread { thread }));
        }
        let untold = self.doing.2.lock().unwrap_or_else(PoisonError::into_inner);
        if untold.contains(name) {
            return Ok(Some(Reply::Done));
        }
        drop(untold);
        let heard: VecDeque<String> = self.world().db.get(HEARD)?.unwrap_or_default();
        Ok(heard.iter().any(|h| h == name).then_some(Reply::Done))
    }
}
