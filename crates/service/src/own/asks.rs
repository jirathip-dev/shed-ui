use std::sync::mpsc::{Receiver, Sender, channel};

use shed_ui_core::{Action, Approval, Arg, Choice, Event, Outcome, Reply, Status};

use crate::hub::{Hub, Live};
use crate::{Error, fail};

const FILL: &str = "fill";

/// A form that a tool put in front of the person. Dropping it declines.
pub struct Ask {
    card: Approval,
    form: Option<Action>,
    give: Sender<Vec<Arg>>,
}

impl Live {
    /// What the thread waits for the person to answer.
    pub fn waiting(&self) -> Option<Approval> {
        let own = || self.asks.first().map(|a| a.card.clone());
        self.record.approval.clone().or_else(own)
    }
}

impl Hub {
    fn change_asks<T>(&self, id: &str, change: impl FnOnce(&mut Live) -> T) -> Result<T, Error> {
        let mut world = self.world();
        let live = world.live(id)?;
        let before = live.waiting();
        let out = change(live);
        let now = live.waiting();
        if now == before {
            return Ok(out);
        }
        let status = live.record.thread.status;
        let status = match (&now, status) {
            (Some(_), _) => Status::Approval,
            (None, Status::Approval) => Status::Working,
            _ => status,
        };
        world.edit(id, &|e| self.emit(e), |r| {
            r.thread.status = status;
            if now.is_some() {
                r.thread.snoozed = None;
            }
        })?;
        self.emit(Event::Approval {
            thread: id.to_owned(),
            approval: now,
        });
        Ok(out)
    }

    pub(super) fn put(&self, thread: &str, title: &str, why: &str, form: Action) -> Result<Receiver<Vec<Arg>>, Error> {
        self.show_card(thread, [title, why, "Fill it in"], Some(form))
    }

    pub(super) fn confirm(&self, thread: &str, title: &str, why: &str, yes: &str) -> Result<Receiver<Vec<Arg>>, Error> {
        self.show_card(thread, [title, why, yes], None)
    }

    fn show_card(
        &self,
        thread: &str,
        [title, why, yes]: [&str; 3],
        form: Option<Action>,
    ) -> Result<Receiver<Vec<Arg>>, Error> {
        let id = crate::auth::new_id()?;
        let choice = |id: &str, name: &str, kind: &str| Choice {
            id: id.into(),
            name: name.into(),
            kind: kind.into(),
        };
        let (give, take) = channel();
        let ask = Ask {
            card: Approval {
                id: id.clone(),
                tool: title.to_owned(),
                detail: why.to_owned(),
                options: vec![
                    choice("decline", "Decline", "reject_once"),
                    choice(FILL, yes, "allow_once"),
                ],
            },
            form: form.map(|form| {
                let form = Action {
                    act: "ask.fill".into(),
                    ..form
                };
                form.arg("thread", thread).arg("ask", id)
            }),
            give,
        };
        self.change_asks(thread, |live| live.asks.push(ask))?;
        Ok(take)
    }

    /// Answer a card of the service's own; none when the card is the agent's.
    pub fn answer_ask(&self, thread: &str, ask: &str, choice: &str) -> Result<Option<Reply>, Error> {
        let form = {
            let mut world = self.world();
            let found = world.live(thread)?.asks.iter().find(|a| a.card.id == ask);
            found.map(|a| (a.form.clone(), a.card.tool.clone()))
        };
        let Some((form, title)) = form else { return Ok(None) };
        if choice == FILL && form.is_none() {
            return self.fill_ask(thread, ask, Vec::new()).map(|()| Some(Reply::Done));
        }
        if choice == FILL {
            let outcome = Outcome {
                ask: form,
                text: Some(title),
                ..Outcome::default()
            };
            return Ok(Some(Reply::Outcome { outcome }));
        }
        self.change_asks(thread, |live| live.asks.retain(|a| a.card.id != ask))?;
        Ok(Some(Reply::Done))
    }

    pub fn fill_ask(&self, thread: &str, ask: &str, args: Vec<Arg>) -> Result<(), Error> {
        let taken = self.change_asks(thread, |live| {
            let at = live.asks.iter().position(|a| a.card.id == ask)?;
            Some(live.asks.remove(at))
        })?;
        match taken {
            Some(taken) if taken.give.send(args).is_ok() => Ok(()),
            _ => fail("The agent does not wait for this any more"),
        }
    }
}
