use std::cell::Cell;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use shed_client::Calls as _;
use shed_client::proto::{AcpSession, Input, Policy, Reported, SendParams, frame};
use shed_ui_core::{Body, Kept};

use super::launch::Begun;
use super::never_went;
use super::open::OPEN;
use crate::db::{Held, Record, Right, is_calm};
use crate::fold::steer_name;
use crate::hub::{Hub, World};
use crate::uploads::Unsent;
use crate::{Error, fail};

const SHUT: &str =
    "Its sender has to ask first and the agent may act without asking, so the message waits for the person";
const STAYS: &str = "A message waits here for you and does not go by itself. An agent or a link sent it that has to ask \
                     first, and twice in a row the agent of this thread did not say that it asks. \u{201c}Send now\u{201d} \
                     lets the message go as yours";
const TAKEN: &str = "The access of the agent is being changed, so the message waits a moment";
const ANEW: &str = "Something else was chosen for the agent just now";
const LOUD: &str = "This agent cannot be kept to reading, so it got no question";
const SHORTLY: Duration = Duration::from_secs(3);
const LOOK: Duration = Duration::from_millis(20);
const ANSWER: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
pub(super) struct Way<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub item: u64,
}

pub(super) fn stays_here(why: &Error) -> bool {
    [OPEN, SHUT, TAKEN].contains(&why.0.as_str())
}

pub(super) fn too_late<T>() -> Result<T, Error> {
    fail(ANEW)
}

pub(super) fn stays_out(why: &Error) -> bool {
    stays_here(why) || why.0 == ANEW
}

pub(super) fn soon(setting: &Mutex<()>) -> Result<MutexGuard<'_, ()>, Error> {
    let until = Instant::now() + SHORTLY;
    loop {
        match setting.try_lock() {
            Ok(one) => return Ok(one),
            Err(TryLockError::Poisoned(one)) => return Ok(one.into_inner()),
            Err(TryLockError::WouldBlock) if Instant::now() > until => return fail(TAKEN),
            Err(TryLockError::WouldBlock) => std::thread::sleep(LOOK),
        }
    }
}

fn lost(e: shed_client::Error) -> Unsent {
    if never_went(&e) {
        Unsent::from(e)
    } else {
        Unsent::Unsure(e.into())
    }
}

fn in_calm_mode(session: &AcpSession) -> bool {
    session.mode.as_deref().is_some_and(is_calm)
}

fn carried(name: &str, prompt: &Held) -> SendParams {
    SendParams {
        name: name.to_owned(),
        text: frame(&Input::Prompt(prompt.text.clone())),
        ..SendParams::default()
    }
}

fn still_begins(world: &mut World, (id, turn): (&str, u64), prompt: &Held, tried: &[Kept]) -> Result<(), Error> {
    let live = world.live(id)?;
    let kept = live.record.kept_settings();
    let stops = live.turn != turn || !live.record.asked.is_empty();
    if stops || !kept.is_empty() && kept != tried {
        return fail(ANEW);
    }
    if !live.lets_in(prompt) {
        return fail(OPEN);
    }
    world.may_hear(id, prompt)
}

impl Record {
    fn finds_out(&mut self, session: Option<&AcpSession>) {
        let asks = |s: &&AcpSession| matches!(s.policy, Some(Policy::Ask | Policy::Deny));
        match session.filter(asks) {
            Some(session) => self.told.found = Some(session.mode.clone().unwrap_or_default()),
            None => self.may_full = true,
        }
    }

    fn lowers(&mut self, item: u64, stays: bool) {
        let out = self.out.iter_mut().filter(|o| o.item == item).map(|o| &mut o.prompt);
        let joining = self.joining.iter_mut().filter(|j| j.item == item);
        out.chain(joining.map(|j| &mut j.prompt))
            .for_each(|p| (p.right, p.barred) = (Right::Asks, stays));
    }
}

impl World {
    fn right_of(&self, prompt: &Held) -> Right {
        let agents = prompt.senders().filter_map(Held::agent_in);
        let asks = |id: &str| self.threads.get(id).is_none_or(|l| l.record.sends_as() == Right::Asks);
        let mut agents = agents.filter(|_| prompt.right == Right::Full);
        if agents.any(asks) { Right::Asks } else { prompt.right }
    }
}

impl Hub {
    fn passes(
        &self,
        way: Way<'_>,
        still: &dyn Fn(&mut World) -> Result<(), Error>,
        send: impl FnOnce() -> Result<(), Unsent>,
    ) -> Result<(), Unsent> {
        let (id, item) = (way.id, way.item);
        let setting = Arc::clone(&self.world().live(id)?.setting);
        let _one = soon(&setting)?;
        let (asks, full, unsure) = {
            let mut world = self.world();
            still(&mut world)?;
            let record = &world.live(id)?.record;
            let (full, unsure) = (record.goes_full(), record.unsure());
            let prompt = record.on_its_way(item).cloned();
            (prompt.is_none_or(|p| world.right_of(&p) == Right::Asks), full, unsure)
        };
        if asks {
            let session = if unsure { None } else { self.session_of(way.name) };
            let calm = session
                .as_ref()
                .is_some_and(|s| matches!(s.policy, Some(Policy::Ask | Policy::Deny)) && in_calm_mode(s));
            if !calm {
                let mut world = self.world();
                let live = world.live(id)?;
                let begins = live.record.out.as_ref().is_some_and(|o| o.item == item);
                let again = begins && !full && live.puzzled.replace(item).is_some();
                world.keep(id, |r| {
                    r.lowers(item, again);
                    if !full {
                        r.finds_out(session.as_ref());
                    }
                })?;
                if again {
                    let text = STAYS.to_owned();
                    world.say(id, &|e| self.emit(e), Body::Note { text }).ok();
                }
                return Err(Error(SHUT.into()).into());
            }
        }
        let mut world = self.world();
        world.live(id)?.puzzled = None;
        world.keep(id, |r| {
            if asks {
                r.lowers(item, false);
                r.guest = true;
            }
            r.vm.used |= r.thread.cloud.is_some();
        })?;
        drop(world);
        send()
    }

    fn session_of(&self, name: &str) -> Option<AcpSession> {
        self.shed().timeout(Some(ANSWER)).get(name).ok()?.session
    }

    pub(super) fn hand_over(&self, way: Way<'_>, begun: &Begun, (prompt, whole): (&Held, &Held)) -> Result<(), Unsent> {
        let (id, name) = (way.id, way.name);
        let turn = begun.turn;
        let mut tried = self.world().live(id)?.record.kept_settings();
        self.takes_first(id, Some(name))?;
        let attachments = self.attach(name, whole)?;
        let (shed, files) = (self.shed(), !attachments.is_empty());
        let stands = |state: &str| Reported {
            state: state.into(),
            ..Reported::default()
        };
        if files {
            shed.state(name, &stands("working"))?;
        }
        let went = Cell::new(false);
        let goes = || {
            if let Some(who) = &begun.outsider {
                who.may_start(&self.world())?;
            }
            went.set(true);
            if !files {
                return shed.prompt(name, &whole.text).map_err(lost);
            }
            let all = SendParams {
                attachments: attachments.clone(),
                ..carried(name, whole)
            };
            shed.send(&all).map_err(lost)
        };
        let done = loop {
            let done = self
                .may_begin(id, turn)
                .map_err(Unsent::from)
                .and_then(|()| self.passes(way, &|world| still_begins(world, (id, turn), prompt, &tried), goes));
            if !matches!(&done, Err(Unsent::Else(e)) if e.0 == ANEW) {
                break done;
            }
            tried = self.world().live(id)?.record.kept_settings();
            if let Err(no) = self.takes_first(id, Some(name)) {
                break Err(no.into());
            }
        };
        if files && !went.get() {
            shed.state(name, &stands("done")).ok();
        }
        done
    }

    pub(super) fn steer(
        &self,
        way: Way<'_>,
        prompt: &Held,
        attachments: Vec<String>,
        still: &dyn Fn(&mut World) -> Result<(), Error>,
    ) -> Result<(), Unsent> {
        let whole = SendParams {
            attachments,
            steer: true,
            id: Some(steer_name(way.item)),
            ..carried(way.name, prompt)
        };
        self.passes(way, still, || self.shed().send(&whole).map_err(lost))
    }

    pub(super) fn ask_once(&self, name: &str, question: &str) -> Result<(), Unsent> {
        let session = self.session_of(name);
        if !session.is_some_and(|s| s.policy == Some(Policy::Deny) && in_calm_mode(&s)) {
            return Err(Error(LOUD.into()).into());
        }
        self.shed().prompt(name, question).map_err(lost)
    }
}
