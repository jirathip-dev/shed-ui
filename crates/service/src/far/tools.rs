use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use shed_ui_core::mention::FAR_LINK;
use shed_ui_core::{Access, Thread, mention};
use shed_ui_forge::text as at;

use super::Computer;
use crate::calls::Since;
use crate::hub::Hub;
use crate::outside::Level;
use crate::own::{flag, text};
use crate::{Error, fail};

/// The tools for threads that also work on another computer.
pub const CARRIED: &[&str] = &[
    "delegate",
    "threads",
    "thread_read",
    "thread_send",
    "thread_start",
    "thread_stop",
    "thread_change",
];

/// What agents read about the parameter that names one.
pub const ABOUT: &str = "Do it on this linked computer: its name or id, from the tool computers. Left out: here. \
    It has its own copy of the project, so push what the work there needs";

const PATIENCE: Duration = Duration::from_mins(20);
const TURN: u64 = 15;

struct Far<'a> {
    hub: &'a Arc<Hub>,
    computer: Computer,
    own: Thread,
    since: Since,
}

/// Do what a tool does on the computer that was named; none when none was.
pub fn carried(hub: &Arc<Hub>, own: &str, tool: &str, given: &Value) -> Option<Result<String, Error>> {
    let wanted = text(given, "computer");
    if wanted.is_empty() || !CARRIED.contains(&tool) {
        return None;
    }
    Some(Far::new(hub, own, wanted).and_then(|far| far.run(tool, given)))
}

impl<'a> Far<'a> {
    fn new(hub: &'a Arc<Hub>, own: &str, wanted: &str) -> Result<Self, Error> {
        let (thread, since) = {
            let mut world = hub.world();
            let live = world.live(own)?;
            (live.record.thread.clone(), live.since())
        };
        Ok(Self {
            hub,
            computer: hub.computer(wanted)?,
            own: thread,
            since,
        })
    }

    fn most(&self) -> Level {
        match self.own.access {
            Access::Ask => Level::Ask,
            Access::Full => Level::Full,
        }
    }

    fn call(&self, tool: &str, given: &Value) -> Result<Value, Error> {
        self.computer.call(self.most(), tool, given)
    }

    fn run(&self, tool: &str, given: &Value) -> Result<String, Error> {
        let thread = text(given, "thread");
        let waits = |usual: bool| flag(given, "wait").unwrap_or(usual);
        match tool {
            "threads" => self
                .call("threads", &json!({"query": text(given, "query")}))
                .map(|t| said(&t)),
            "thread_change" => {
                let mut there = given.clone();
                there.as_object_mut().and_then(|t| t.remove("computer"));
                self.call("thread_change", &there).map(|t| said(&t))
            }
            "thread_stop" => self.call("thread_stop", &json!({"thread": thread})).map(|t| said(&t)),
            "thread_read" if waits(false) => self.wait(thread),
            "thread_read" => self.read(thread),
            "thread_send" => {
                self.still()?;
                self.call("thread_send", &json!({"thread": thread, "text": text(given, "text")}))?;
                if waits(false) {
                    self.wait(thread)
                } else {
                    Ok("Sent".into())
                }
            }
            _ => {
                let thread = self.start(given)?;
                if tool == "delegate" && waits(true) {
                    return self.wait(&thread);
                }
                let title = Some(text(given, "title"))
                    .filter(|t| !t.is_empty())
                    .unwrap_or("the thread");
                Ok(format!(
                    "Started as thread {thread} on {}. Read it with thread_read and the same computer. A link for the person: {}",
                    self.computer.name,
                    self.link(title, &thread)
                ))
            }
        }
    }

    fn link(&self, title: &str, thread: &str) -> String {
        mention::link(title, &format!("{FAR_LINK}{}/{thread}", self.computer.id))
    }

    fn start(&self, given: &Value) -> Result<String, Error> {
        if self.own.task {
            return fail("You already work for another agent. Do this yourself");
        }
        self.still()?;
        let most = self.most().min(self.computer.level);
        let named = text(given, "project");
        let project = self.computer.project(most, Path::new(&self.own.cwd), named)?;
        let mut ask = json!({
            "project": project.get("id"), "prompt": text(given, "prompt"),
            "access": if most == Level::Full { "full" } else { "ask" },
            "worktree": flag(given, "worktree").unwrap_or(true), "review": flag(given, "review"),
        });
        if let Some(ask) = ask.as_object_mut() {
            for key in ["title", "agent", "model"] {
                let value = text(given, key);
                if !value.is_empty() {
                    ask.insert(key.into(), value.into());
                }
            }
        }
        self.still()?;
        let begun = self.call("thread_start", &ask)?;
        let thread = at(&begun, "/structuredContent/thread");
        let Err(stopped) = self.still() else { return Ok(thread) };
        let turn = begun.pointer("/structuredContent/turn").filter(|t| t.is_u64());
        if turn.is_some_and(|turn| {
            let only = json!({"thread": thread, "turn": turn});
            self.call("thread_stop", &only).is_ok()
        }) {
            return Err(stopped);
        }
        fail(format!(
            "{}. The agent had just started as thread {thread} on {} and was not stopped there: {}",
            stopped.0,
            self.computer.name,
            self.link("look there", &thread)
        ))
    }

    fn still(&self) -> Result<(), Error> {
        self.hub.world().still(&self.own.id, self.since)
    }

    fn read(&self, thread: &str) -> Result<String, Error> {
        let told = self.call("thread_read", &json!({"thread": thread, "messages": 1}))?;
        Ok(self.shown(thread, &told))
    }

    fn shown(&self, thread: &str, told: &Value) -> String {
        let title = at(told, "/structuredContent/title");
        format!(
            "On {}, {}\n\n{}",
            self.computer.name,
            self.link(&title, thread),
            said(told)
        )
    }

    fn wait(&self, thread: &str) -> Result<String, Error> {
        let until = Instant::now() + PATIENCE;
        loop {
            let told = self.call("thread_wait", &json!({"thread": thread, "seconds": TURN}))?;
            let state = at(&told, "/structuredContent/status");
            if !matches!(state.as_str(), "working" | "starting") {
                return Ok(self.shown(thread, &told));
            }
            if !self.hub.world().thread(&self.own.id)?.status.busy() {
                return fail("The person stopped this turn");
            }
            if Instant::now() > until {
                return Ok(format!(
                    "Thread {thread} still works. Call thread_read with wait to go on waiting"
                ));
            }
        }
    }
}

fn said(told: &Value) -> String {
    at(told, "/content/0/text")
}
