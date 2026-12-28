use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use shed_ui_core::home::{Given, Own, Saying, Subject, Who, Written, home, plain, troubles};
use shed_ui_core::{Access, Event, Home};
use tokio::sync::broadcast::error::RecvError;

use crate::auth::new_id;
use crate::hub::{Hub, Live, World};
use crate::outside::Outsider;
use crate::own::{flag, text};
use crate::shared::is_page;
use crate::{Error, fail, moment, now};

/// Under which name is saved what was written on Home.
pub const KEY: &str = "home";
const HOUR: u64 = 60 * 60;
const USUAL: u64 = 24;
const HEADLINE_USUAL: u64 = 12;
const LONGEST: u64 = 7 * 24;
const ENTRIES: usize = 40;
const EACH: usize = 10;
const LINK: usize = 2_000;

/// What the apps were told of Home last.
pub type Desk = Mutex<Option<Home>>;

/// Who wants to write on Home: the agent of a thread, or an app from outside.
#[derive(Clone, Copy)]
pub enum By<'a> {
    Thread(&'a str),
    App(&'a Outsider),
}

/// The same with its name, and whether it may also change what others wrote. Only true while the lock is held in which it was asked for.
pub struct Writer {
    pub who: Who,
    all: bool,
    access: Access,
}

fn only_reads(live: &Live) -> bool {
    let record = &live.record;
    let asks = record.mode.is_none() && record.thread.access == Access::Ask;
    let reads = |mode: &str| match mode {
        "plan" => true,
        "read-only" => !(asks && record.asks_in.as_deref() == Some("read-only")),
        _ => false,
    };
    let (last, saved) = (live.mode.as_deref(), record.mode.as_deref());
    let runs = if live.moded { last } else { saved };
    runs.is_none() || runs.into_iter().chain(last).any(reads) || record.thread.moved.is_some()
}

impl By<'_> {
    pub fn writer(self, world: &World) -> Result<Writer, Error> {
        match self {
            Self::Thread(id) => world.writer_of(id),
            Self::App(app) => Ok(Writer {
                who: Who {
                    name: plain(&app.name, 60),
                    thread: None,
                    app: Some(app.id.clone()),
                },
                all: false,
                access: Access::Ask,
            }),
        }
    }

    fn meant(self, world: &World, thread: &str) -> Result<String, Error> {
        match self {
            Self::Thread(own) if thread.is_empty() || thread == own => return Ok(own.to_owned()),
            Self::Thread(own) => world.reach(own, thread)?,
            Self::App(app) => app.reach(world, thread)?,
        };
        Ok(thread.to_owned())
    }
}

impl Writer {
    /// Whether it may change what `by` wrote.
    pub fn may(&self, world: &World, by: &Who) -> Result<(), Error> {
        if (&self.who.thread, &self.who.app) == (&by.thread, &by.app) {
            return Ok(());
        }
        let of = by.thread.as_ref().and_then(|id| world.thread(id).ok());
        if self.all && of.is_none_or(|t| t.access <= self.access) {
            return Ok(());
        }
        fail("Somebody else wrote that, so it cannot be changed from here")
    }
}

/// What agents and apps read about the parameters for writing on Home.
pub fn takes() -> Value {
    let word = |about: &str| json!({"type": "string", "description": about});
    json!({
        "headline": word("One short sentence about how everything stands, such as: One thing went wrong"),
        "line": word("A few words after a thread's state, such as: 616 tests passed"),
        "thread": word("The id of the thread the line is for"),
        "entry": {"type": "object", "description": "Something that is no thread here, such as a release",
            "required": ["went", "title"], "properties": {
                "id": word("The entry to write again"),
                "went": {"type": "string", "enum": ["wrong", "done"]},
                "title": word("What it is about"),
                "project": word("Said before the title"),
                "word": word("One or two words in the colour of how it went, such as: Tests fail"),
                "line": word("What follows that"),
                "link": word("The web page to open"),
            }},
        "hours": {"type": "integer", "minimum": 1, "maximum": LONGEST,
            "description": "When it ends. Left out: 12 for the headline, 24 for the rest"},
    })
}

/// What they read about taking something back.
pub fn takes_back() -> Value {
    json!({
        "headline": {"type": "boolean", "description": "True: the headline"},
        "thread": {"type": "string", "description": "The thread whose line goes"},
        "entry": {"type": "string", "description": "The id of the entry that goes"},
    })
}

fn view<T>(world: &World, written: &Written, now: u64, see: impl FnOnce(&Given<'_>) -> T) -> Result<T, Error> {
    let boards = world.boards()?;
    let subjects = world.threads.values().map(|live| Subject {
        thread: &live.record.thread,
        asks: live.waiting().map(|card| card.heading().to_owned()),
    });
    Ok(see(&Given {
        subjects: subjects.collect(),
        projects: &world.projects,
        boards: &boards,
        written,
        now,
        today: moment::today(now),
    }))
}

fn worded(given: &Value, key: &str, most: usize) -> Result<String, Error> {
    let said = plain(text(given, key), most);
    if said.is_empty() {
        return fail(format!("Give {key}"));
    }
    Ok(said)
}

fn entry(given: &Value, by: Who, at: u64, until: u64) -> Result<Own, Error> {
    let link = Some(text(given, "link").to_owned()).filter(|l| !l.is_empty());
    if link
        .as_ref()
        .is_some_and(|l| !is_page(l) || l.len() > LINK || l.contains(char::is_whitespace))
    {
        return fail("A link starts with https:// or http://");
    }
    let wrong = match text(given, "went") {
        "wrong" => true,
        "done" => false,
        _ => return fail("Say how it went: wrong or done"),
    };
    Ok(Own {
        id: text(given, "id").trim_start_matches("own/").to_owned(),
        wrong,
        project: plain(text(given, "project"), 40),
        title: worded(given, "title", 80)?,
        word: plain(text(given, "word"), 24),
        line: plain(text(given, "line"), 120),
        link,
        by,
        at,
        until,
    })
}

fn put(world: &World, all: &mut Vec<Own>, mut new: Own, writer: &Writer) -> Result<String, Error> {
    if !new.id.is_empty() {
        let Some(old) = all.iter_mut().find(|e| e.id == new.id) else {
            return fail("That entry is gone. Leave out the id to make a new one");
        };
        writer.may(world, &old.by)?;
        *old = new.clone();
        return Ok(new.id);
    }
    let own = |e: &&Own| (&e.by.thread, &e.by.app) == (&new.by.thread, &new.by.app);
    if all.len() >= ENTRIES || all.iter().filter(own).count() >= EACH {
        return fail(format!(
            "There are too many entries already, at most {EACH} from one agent or app. Take one back first"
        ));
    }
    new.id = new_id()?;
    all.push(new.clone());
    Ok(new.id)
}

/// An entry in which shed-ui itself tells what went wrong, for a week or until the person removes it.
pub fn told(title: &str, line: &str) -> Result<Own, Error> {
    let by = Who {
        name: "shed-ui".into(),
        ..Who::default()
    };
    Ok(Own {
        id: new_id()?,
        wrong: true,
        project: String::new(),
        title: title.into(),
        word: String::new(),
        line: line.into(),
        link: None,
        by,
        at: now(),
        until: now() + LONGEST * HOUR,
    })
}

impl World {
    /// What agents and apps wrote on Home, without what has ended.
    pub fn written(&self) -> Result<Written, Error> {
        let mut all: Written = self.db.get(KEY)?.unwrap_or_default();
        let (now, boards) = (now(), self.boards()?);
        all.headline.take_if(|h| h.until <= now);
        all.lines.retain(|id, l| l.until > now && self.threads.contains_key(id));
        all.entries.retain(|e| e.until > now);
        all.cards.retain(|id, _| boards.iter().any(|b| b.id == *id));
        Ok(all)
    }

    pub fn write_down(&self, all: &Written) -> Result<(), Error> {
        self.db.set(KEY, all)
    }

    /// Home as it is now. No conversation is read for it.
    pub fn home(&self, now: u64) -> Option<Home> {
        view(self, &self.written().ok()?, now, home).ok()
    }

    /// The agent of a thread as a writer on Home, when its thread may do more than read.
    pub fn writer_of(&self, thread: &str) -> Result<Writer, Error> {
        let own = self.thread(thread)?;
        if self.threads.get(thread).is_none_or(only_reads) {
            return fail("This thread may only read, so it cannot write on Home");
        }
        Ok(Writer {
            who: Who {
                name: own.title.clone(),
                thread: Some(thread.to_owned()),
                app: None,
            },
            all: !self.bounded(thread),
            access: own.access,
        })
    }
}

impl Hub {
    /// Write a headline, a line or an entry.
    pub fn write_home(&self, by: By<'_>, given: &Value) -> Result<String, Error> {
        let has = |key: &str| given.get(key).is_some_and(|v| !v.is_null());
        if !["headline", "line", "entry"].iter().any(|k| has(k)) {
            return fail("Give a headline, a line or an entry");
        }
        let hours = given.get("hours").and_then(Value::as_u64).map(|h| h.clamp(1, LONGEST));
        let at = now();
        let until = |usual: u64| at + hours.unwrap_or(usual) * HOUR;
        let mut told = Vec::new();
        {
            let world = self.world();
            let (writer, mut all) = (by.writer(&world)?, world.written()?);
            let who = || writer.who.clone();
            if has("line") {
                let thread = by.meant(&world, text(given, "thread"))?;
                if let Some(old) = all.lines.get(&thread) {
                    writer.may(&world, &old.by)?;
                }
                let line = Saying {
                    text: worded(given, "line", 120)?,
                    by: who(),
                    at,
                    until: until(USUAL),
                    ..Saying::default()
                };
                all.lines.insert(thread, line);
                told.push(format!("The line stays for {} hours", hours.unwrap_or(USUAL)));
            }
            if let Some(new) = given.get("entry").filter(|_| has("entry")) {
                let new = entry(new, who(), at, until(USUAL))?;
                let id = put(&world, &mut all.entries, new, &writer)?;
                told.push(format!("The entry {id} stays for {} hours", hours.unwrap_or(USUAL)));
            }
            if has("headline") {
                if let Some(old) = &all.headline {
                    writer.may(&world, &old.by)?;
                }
                let knew = view(&world, &all, at, troubles)?;
                all.headline = Some(Saying {
                    text: worded(given, "headline", 80)?,
                    by: who(),
                    at,
                    until: until(HEADLINE_USUAL),
                    knew,
                });
                let hours = hours.unwrap_or(HEADLINE_USUAL);
                told.push(format!(
                    "The headline stays for {hours} hours, or until something newer goes wrong"
                ));
            }
            world.write_down(&all)?;
        }
        self.show_home(now());
        Ok(told.join(". "))
    }

    /// Take back what was written on Home. When nobody is named the person does it.
    pub fn unwrite_home(&self, by: Option<By<'_>>, given: &Value) -> Result<(), Error> {
        let mut found = false;
        {
            let (world, thread) = (self.world(), text(given, "thread"));
            let writer = by.map(|by| by.writer(&world)).transpose()?;
            if let Some(by) = by.filter(|_| !thread.is_empty()) {
                by.meant(&world, thread)?;
            }
            let may = |by: &Who| writer.as_ref().map_or(Ok(()), |w| w.may(&world, by));
            let mut all = world.written()?;
            if flag(given, "headline") == Some(true)
                && let Some(old) = all.headline.take()
            {
                may(&old.by)?;
                found = true;
            }
            if let Some(old) = all.lines.remove(thread) {
                may(&old.by)?;
                found = true;
            }
            let id = text(given, "entry").trim_start_matches("own/");
            if let Some(at) = all.entries.iter().position(|e| e.id == id) {
                may(&all.entries.remove(at).by)?;
                found = true;
            }
            world.write_down(&all)?;
        }
        if !found {
            return fail("There is nothing like that on Home");
        }
        self.show_home(now());
        Ok(())
    }

    /// Tell every app of Home, when it is not what they were told last.
    pub fn show_home(&self, now: u64) {
        let mut told = self.home.lock().unwrap_or_else(PoisonError::into_inner);
        let new = self.world().home(now);
        if let Some(home) = new.filter(|new| told.as_ref() != Some(new)) {
            *told = Some(home.clone());
            self.emit(Event::Home { home: Box::new(home) });
        }
    }

    /// Keep Home up to date, for as long as the service runs.
    pub fn mind_home(self: Arc<Self>) {
        let mut events = self.listen();
        self.show_home(now());
        loop {
            match events.blocking_recv() {
                Ok((_, event)) if !counts(&event) => {}
                Ok(_) | Err(RecvError::Lagged(_)) => {
                    while events.try_recv().is_ok() {}
                    self.show_home(now());
                }
                Err(RecvError::Closed) => return,
            }
        }
    }
}

const fn counts(event: &Event) -> bool {
    matches!(
        event,
        Event::Thread { .. }
            | Event::ThreadRemoved { .. }
            | Event::Project { .. }
            | Event::ProjectRemoved { .. }
            | Event::Approval { .. }
    )
}
