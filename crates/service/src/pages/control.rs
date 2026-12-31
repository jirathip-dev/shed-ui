use std::sync::Arc;

use shed_ui_core::control::{ABOUT, CHOOSE, NAME, in_charge};
use shed_ui_core::{Action, Block, Change, Glyph, Outcome, Page, Row, Thread, Tone, fmt};

use super::{Args, Doors, done, empty, line, pick, section, switch, text, unknown};
use crate::control::{AGAIN, Charge, Kind, Ledger, NOTE, UNREADABLE, Wishes};
use crate::hub::Hub;
use crate::{Error, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("control", |hub, _| Ok(hub.control_page()))],
    acts: &[("control", |hub, verb, args| hub.control_act(verb, args))],
};

const MOST: u64 = 24 * 60;

fn chosen(thread: &Thread) -> Row {
    let mut row = Row::new(Glyph::Chat, &thread.title).about("Stays on top of the list, and no rule settles it");
    for action in in_charge(&thread.id) {
        row = row.act(action);
    }
    if let Some(full) = (thread.used * 100).checked_div(thread.window) {
        row = row.side(format!("{full} % full"));
    }
    row.thread = Some(thread.id.clone());
    row
}

fn quoted(said: &str, none: &str) -> Block {
    Row::new(Glyph::None, if said.is_empty() { none } else { said }).into()
}

fn unreadable() -> Block {
    let row = Row::new(Glyph::Alert, UNREADABLE).about(AGAIN).tone(Tone::Warn);
    row.act(Action::new("Remove", "control.known")).into()
}

fn full() -> Block {
    let row = Row::new(Glyph::Alert, "Its session is full, and it did not write its note")
        .about("It goes on as it is. Start it over yourself when nothing in it is worth keeping");
    row.tone(Tone::Warn).into()
}

fn hearing(wishes: &Wishes, charge: &Charge) -> Vec<Block> {
    let row = |(kind, _, name): &(Kind, &str, &str)| {
        let row = Row::new(Glyph::None, *name);
        if !wishes.news.contains(kind) {
            return row.side("No").into();
        }
        let skipped = charge.wants.as_ref().is_some_and(|w| !w.contains(kind));
        if skipped {
            row.about("It chose to leave these out")
        } else {
            row
        }
        .side("Yes")
        .into()
    };
    let mut rows: Vec<Block> = Kind::ALL.iter().map(row).collect();
    let mut every =
        Row::new(Glyph::None, "One message at most").side(format!("Every {}", fmt::duration(wishes.every * 60)));
    if !charge.muted.is_empty() {
        every = every.about(format!("It wants nothing of {} threads", charge.muted.len()));
    }
    rows.push(every.into());
    rows
}

fn hearing_form(wishes: &Wishes) -> Action {
    let form = Action::new("Change what it hears", "control.hear");
    let form = Kind::ALL.iter().fold(form, |form, (kind, id, name)| {
        form.input(switch(id, name, wishes.news.contains(kind)))
    });
    form.input(line("every", "Minutes between two messages").value(wishes.every.to_string()))
}

impl Hub {
    fn control_page(&self) -> Page {
        let (ledger, thread, others, lost) = {
            let world = self.world();
            let mut all: Vec<Thread> = world.threads.values().map(|l| l.record.thread.clone()).collect();
            all.retain(|t| t.is_shelved() && t.moved.is_none() && !t.status.busy() && !t.control);
            all.sort_by_key(|t| std::cmp::Reverse(t.updated));
            (
                world.ledger.clone(),
                world.control_thread().cloned(),
                all,
                world.control_lost().is_some(),
            )
        };
        let Ledger {
            wishes, charge, lines, ..
        } = ledger;
        let (charge, waits) = (charge.unwrap_or_default(), lines.len());
        let known: Vec<(String, String)> = others.into_iter().map(|t| (t.id, t.title)).collect();
        let name = if thread.is_some() {
            "Choose another thread"
        } else {
            "Choose a thread"
        };
        let mut actions = Vec::new();
        if !known.is_empty() {
            let from = thread.as_ref().map_or("", |t| &t.id);
            let choose = Action::new(name, "control.set").arg("from", from);
            actions.push(choose.input(pick("thread", "Thread", None, known, None)));
        }
        let orders = Action::new("Write what it does", "control.rules")
            .input(text("rules", "What you want of it").value(&wishes.rules));
        actions.extend([orders, hearing_form(&wishes)]);
        let mut blocks: Vec<Block> = lost.then(unreadable).into_iter().collect();
        blocks.extend(thread.iter().map(|t| Block::from(chosen(t))));
        if thread.is_none() {
            blocks.push(empty(CHOOSE));
        }
        blocks.extend(charge.gave_up().then(full));
        blocks.push(section("What you want of it", ""));
        blocks.push(quoted(
            &wishes.rules,
            "Nothing yet. It hears this whenever its session starts",
        ));
        blocks.push(section("What it hears", "In one message, never during a turn"));
        if waits > 0 {
            blocks.push(Row::new(Glyph::None, "News that wait").side(waits.to_string()).into());
        }
        blocks.extend(hearing(&wishes, &charge));
        if thread.is_some() {
            blocks.push(section("What it wrote down for itself", ""));
            blocks.push(quoted(&charge.note, "Nothing yet"));
        }
        Page {
            title: NAME.into(),
            about: ABOUT.into(),
            actions,
            blocks,
            refresh: 10,
            ..Page::default()
        }
    }

    fn control_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "set" => {
                let from = args.get("from").to_owned();
                let id = args.need("thread")?;
                self.change(id, Change::Control { from })?;
                let now = self.world().is_control(id);
                Ok(done(if now {
                    "It is the control thread now"
                } else {
                    "It is the control thread after this turn"
                }))
            }
            "off" => {
                self.end_control(args.need("thread")?)?;
                Ok(done("It is a normal thread again"))
            }
            "over" => {
                let id = args.need("thread")?;
                self.clear_when(id, &|world| world.charged(id))?;
                Ok(done("It starts over with the next message"))
            }
            "rules" => {
                let rules: String = args.get("rules").trim().chars().take(NOTE).collect();
                self.world().rule(|l| l.wishes.rules = rules)?;
                Ok(done("It hears this with its next message"))
            }
            "hear" => {
                let every = args.number("every")?.clamp(1, MOST);
                let on = Kind::ALL.iter().filter(|(_, id, _)| args.on(id));
                let news = on.map(|(kind, ..)| *kind).collect();
                self.world().rule(|l| (l.wishes.news, l.wishes.every) = (news, every))?;
                Ok(done("Saved"))
            }
            "known" => {
                self.forget_lost()?;
                Ok(Outcome::default())
            }
            "writing" => {
                self.control_waits(args.need("thread")?, now());
                Ok(Outcome::default())
            }
            _ => unknown(),
        }
    }
}
