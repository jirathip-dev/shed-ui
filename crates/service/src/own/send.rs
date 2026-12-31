use std::sync::Arc;

use serde_json::Value;

use super::threads::CHANGED;
use super::{flag, text};
use crate::calls::Pressed;
use crate::db::{Held, Right, Sender};
use crate::hub::{Hub, World};
use crate::{Error, fail};

/// Why an urgent message for a thread on another computer is an ordinary one.
pub const NOT_AFAR: &str = "It is not urgent there: on another computer a message always waits for its turn";
const NOT_URGENT: &str = "It is not urgent there: only the control thread may send that, and an agent and the ones it \
                          started";

const BACK: &str = "That agent went away and may not have got it, so it waits there for the person";
const UNSURE: &str = "It is not known whether that agent got your message";

fn sent(waiting: usize) -> String {
    match waiting {
        0 => "Sent".into(),
        1 => "Sent. It waits there until that agent can read it".into(),
        n => format!("Sent. {n} messages of yours wait there now"),
    }
}

/// Send a message to another thread, into its running turn when it is urgent and may be.
pub fn send(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let id = text(given, "thread");
    let (since, sender) = {
        let mut world = hub.world();
        (world.live(own)?.since(), world.sender(own))
    };
    let right = sender.right;
    let prompt = Held::new(text(given, "text").to_owned(), Vec::new()).sent_from(sender);
    let may = |world: &World| {
        world.still(own, since)?;
        if world.sender(own).right != right {
            return fail(CHANGED);
        }
        world.reach(own, id)?;
        world.has_room(id)
    };
    let pressed = if flag(given, "urgent") == Some(true) {
        Some(hub.send_urgent(id, prompt, &may, &|world| world.may_press(own, id))?)
    } else {
        hub.accept_itself(id, prompt, |world| may(world))?;
        None
    };
    if flag(given, "wait") == Some(true) {
        let told = hub.told_when_done(own, id)?;
        let pressed = match pressed {
            Some(Pressed::Unsure(key)) => Some(hub.pressed(id, key).unwrap_or(Pressed::Unsure(key))),
            known => known,
        };
        return Ok(match pressed {
            Some(Pressed::NotAllowed) => format!("{told}\n\n{NOT_URGENT}"),
            Some(Pressed::Back) => format!("{told}\n\nThis is not about your message. {BACK}"),
            Some(Pressed::Unsure(_)) => format!("{told}\n\n{UNSURE}"),
            _ => told,
        });
    }
    let waits = || sent(hub.world().waiting_of(id, &Held::agent_of(own)));
    Ok(match pressed {
        Some(Pressed::Joined) => "Sent. It went into the running turn".into(),
        Some(Pressed::Back) => format!("Sent. {BACK}"),
        Some(Pressed::Unsure(_)) => format!("Sent. {UNSURE}"),
        Some(Pressed::NotAllowed) => format!("{}. {NOT_URGENT}", waits()),
        Some(Pressed::Waits) | None => waits(),
    })
}

impl World {
    /// The agent of a thread as a sender.
    pub fn sender(&self, own: &str) -> Sender {
        let live = self.threads.get(own);
        Sender {
            name: Held::agent_of(own),
            right: live.map_or(Right::Asks, |l| l.record.sends_as()),
        }
    }

    fn may_press(&self, own: &str, id: &str) -> bool {
        let started = |one: &str, other: &str| {
            let record = self.threads.get(one).map(|l| &l.record);
            record.is_some_and(|r| {
                let handed = r.thread.parent.as_deref().filter(|_| r.thread.task);
                r.starter.as_deref().or(handed) == Some(other)
            })
        };
        self.thread(own).is_ok_and(|t| t.control) || started(own, id) || started(id, own)
    }
}
