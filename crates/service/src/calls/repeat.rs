use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use serde::Serialize;
use serde::de::DeserializeOwned;
use shed_ui_core::cloud::CLOUD;
use shed_ui_core::{Command, Reply, Thread, ThreadCall};

use crate::db::{Held, Record};
use crate::hub::{Hub, World};
use crate::{Error, fail};

const HEARD: &str = "heard once";
const REFUSED: &str = "refused once";
const PLANNED: &str = "planned once";
const TRIED: &str = "tried once";
const STARTED: &str = "started once";
const OPEN: &str = "sent once";
const UNDER_WAY: &str = "open once";
const KNOWN: usize = 300;

/// The named commands that are being done now, and those over of which the disk took no note, with why one was refused.
#[derive(Default)]
pub struct Doing(
    Mutex<BTreeSet<String>>,
    Condvar,
    Mutex<BTreeMap<String, Option<String>>>,
);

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

/// The device or computer that gave something its name.
pub fn owner(name: &str) -> &str {
    let from = name.strip_prefix("start ").map_or(0, |_| "start ".len());
    let end = name.get(from..).and_then(|rest| rest.find(' '));
    end.and_then(|end| name.get(..from + end)).unwrap_or(name)
}

trait Named: Serialize + DeserializeOwned {
    fn name(&self) -> &str;

    fn owner(&self) -> &str {
        owner(self.name())
    }
}

impl Named for String {
    fn name(&self) -> &str {
        self
    }
}

impl<T: Serialize + DeserializeOwned> Named for (String, T) {
    fn name(&self) -> &str {
        &self.0
    }
}

fn push<T: Named>(world: &World, key: &str, one: T) -> Result<(), Error> {
    let mut all: VecDeque<T> = world.db.get(key)?.unwrap_or_default();
    let open: Vec<String> = world.db.get(UNDER_WAY)?.unwrap_or_default();
    let owner = one.owner().to_owned();
    all.push_back(one);
    let mut spare = all.iter().filter(|o| o.owner() == owner).count().saturating_sub(KNOWN);
    all.retain(|one| {
        let start = one.name().split(" and ").next().unwrap_or_default();
        let old = spare > 0 && one.owner() == owner && !open.iter().any(|o| o == start);
        spare -= usize::from(old);
        !old
    });
    world.db.set(key, &all)
}

fn drop_owner<T: Named>(world: &World, key: &str, owner: &str) -> Result<(), Error> {
    let mut all: VecDeque<T> = world.db.get(key)?.unwrap_or_default();
    let before = all.len();
    all.retain(|one| one.owner() != owner);
    if all.len() == before {
        return Ok(());
    }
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
    /// Do it, or refuse it, one time, however often a client that lost the answer asks again under the same name.
    pub fn call_once(self: &Arc<Self>, command: Command, device: &str, once: &str) -> Result<Reply, Error> {
        let name = format!("{device} {}", once.chars().take(80).collect::<String>());
        let _mine = self.doing.alone(&name);
        if let Some(reply) = self.did(&name)? {
            return Ok(reply);
        }
        let done = self
            .planned(&name, command)
            .and_then(|c| self.act_once(c, device, &name));
        let why = match &done {
            Err(e) if e.is_own() => return done,
            done => done.as_ref().err().map(|e| e.0.clone()),
        };
        let noted = match &why {
            Some(why) => push(&self.world(), REFUSED, (name.clone(), why.clone())),
            None => push(&self.world(), HEARD, name.clone()),
        };
        if noted.is_err() {
            let mut untold = self.doing.2.lock().unwrap_or_else(PoisonError::into_inner);
            untold.insert(name.clone(), why);
        }
        self.under_way(&name, false).ok();
        done
    }

    /// Send a report to the control thread it was made for, one time, however often the person taps.
    pub fn report_to(self: &Arc<Self>, to: &str, report: &str, text: String) -> Result<(), Error> {
        let prompt = Held::report(report, text);
        let name = prompt.once.clone().unwrap_or_default();
        let _mine = self.doing.alone(&name);
        if self.taker(&name).is_some() {
            return Ok(());
        }
        self.accept_itself(to, prompt, |world| {
            if world.control_thread().is_some_and(|t| t.id == to) {
                return Ok(());
            }
            fail("Another thread is in control now. Open the report again")
        })
    }

    fn act_once(self: &Arc<Self>, command: Command, device: &str, name: &str) -> Result<Reply, Error> {
        match command {
            Command::Thread(ThreadCall::Send {
                thread,
                text,
                files,
                now,
            }) => {
                let once = Some(name.to_owned());
                let prompt = Held {
                    once,
                    ..Held::of_person(text, files)
                };
                self.send_call(&thread, prompt, now)
            }
            Command::Thread(ThreadCall::Start(start)) => self.start_call(start, Some(name.to_owned())),
            Command::Thread(ThreadCall::Snooze { thread, until }) => self.snooze(&thread, until, Some(name)),
            Command::Thread(ThreadCall::SnoozeTill { thread, when }) => self.snooze_till(&thread, &when, Some(name)),
            other => self.call(other, device),
        }
    }

    fn planned(&self, name: &str, command: Command) -> Result<Command, Error> {
        let known: Option<VecDeque<(String, Command)>> = self.world().db.get(PLANNED)?;
        if let Some((_, plan)) = known.into_iter().flatten().find(|(n, _)| n == name) {
            return Ok(plan);
        }
        let plan: Command = match command {
            Command::Thread(ThreadCall::Start(start))
                if start.on.as_deref().is_some_and(|on| on != CLOUD) && start.beside.is_none() =>
            {
                ThreadCall::Start(self.pinned(start)?).into()
            }
            other => return Ok(other),
        };
        self.under_way(name, true)?;
        push(&self.world(), PLANNED, (name.to_owned(), plan.clone()))?;
        Ok(plan)
    }

    fn under_way(&self, name: &str, is: bool) -> Result<(), Error> {
        let world = self.world();
        let mut open: Vec<String> = world.db.get(UNDER_WAY)?.unwrap_or_default();
        let known = open.iter().any(|n| n == name);
        if known == is {
            return Ok(());
        }
        open.retain(|n| n != name);
        open.extend(is.then(|| name.to_owned()));
        world.db.set(UNDER_WAY, &open)
    }

    /// The thread that took a prompt or a move under this name.
    pub fn taker(&self, name: &str) -> Option<Thread> {
        let world = self.world();
        let mut records = world.threads.values().map(|l| &l.record);
        let found = records.find(|r| r.took.iter().any(|n| n == name))?;
        Some(found.thread.clone())
    }

    /// Note that a start is about to be sent to a computer, which can tell a repeated one (`repeats`) or not. Returns whether it was sent before and nobody can tell what became of it.
    pub fn tried(&self, name: &str, repeats: bool) -> Result<bool, Error> {
        let world = self.world();
        let has = |key: &str| -> Result<bool, Error> {
            let known: VecDeque<String> = world.db.get(key)?.unwrap_or_default();
            Ok(known.iter().any(|n| n == name))
        };
        let sent = has(OPEN)?;
        if has(TRIED)? || (sent && !repeats) {
            return Ok(true);
        }
        if sent {
            return Ok(false);
        }
        push(&world, if repeats { OPEN } else { TRIED }, name.to_owned()).map(|()| false)
    }

    /// Whether anything of a start with this name was sent to another computer before.
    pub fn was_sent(&self, once: &str) -> bool {
        let world = self.world();
        let first = format!("{once} and ");
        [OPEN, TRIED].into_iter().any(|key| {
            let known: Option<VecDeque<String>> = world.db.get(key).ok().flatten();
            known.is_some_and(|all| all.iter().any(|n| n.starts_with(&first)))
        })
    }

    /// Let go of everything that is known by name of a device that was removed.
    pub fn forget_names(&self, device: &str) -> Result<(), Error> {
        let world = self.world();
        for key in [HEARD, TRIED, OPEN, UNDER_WAY] {
            drop_owner::<String>(&world, key, device)?;
        }
        drop_owner::<(String, String)>(&world, REFUSED, device)?;
        drop_owner::<(String, Command)>(&world, PLANNED, device)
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
        if let Some(why) = untold.get(name) {
            return why.clone().map_or(Ok(Some(Reply::Done)), fail);
        }
        drop(untold);
        let refused: VecDeque<(String, String)> = self.world().db.get(REFUSED)?.unwrap_or_default();
        if let Some((_, why)) = refused.into_iter().find(|(n, _)| n == name) {
            return fail(why);
        }
        let heard: VecDeque<String> = self.world().db.get(HEARD)?.unwrap_or_default();
        Ok(heard.iter().any(|h| h == name).then_some(Reply::Done))
    }
}
