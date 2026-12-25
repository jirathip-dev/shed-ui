use std::sync::mpsc::{Receiver, Sender, channel};

use shed_client::proto::Question;
use shed_ui_core::{Action, Approval, Arg, Choice, Event, Outcome, Reply, Status};

use crate::guests::Letter;
use crate::hub::{Hub, Live};
use crate::{Error, fail};

pub const FILL: &str = "fill";

/// A form that a tool put in front of the person. Dropping it declines.
pub struct Ask {
    card: Approval,
    form: Option<Action>,
    about: Option<String>,
    to: To,
}

enum To {
    Tool(Sender<Vec<Arg>>),
    Agent(Box<Question>),
    Nobody,
}

pub fn choice(id: &str, name: &str, kind: &str) -> Choice {
    Choice {
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
    }
}

impl Ask {
    /// Whether the agent waits for the answer.
    pub const fn blocks(&self) -> bool {
        self.about.is_none()
    }

    /// A form of the agent itself.
    pub fn of_agent(question: Question, card: Approval, form: Action) -> Self {
        Self {
            card,
            form: Some(form),
            about: None,
            to: To::Agent(Box::new(question)),
        }
    }

    /// The agent's form that this card is about.
    pub const fn question(&self) -> Option<&Question> {
        match &self.to {
            To::Agent(question) => Some(question),
            _ => None,
        }
    }
}

impl Live {
    /// What the thread waits for the person to answer.
    pub fn waiting(&self) -> Option<Approval> {
        let blocks = self.asks.iter().find(|a| a.blocks());
        let own = || blocks.or_else(|| self.asks.first()).map(|a| a.card.clone());
        self.record.approval.clone().or_else(own)
    }

    /// Whether the agent cannot go on before the person answers.
    pub fn blocked(&self) -> bool {
        self.record.approval.is_some() || self.asks.iter().any(Ask::blocks)
    }
}

impl Hub {
    pub fn change_asks<T>(&self, id: &str, change: impl FnOnce(&mut Live) -> T) -> Result<T, Error> {
        let mut world = self.world();
        let live = world.live(id)?;
        let before = live.waiting();
        let out = change(live);
        let now = live.waiting();
        if now == before {
            return Ok(out);
        }
        let status = live.record.thread.status;
        let blocked = live.blocked();
        let status = match (blocked, status) {
            (true, _) => Status::Approval,
            (false, Status::Approval) => Status::Working,
            _ => status,
        };
        world.edit(id, &|e| self.emit(e), |r| {
            r.thread.status = status;
            if blocked {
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
        self.show_card(thread, [title, why, "Fill it in"], Some(form), None)
    }

    /// Offer something a page can do, in a card of the thread. `about` names it for [`Hub::settle_offer`].
    pub fn offer(&self, thread: &str, [title, why]: [&str; 2], form: Action, about: &str) -> Result<(), Error> {
        let yes = form.name.clone();
        self.show_card(thread, [title, why, &yes], Some(form), Some(about.to_owned()))
            .map(drop)
    }

    /// Take away the card of what is done.
    pub fn settle_offer(&self, thread: &str, about: &str) -> Result<(), Error> {
        self.change_asks(thread, |live| live.asks.retain(|a| a.about.as_deref() != Some(about)))
    }

    /// Ask what to do with the message of a guest.
    pub fn offer_letter(&self, thread: &str, letter: &Letter) -> Result<(), Error> {
        let look = (!letter.files.is_empty()).then(|| choice("look", "Look at the files", "allow_always"));
        let sent = [
            choice("dismiss", "Dismiss", "reject_once"),
            choice("send", "Send", "allow_once"),
        ];
        let ask = Ask {
            card: Approval {
                id: letter.id.clone(),
                tool: "A guest wrote".into(),
                detail: letter.whole(),
                options: sent.into_iter().chain(look).collect(),
            },
            form: None,
            about: Some(letter.id.clone()),
            to: To::Nobody,
        };
        self.change_asks(thread, |live| live.asks.push(ask))
    }

    pub(super) fn confirm(&self, thread: &str, title: &str, why: &str, yes: &str) -> Result<Receiver<Vec<Arg>>, Error> {
        self.show_card(thread, [title, why, yes], None, None)
    }

    fn show_card(
        &self,
        thread: &str,
        [title, why, yes]: [&str; 3],
        form: Option<Action>,
        about: Option<String>,
    ) -> Result<Receiver<Vec<Arg>>, Error> {
        let id = crate::auth::new_id()?;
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
                if about.is_some() {
                    return form;
                }
                let form = Action {
                    act: "ask.fill".into(),
                    ..form
                };
                form.arg("thread", thread).arg("ask", id)
            }),
            about,
            to: To::Tool(give),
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
        if choice != FILL && self.answer_question(thread, ask, choice)? {
            return Ok(Some(Reply::Done));
        }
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
        if self.fill_question(thread, ask, &args)? {
            return Ok(());
        }
        let taken = self.change_asks(thread, |live| {
            let at = live.asks.iter().position(|a| a.card.id == ask)?;
            Some(live.asks.remove(at))
        })?;
        match taken.map(|t| t.to) {
            Some(To::Tool(give)) if give.send(args).is_ok() => Ok(()),
            _ => fail("The agent does not wait for this any more"),
        }
    }
}
