use std::sync::mpsc::{Receiver, Sender, channel};

use shed_client::proto::Question;
use shed_ui_core::{Action, Approval, Arg, Choice, Event, Outcome, Reply, Status};

use crate::hub::{Hub, Live, World};
use crate::{Error, fail};

pub const FILL: &str = "fill";
/// What an answer to a request reads that is not open any more.
pub const OVER: &str = "That request is over, so your answer went to nobody";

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

    /// Whether an answer with this id is for this card.
    pub fn is(&self, id: &str) -> bool {
        self.card.id == id
    }

    pub const fn asking(&self) -> u64 {
        self.card.asking
    }

    /// The agent's form that this card is about.
    pub const fn question(&self) -> Option<&Question> {
        match &self.to {
            To::Agent(question) => Some(question),
            To::Tool(_) => None,
        }
    }
}

impl Live {
    /// Whether this card offers what only a page of this computer can do.
    pub fn is_offer(&self, ask: &str) -> bool {
        self.asks.iter().any(|a| a.is(ask) && a.about.is_some())
    }

    /// What the thread waits for the person to answer.
    pub fn waiting(&self) -> Option<Approval> {
        let blocks = self.asks.iter().find(|a| a.blocks());
        let own = || blocks.or_else(|| self.asks.first()).map(|a| a.card.clone());
        self.record.approval.clone().or_else(own)
    }

    /// What its agent asks the person, for the row of the thread.
    pub fn question(&self) -> Option<String> {
        self.waiting().map(|card| card.heading().to_owned())
    }

    /// Every form without whose answer the agent cannot go on. What it asks to be allowed is not among them.
    pub fn forms(&self) -> impl Iterator<Item = &Approval> {
        self.asks.iter().filter(|a| a.blocks()).map(|a| &a.card)
    }

    /// Whether the agent cannot go on before the person answers.
    pub fn blocked(&self) -> bool {
        self.record.approval.is_some() || self.asks.iter().any(Ask::blocks)
    }
}

impl World {
    /// Refuse an answer to an asking that is over, also when the same was asked again since. An answer without a number passes.
    pub fn still_asks(&self, thread: &str, ask: &str, asking: Option<u64>) -> Result<(), Error> {
        if asking.is_none() {
            return Ok(());
        }
        let live = self.threads.get(thread).ok_or_else(|| Error(OVER.into()))?;
        let own = live.asks.iter().find(|a| a.is(ask)).map(Ask::asking);
        let permission = live.record.approval.as_ref().filter(|a| a.id == ask);
        if own.or_else(|| permission.map(|a| a.asking)) == asking {
            Ok(())
        } else {
            fail(OVER)
        }
    }

    /// Whether this is the card of a tool. No other card ever gets its id, and its form has names of its own.
    pub fn is_of_tool(&self, thread: &str, ask: &str) -> bool {
        let of_tool = |a: &Ask| a.is(ask) && a.question().is_none();
        self.threads.get(thread).is_some_and(|l| l.asks.iter().any(of_tool))
    }
}

impl Hub {
    pub fn change_asks<T>(&self, id: &str, change: impl FnOnce(&mut Live) -> T) -> Result<T, Error> {
        self.change_asks_when(id, &|_| Ok(()), change)
    }

    fn change_asks_when<T>(
        &self,
        id: &str,
        may: &dyn Fn(&World) -> Result<(), Error>,
        change: impl FnOnce(&mut Live) -> T,
    ) -> Result<T, Error> {
        let mut world = self.world();
        may(&world)?;
        let live = world.live(id)?;
        let before = live.waiting();
        let numbers = |live: &Live| (live.record.asking, live.record.questions.len());
        let saved = numbers(live);
        let forms: Vec<Approval> = live.forms().cloned().collect();
        let out = change(live);
        let now = live.waiting();
        if now == before {
            if saved != numbers(live) || !live.forms().eq(&forms) {
                world.note(id, |_| {})?;
            }
            return Ok(out);
        }
        let status = live.record.thread.status;
        let (blocked, asks) = (live.blocked(), live.question());
        let status = match (blocked, status) {
            (true, _) => Status::Approval,
            (false, Status::Approval) => live.record.after_answer(),
            _ => status,
        };
        world.edit(id, &|e| self.emit(e), |r| {
            (r.thread.status, r.thread.asks) = (status, asks);
            if blocked {
                r.thread.snoozed = None;
            } else {
                r.has_answer(crate::now());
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
        let mut ask = Ask {
            card: Approval {
                id: id.clone(),
                asking: 0,
                tool: title.to_owned(),
                detail: why.to_owned(),
                options: vec![
                    choice("decline", "Decline", "reject_once"),
                    choice(FILL, yes, "allow_once"),
                ],
                questions: None,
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
        self.change_asks(thread, |live| {
            ask.card.asking = live.record.next_asking();
            live.asks.push(ask);
        })?;
        Ok(take)
    }

    /// Answer a card of the service's own; none when the card is the agent's.
    pub fn answer_ask(
        &self,
        thread: &str,
        ask: &str,
        choice: &str,
        may: &dyn Fn(&World) -> Result<(), Error>,
    ) -> Result<Option<Reply>, Error> {
        let form = {
            let mut world = self.world();
            may(&world)?;
            let found = world.live(thread)?.asks.iter().find(|a| a.is(ask));
            found.map(|a| (a.form.clone(), a.card.tool.clone()))
        };
        let Some((form, title)) = form else { return Ok(None) };
        if choice != FILL && self.answer_question(thread, ask, choice, may)? {
            return Ok(Some(Reply::Done));
        }
        if choice == FILL && form.is_none() {
            return self.fill_when(thread, ask, Vec::new(), may).map(|()| Some(Reply::Done));
        }
        if choice == FILL {
            let outcome = Outcome {
                ask: form,
                text: Some(title),
                ..Outcome::default()
            };
            return Ok(Some(Reply::Outcome { outcome }));
        }
        let gone = self.change_asks_when(thread, may, |live| live.asks.extract_if(.., |a| a.is(ask)).count())?;
        if gone == 0 {
            return fail(OVER);
        }
        Ok(Some(Reply::Done))
    }

    pub fn fill_ask(&self, thread: &str, (ask, asking): (&str, Option<u64>), args: Vec<Arg>) -> Result<(), Error> {
        self.fill_when(thread, ask, args, &|world| world.still_asks(thread, ask, asking))
    }

    pub(crate) fn fill_when(
        &self,
        thread: &str,
        ask: &str,
        args: Vec<Arg>,
        may: &dyn Fn(&World) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if self.fill_question(thread, ask, &args, may)? {
            return Ok(());
        }
        let taken = self.change_asks_when(thread, may, |live| {
            let at = live.asks.iter().position(|a| a.is(ask))?;
            Some(live.asks.remove(at))
        })?;
        match taken.map(|t| t.to) {
            Some(To::Tool(give)) if give.send(args).is_ok() => Ok(()),
            _ => fail("The agent does not wait for this any more"),
        }
    }
}
