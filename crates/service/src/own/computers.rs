use std::fmt::Write as _;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_core::{Action, Input};

use super::{Tool, text};
use crate::db::Right;
use crate::far::Computer;
use crate::hub::Hub;
use crate::outside::Level;
use crate::pages::link_form;
use crate::{Error, fail};

/// Names the card that asks for a link.
pub const CARD: &str = "link a computer";

/// Names the card that asks where a thread goes on.
pub const MOVE: &str = "move to a computer";
/// Says in that card that the agent that made it had full access.
pub const FULL: &str = "full";

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "computers",
        about: "The person's other computers that are linked to this one, and whether each answers now. Give one as \
                computer to threads, thread_start, thread_read, thread_send, thread_stop or delegate to work there.",
        takes: || json!({}),
        needs: &[],
        run: list,
    },
    Tool {
        name: "computer_link",
        about: "Ask the person to link another computer of theirs, in a card, when they name one that is not linked. \
                You hear of it in a later message, so end your turn. Never ask for its code in the conversation.",
        takes: || {
            json!({"name": {"type": "string", "description": "What the person calls it"},
                "address": {"type": "string", "description": "Only when the person gave one"}})
        },
        needs: &["name"],
        run: ask,
    },
    Tool {
        name: "thread_move",
        about: "Ask the person to continue this thread on another computer of theirs, with its conversation and its \
                code, when they want that. They pick the computer in a card. It moves once you have finished your \
                reply, so end your turn. Commit or push nothing for it.",
        takes: || json!({"next": {"type": "string", "description": "What you do first over there. Left out: wait for a message"}}),
        needs: &[],
        run: leave,
    },
];

fn list(hub: &Arc<Hub>, _: &str, _: &Value) -> Result<String, Error> {
    let all = hub.computers();
    if all.is_empty() {
        return Ok("No computer is linked. computer_link asks the person to link one".into());
    }
    let asked = |c: Computer| std::thread::spawn(move || (c.call(Level::Read, "threads", &json!({})).is_ok(), c));
    let asked: Vec<_> = all.into_iter().map(asked).collect();
    let mut out = String::new();
    for (there, computer) in asked.into_iter().filter_map(|a| a.join().ok()) {
        let state = if there { "answers" } else { "does not answer" };
        writeln!(
            out,
            "- {} ({}): {}, {state}",
            computer.name,
            computer.id,
            computer.level.name()
        )?;
    }
    Ok(out)
}

fn leave(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    if hub.world().thread(own)?.task {
        return fail("You work for another agent, and only its thread can move");
    }
    let goals: Vec<_> = hub.goals().into_iter().map(|c| (c.id, c.name)).collect();
    if goals.is_empty() {
        return fail("No computer is linked that may start work. computer_link asks the person to link one");
    }
    hub.settle_offer(own, MOVE)?;
    let full = hub.world().live(own)?.record.sends_as() == Right::Full;
    let form = Action::new("Move…", "move.later")
        .arg("thread", own)
        .arg("next", text(given, "next"))
        .arg(FULL, if full { "true" } else { "" })
        .input(Input::choice("computer", "Computer", goals));
    let why = "The conversation and the code go along, once this reply is finished. A message from you before then keeps \
               it here.";
    hub.offer(own, ["Continue this thread on another computer?", why], form, MOVE)?;
    Ok("The person sees a card for it. End your turn; the thread moves when they agree".into())
}

fn ask(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let name = text(given, "name");
    if let Ok(known) = hub.computer(name) {
        return Ok(format!("{} is linked already, as {}", known.name, known.id));
    }
    hub.settle_offer(own, CARD)?;
    let title = format!("Link {name}?");
    let why = "This agent would like to use another computer of yours. Make a code there under Settings, Devices and other apps.";
    let form = link_form(text(given, "address")).arg("thread", own);
    hub.offer(own, [&title, why], form, CARD)?;
    Ok("The person sees a card for it. End your turn; a message comes when it is linked".into())
}
