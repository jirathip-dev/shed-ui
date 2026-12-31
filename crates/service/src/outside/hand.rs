use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_core::needs::needs;
use shed_ui_core::{Approval, Arg, Body, Event, Reply, Stand, Thread};

use super::tools::{Said, Tool};
use super::{Level, Outsider};
use crate::hub::{Hub, World};
use crate::own::{FILL, OVER, text};
use crate::{Error, fail};

/// The tool with which the person answers from another computer. No agent is offered it.
pub const ANSWER: &str = "thread_answer";

pub const TOOL: Tool = Tool {
    name: ANSWER,
    about: "Answer what the agent of a thread asks, for the person.",
    takes: || {
        json!({"thread": {"type": "string", "description": "Its id"},
            "asks": {"type": "string", "description": "The id of the question"},
            "asking": {"type": "integer", "description": "The number of this asking"},
            "choice": {"type": "string", "description": "The id of the answer"},
            "form": {"type": "array", "description": "A filled in form in place of a choice"}})
    },
    needs: &["thread", "asks"],
    level: Level::Full,
    run: answer,
};

fn answer(hub: &Arc<Hub>, who: &Outsider, given: &Value) -> Result<Said, Error> {
    let (thread, asks) = (text(given, "thread"), text(given, "asks"));
    let form = given.get("form");
    let may = |world: &World| {
        who.current(world, ANSWER, thread)?;
        let Some(number) = given.get("asking") else {
            return Ok(());
        };
        let live = world.threads.get(thread).ok_or_else(|| Error(OVER.into()))?;
        let own = live.asks.iter().find(|a| a.is(asks)).map(crate::own::Ask::asking);
        let permission = live.record.approval.as_ref().filter(|a| a.id == asks);
        let open = own.or_else(|| permission.map(|a| a.asking));
        if open.is_some() && open == number.as_u64() {
            Ok(())
        } else {
            fail(OVER)
        }
    };
    {
        let mut world = hub.world();
        may(&world)?;
        if world.live(thread)?.is_offer(asks) && (form.is_some() || text(given, "choice") == FILL) {
            return fail(format!("Do this on {}", hub.config.called()));
        }
    }
    let mut data = json!({"thread": thread});
    if let Some(form) = form {
        let form: Vec<Arg> = serde_json::from_value(form.clone())?;
        hub.fill_when(thread, asks, form, &may)?;
    } else if let Reply::Outcome { outcome } = hub.answer_when(thread, asks, text(given, "choice"), &may)? {
        data = json!({"thread": thread, "form": outcome.ask, "title": outcome.text});
    }
    if data.get("form").is_none_or(Value::is_null) {
        hub.world().came(who, thread, "Answered", &|e| hub.emit(e));
    }
    Ok(Said {
        text: "Answered".to_owned(),
        data,
    })
}

impl Outsider {
    /// Whether the person at that computer may do here what they may do there.
    pub fn may_trust(&self) -> bool {
        self.computer.is_some() && (self.trusted || self.level == Level::Full)
    }

    /// Whether it may write to a thread, stop it and settle it.
    pub fn may_change(&self, world: &World, thread: &str) -> bool {
        (self.by_hand || self.level > Level::Read) && self.reach(world, thread).is_ok()
    }
}

impl World {
    pub(super) fn has_work(&self, id: &str) -> bool {
        self.thread(id).is_ok_and(Thread::active) || self.tasks(id).iter().any(Thread::active)
    }

    pub(super) fn came(&mut self, who: &Outsider, id: &str, what: &str, emit: &dyn Fn(Event)) {
        if who.by_hand {
            let text = format!("{what} from {}", who.name);
            self.say(id, emit, Body::Note { text }).ok();
        }
    }

    pub(super) fn shown_to(&mut self, who: &Outsider, id: &str) -> Result<Value, Error> {
        let may = who.may_change(self, id);
        let live = self.live(id)?;
        let asks = live.waiting();
        let offer = asks.as_ref().is_some_and(|a| live.is_offer(&a.id));
        let asks = asks.map(|card| {
            if who.by_hand {
                card
            } else {
                Approval {
                    tool: card.heading().to_owned(),
                    ..Approval::default()
                }
            }
        });
        let thread = self.thread(id)?;
        let (why, stays) = (thread.held_up().map(|(why, _)| why), thread.control);
        let threads: Vec<&Thread> = self.threads.values().map(|l| &l.record.thread).collect();
        let below = needs(&threads)
            .into_iter()
            .filter(|n| n.stand == Stand::NeedsYou && n.at.id == id && n.of.id != id);
        let below: Vec<Value> = below.map(|n| json!({"id": n.of.id, "title": n.of.title})).collect();
        Ok(
            json!({"may": may, "answers": who.by_hand, "asks": asks, "offer": offer, "below": below,
            "why": why, "stays": stays}),
        )
    }
}
