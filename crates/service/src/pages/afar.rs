use serde_json::{Value, json};
use shed_ui_core::{Action, Approval, Block, Glyph, Outcome, Page, Row, Tone, fmt};
use shed_ui_forge::text as at;

use super::{Args, Doors, details, done, empty, go, joined, long, section, text, unknown};
use crate::far::{Computer, Heard};
use crate::hub::Hub;
use crate::outside::Level;
use crate::{Error, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("far", |hub, rest| Ok(hub.far_page(rest).unwrap_or_else(unavailable)))],
    acts: &[("far", |hub, verb, args| hub.far_act(verb, args))],
};

fn unavailable(no: Error) -> Page {
    Page {
        title: "Thread unavailable".into(),
        back: Some("machines".into()),
        blocks: vec![empty(no.0)],
        actions: vec![Action::new("Try again", "far.again")],
        ..Page::default()
    }
}

fn state(thread: &Value) -> (&'static str, Tone) {
    match at(thread, "/status").as_str() {
        "failed" => ("Failed", Tone::Bad),
        "waits for the person" => ("Needs you", Tone::Warn),
        "working" => ("Working", Tone::Info),
        "starting" => ("Starting", Tone::Info),
        "settled" => ("Settled", Tone::Plain),
        "stopped" => ("Stopped", Tone::Plain),
        _ => ("Done", Tone::Good),
    }
}

pub(super) fn thread_row(computer: &Computer, thread: &Value) -> Row {
    let (word, tone) = state(thread);
    let since = thread.get("updated").and_then(Value::as_u64).unwrap_or_default();
    Row::new(Glyph::Chat, at(thread, "/title"))
        .about(joined([at(thread, "/branch"), at(thread, "/agent")]))
        .side(fmt::ago(now(), since))
        .tag(word, tone)
        .tone(tone)
        .to(format!("far/{}/{}", computer.id, at(thread, "/id")))
}

struct Seen {
    computer: Computer,
    thread: String,
    told: Value,
}

impl Seen {
    fn on(&self, key: &str) -> Option<bool> {
        self.told.get(key).and_then(Value::as_bool)
    }

    fn act(&self, name: impl Into<String>, verb: &str) -> Action {
        Action::new(name, format!("far.{verb}"))
            .arg("computer", &self.computer.id)
            .arg("thread", &self.thread)
    }

    fn head(&self) -> Vec<Block> {
        let (word, tone) = state(&self.told);
        let head = Row::new(Glyph::Machine, &self.computer.name)
            .about(joined([at(&self.told, "/branch"), at(&self.told, "/agent")]))
            .tag(word, tone)
            .tone(tone);
        let mut blocks: Vec<Block> = vec![head.into()];
        let trouble = at(&self.told, "/error");
        if !trouble.is_empty() {
            blocks.push(empty(trouble));
        }
        blocks
    }

    fn said(&self) -> Vec<Block> {
        let all = self.told.get("messages").and_then(Value::as_array);
        let block = |one: &Value| {
            let who = if at(one, "/from") == "person" {
                "Person"
            } else {
                "Agent"
            };
            let since = one.get("at").and_then(Value::as_u64).unwrap_or_default();
            [
                section(who, fmt::ago(now(), since)),
                Block::Markdown { text: at(one, "/text") },
            ]
        };
        all.into_iter().flatten().flat_map(block).collect()
    }

    fn question(&self) -> Vec<Block> {
        let below = self.told.get("below").and_then(Value::as_array);
        let row = |one: &Value| {
            let place = format!("far/{}/{}", self.computer.id, at(one, "/id"));
            let row = Row::new(Glyph::Agent, at(one, "/title")).about("Works for this thread and asks for something");
            row.tag("Needs you", Tone::Warn).tone(Tone::Warn).to(place).into()
        };
        let mut blocks: Vec<Block> = below.into_iter().flatten().map(row).collect();
        let asks = self.told.get("asks").cloned().unwrap_or_default();
        let asks: Option<Approval> = serde_json::from_value(asks).ok().flatten();
        let Some(asks) = asks else {
            if blocks.is_empty() && state(&self.told).1 == Tone::Warn {
                let why = Some(at(&self.told, "/why")).filter(|w| !w.is_empty());
                let old = || "Its agent asks for something. Answer on that computer".to_owned();
                blocks.push(empty(why.unwrap_or_else(old)));
            }
            return blocks;
        };
        blocks.push(section("Its agent asks", ""));
        let mut row = Row::new(Glyph::Alert, asks.heading()).tone(Tone::Warn);
        if asks.detail.trim() != asks.heading().trim() {
            row = row.about(&asks.detail);
        }
        let offer = self.on("offer") == Some(true);
        if self.on("answers") == Some(true) {
            for choice in asks.answers().0 {
                if offer && !choice.kind.starts_with("reject") {
                    continue;
                }
                let give = self
                    .act(choice.name, "answer")
                    .arg("asks", &asks.id)
                    .arg("asking", asks.asking.to_string())
                    .arg("choice", choice.id);
                let good = choice.kind.starts_with("allow");
                row = row.act(give.tone(if good { Tone::Good } else { Tone::Plain }));
            }
        }
        blocks.push(row.into());
        if offer {
            blocks.push(empty(format!("Do this on {}", self.computer.name)));
        } else if self.computer.off {
            blocks.push(empty(format!(
                "Answer on {}, or press “Let me answer there again” on its page here",
                self.computer.name
            )));
        } else if self.on("answers") != Some(true) {
            blocks.push(empty(format!(
                "Answer on {}. To answer from here, press “Let me answer from there” on it, under Settings, Devices and other apps",
                self.computer.name
            )));
        }
        blocks
    }

    fn actions(&self) -> Vec<Action> {
        if !self.on("may").unwrap_or(self.computer.level > Level::Read) {
            return Vec::new();
        }
        let rests = !at(&self.told, "/why").is_empty();
        let busy = matches!(state(&self.told).1, Tone::Info | Tone::Warn) && !rests;
        let send = self
            .act("Message…", "send")
            .input(text("text", "Message"))
            .tone(Tone::Good);
        if busy {
            return vec![send, self.act("Stop", "stop")];
        }
        if self.on("stays") == Some(true) {
            return vec![send];
        }
        vec![send, self.act("Settle", "settle")]
    }
}

impl Hub {
    fn sleeping_page(&self, computer: &Computer, thread: &str) -> Option<Page> {
        let world = self.world();
        let list = world.there.get(&computer.id)?;
        if list.contact != shed_ui_core::Contact::Asleep || !world.still_links(computer) {
            return None;
        }
        let id = format!("far/{}/{thread}", computer.id);
        let row = list.threads.iter().find(|t| t.id == id)?;
        let title = row.title.clone();
        let since = jiff::Timestamp::from_second(i64::try_from(list.since).ok()?).ok()?;
        drop(world);
        let time = since
            .to_zoned(jiff::tz::TimeZone::system())
            .strftime("%H:%M")
            .to_string();
        let name = &computer.name;
        Some(Page {
            title,
            back: Some(format!("computer/{}", computer.id)),
            blocks: vec![empty(format!(
                "{name} is asleep since {time}. It opens again when {name} is back."
            ))],
            actions: vec![Action::new("Try again", "far.again")],
            refresh: 2,
            ..Page::default()
        })
    }

    fn far_page(&self, place: &str) -> Result<Page, Error> {
        let (id, thread) = place.split_once('/').unwrap_or((place, ""));
        let computer = self.computer(id)?;
        let read = computer.have("thread_read", &json!({"thread": thread, "messages": 40, "seen": true}));
        let told = match read {
            Err(no)
                if no
                    .0
                    .starts_with(&format!("{}: {} ", computer.name, crate::outside::SILENT)) =>
            {
                return self.sleeping_page(&computer, thread).ok_or(no);
            }
            other => other?,
        };
        let seen = Seen {
            told: told.get("structuredContent").cloned().unwrap_or_default(),
            thread: thread.to_owned(),
            computer,
        };
        let mut blocks = seen.head();
        blocks.extend(seen.said());
        blocks.extend(seen.question());
        if seen.on("may") == Some(false) {
            blocks.push(empty("With this link you can only look at this thread from here"));
        }
        let folder = Some(at(&seen.told, "/folder")).filter(|f| !f.is_empty());
        blocks.extend(details(folder.map(|f| long("Folder", f)).into_iter().collect()));
        Ok(Page {
            title: at(&seen.told, "/title"),
            back: Some(format!("computer/{id}")),
            actions: seen.actions(),
            blocks,
            refresh: 2,
            ..Page::default()
        })
    }

    fn answer_there(&self, computer: &Computer, thread: &str, args: &Args) -> Result<Outcome, Error> {
        let mut given = json!({"thread": thread, "asks": args.need("asks")?, "choice": args.get("choice")});
        if let Some(given) = given.as_object_mut() {
            if let Some(asking) = args.asking()? {
                given.insert("asking".into(), asking.into());
            }
            if args.get("choice").is_empty() {
                given.insert("form".into(), json!(args.0));
            }
        }
        let told = computer.have("thread_answer", &given)?;
        let told = told.get("structuredContent").cloned().unwrap_or_default();
        self.told_there(computer, thread, Heard::Took);
        let form = told.get("form").cloned().unwrap_or_default();
        let Some(form) = serde_json::from_value::<Option<Action>>(form)? else {
            return Ok(done("Answered"));
        };
        let form = Action {
            act: "far.answer".into(),
            args: Vec::new(),
            ..form
        };
        Ok(Outcome {
            ask: Some(
                form.arg("computer", &computer.id)
                    .arg("thread", thread)
                    .arg("asks", args.need("asks")?)
                    .arg("asking", args.get("asking")),
            ),
            text: Some(at(&told, "/title")),
            ..Outcome::default()
        })
    }

    fn far_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        if verb == "again" {
            return Ok(Outcome::default());
        }
        let computer = self.computer(args.need("computer")?)?;
        let thread = args.get("thread");
        match verb {
            "start" => {
                let full = computer.level == Level::Full;
                let given = json!({"prompt": args.need("text")?, "project": args.get("project"),
                    "worktree": args.on("worktree"), "access": if full { "full" } else { "ask" }});
                let told = computer.have("thread_start", &given)?;
                let new = at(&told, "/structuredContent/thread");
                self.told_there(&computer, &new, Heard::Works(args.need("text")?));
                Ok(go(format!("far/{}/{new}", computer.id)))
            }
            "send" => {
                self.send_there(None, (&computer, computer.level), thread, args.need("text")?)?;
                self.told_there(&computer, thread, Heard::Works(args.need("text")?));
                Ok(done("Sent"))
            }
            "answer" => self.answer_there(&computer, thread, args),
            "stop" => {
                computer.have("thread_stop", &json!({"thread": thread}))?;
                self.told_there(&computer, thread, Heard::Over);
                Ok(done("Stopped"))
            }
            "settle" => {
                computer.have("thread_settle", &json!({"thread": thread}))?;
                self.told_there(&computer, thread, Heard::Took);
                if args.on("stay") {
                    return Ok(done("Settled"));
                }
                Ok(go(format!("computer/{}", computer.id)))
            }
            _ => unknown(),
        }
    }
}
