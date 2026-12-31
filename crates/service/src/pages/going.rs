use std::sync::Arc;

use shed_ui_core::{Action, Block, Glyph, Moved, Outcome, Page, Row, Tone};

use super::{Args, Doors, done, empty, go, section, sure, unknown};
use crate::db::Right;
use crate::far::{Computer, Trip, Way, Went};
use crate::hub::Hub;
use crate::outside::Level;
use crate::own::{FULL, MOVE};
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("move", |hub, rest| hub.going_page(rest))],
    acts: &[("move", Hub::going_act)],
};

fn away(id: &str, moved: &Moved) -> Row {
    let (title, about, back) = if moved.under_way() {
        (
            format!("On its way to {}", moved.name),
            "That computer did not say that the thread arrived. Look there before you go on here",
            "Go on here now? The thread may have arrived there, and then both go on.",
        )
    } else {
        (
            format!("Goes on on {}", moved.name),
            "The thread here is only for reading now",
            "Go on here again? What was done on the other computer does not come back.",
        )
    };
    Row::new(Glyph::Machine, title)
        .about(about)
        .to(moved.place.clone())
        .act(sure("Go on here", "move.back", back).arg("thread", id))
}

impl Hub {
    /// The computers a thread can move to.
    pub fn goals(&self) -> Vec<Computer> {
        let mut all = self.computers();
        all.retain(|c| c.level > Level::Read);
        all
    }

    pub(super) fn going_page(&self, id: &str) -> Result<Page, Error> {
        let (thread, going) = {
            let mut world = self.world();
            let record = &world.live(id)?.record;
            (record.thread.clone(), record.going.clone())
        };
        let act = |name: &str, verb: &str| Action::new(name, format!("move.{verb}")).arg("thread", id);
        let mut blocks: Vec<Block> = Vec::new();
        if self.bounded(id) {
            let row = Row::new(Glyph::Key, "Started over a link without full access")
                .about("Its agent cannot use your other threads or your links")
                .act(
                    act("Make it a normal thread", "free")
                        .confirm("Let its agent do what the agents of your own threads may do?"),
                );
            blocks.push(row.into());
        }
        if let Some(moved) = &thread.moved {
            blocks.push(away(id, moved).into());
        } else {
            let row = |c: &Computer| {
                let row = Row::new(Glyph::Machine, &c.name).about(&c.url);
                if going.as_ref().is_some_and(|g| g.computer == c.id) {
                    return row
                        .tag("When its agent is done", Tone::Info)
                        .act(act("Stay here", "stay"))
                        .into();
                }
                let (name, verb) = if thread.active() {
                    ("Continue there when it is done", "later")
                } else {
                    ("Continue there", "to")
                };
                row.act(act(name, verb).arg("computer", &c.id).tone(Tone::Good)).into()
            };
            let goals = self.goals();
            blocks.push(section("Computers", ""));
            blocks.extend(goals.iter().map(row));
            if goals.is_empty() {
                blocks.push(empty("No computer is linked that may start work"));
            }
            let new = Row::new(Glyph::Machine, "Another computer with shed-ui").about("Link it first");
            blocks.push(new.act(self.link_form("", true)).into());
        }
        Ok(Page {
            title: format!("Continue “{}” on another computer", thread.title),
            about: "The conversation goes along, with commits that were not pushed, changes and new files. Ignored \
                    files such as .env stay here."
                .into(),
            blocks,
            refresh: 3,
            ..Page::default()
        })
    }

    pub(super) fn going_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let id = args.need("thread")?;
        match verb {
            "to" => {
                let trip = Trip {
                    thread: id.to_owned(),
                    computer: args.need("computer")?.to_owned(),
                    adding: args.on("adding"),
                    ..Trip::default()
                };
                self.go_there(&trip)
            }
            "later" => {
                let computer = self.computer(args.need("computer")?)?;
                let full = args.on(FULL) && self.world().live(id)?.record.sends_as() == Right::Full;
                let trip = Trip {
                    thread: id.to_owned(),
                    computer: computer.id,
                    adding: false,
                    next: args.some("next"),
                    right: if full { Right::Full } else { Right::Asks },
                };
                self.settle_offer(id, MOVE)?;
                self.edit(id, |r| (r.going, r.parked) = (Some(trip), false))?;
                Ok(done(format!("It moves to {} when its agent is done", computer.name)))
            }
            "stay" => {
                self.edit(id, |r| r.going = None)?;
                Ok(done("It stays here"))
            }
            "back" => {
                let mut world = self.world();
                world.edit(id, &|e| self.emit(e), |r| {
                    (r.thread.moved, r.thread.settled) = (None, false);
                    let next = r.way.take().and_then(Way::words);
                    r.stay_with(next);
                })?;
                self.emit(world.live(id)?.waits(id));
                Ok(Outcome {
                    thread: Some(id.to_owned()),
                    ..Outcome::default()
                })
            }
            "free" => {
                self.edit(id, |r| r.by = None)?;
                Ok(done("It is a normal thread now"))
            }
            _ => unknown(),
        }
    }

    fn go_there(self: &Arc<Self>, trip: &Trip) -> Result<Outcome, Error> {
        let computer = self.computer(&trip.computer)?;
        let address = match self.move_out(trip)? {
            Went::There(moved) => {
                return Ok(Outcome {
                    text: Some(format!("It goes on on {}", moved.name)),
                    ..go(moved.place)
                });
            }
            Went::Unsure(why) => return Ok(done(why)),
            Went::Missing(address) => address,
        };
        if computer.level < Level::Full {
            return fail(format!(
                "{} does not have this project, and the link may not add it. Add {address} there first",
                computer.name
            ));
        }
        let ask = Action::new("Add project and move", "move.to")
            .arg("thread", &trip.thread)
            .arg("computer", &trip.computer)
            .arg("adding", "true")
            .confirm(format!(
                "{} does not have this project. Clone {address} there?",
                computer.name
            ));
        Ok(Outcome {
            ask: Some(ask),
            ..Outcome::default()
        })
    }
}
