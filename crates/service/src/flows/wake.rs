use std::collections::BTreeMap;
use std::sync::Arc;

use jiff::{Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shed_ui_core::ThreadCall;
use shed_ui_forge::{number, text, time};

use super::book::{Reach, sound};
use super::{Brief, Flow, Kind, Mark, Script, State, held, misfit};
use crate::auth::{hash, new_id, new_token};
use crate::hooks::{Call, End, No, Sent};
use crate::hub::Hub;
use crate::schedule::When;
use crate::{Error, fail, now};

const SIGNALS: &str = "flow-signals";
const BUFFERED: u64 = 7 * 86_400;
const LATE: u64 = 10 * 60;
const LOOK: u64 = 60;
const NAMES: [&str; 5] = [
    "x-github-delivery",
    "webhook-id",
    "idempotency-key",
    "x-gitlab-event-uuid",
    "linear-delivery",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Signal {
    flow: String,
    channel: String,
    value: Value,
    at: u64,
}

impl Script {
    fn next(&self, now: u64) -> Result<Option<u64>, Error> {
        if let Some(every) = self.every {
            return Ok(Some(now + every.max(60)));
        }
        let Some(time) = &self.daily else { return Ok(None) };
        let when = When::On {
            time: time.clone(),
            days: (1..=7).collect(),
        };
        let at = Timestamp::from_second(i64::try_from(now).unwrap_or(0)).map_err(|e| Error(e.to_string()))?;
        let next = when.after(&at.to_zoned(TimeZone::system()))?;
        Ok(next.and_then(|n| u64::try_from(n.timestamp().as_second()).ok()))
    }
}

impl Hub {
    /// Start a workflow file with what it takes. The same key starts it once.
    pub fn start_flow(
        self: &Arc<Self>,
        name: &str,
        given: Value,
        key: Option<String>,
        parent: Option<String>,
    ) -> Result<String, Error> {
        let script = self.script(name)?;
        let same = |b: &Brief| b.name == name && b.key == key;
        if let Some(known) = self.flows().into_iter().find(|b| key.is_some() && same(b)) {
            return Ok(known.id);
        }
        if let Some(why) = script.takes.as_ref().and_then(|s| misfit(s, &given)) {
            return fail(format!("{name} takes something else: {why}"));
        }
        let flow = Flow {
            id: new_id()?,
            name: name.to_owned(),
            title: name.to_owned(),
            code: self.copied(&script)?,
            given,
            key,
            parent,
            started: now(),
            updated: now(),
            fresh: true,
            cleans: script.ends,
            ..Flow::default()
        };
        self.add_flow(&flow)?;
        self.admit();
        Ok(flow.id)
    }

    fn admit(self: &Arc<Self>) {
        let all = self.flows();
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for one in all.iter().filter(|b| b.state == State::Running) {
            *counts.entry(&one.name).or_default() += 1;
        }
        for one in all.iter().rev().filter(|b| b.state == State::Queued) {
            let limit = held(&self.runs.scripts).get(&one.name).and_then(|s| s.limit);
            let count = counts.entry(&one.name).or_default();
            if limit.is_some_and(|l| *count >= l.max(1)) {
                continue;
            }
            *count += 1;
            let start = |f: &mut Flow| {
                if f.state == State::Queued {
                    f.state = State::Running;
                }
                Ok(())
            };
            self.with_flow(&one.id, start).ok();
            self.wake(&one.id);
        }
    }

    pub(super) fn after_flow(self: &Arc<Self>, id: &str) {
        let Ok(flow) = self.flow(id) else { return };
        if flow.state.live() {
            return;
        }
        for thread in flow
            .marks
            .iter()
            .filter(|m| m.kind == Kind::Agent)
            .filter_map(|m| m.works.clone())
        {
            let open = self
                .world()
                .thread(&thread)
                .is_ok_and(|t| !t.settled && !t.status.busy());
            if open {
                self.call(ThreadCall::Settle { thread, settled: true }, "").ok();
            }
        }
        if let Some(parent) = &flow.parent {
            self.wake(parent);
        }
        self.admit();
    }

    pub(super) fn clean(self: &Arc<Self>, flow: &Flow) -> Result<(), Error> {
        self.with_flow(&flow.id, |f| {
            f.cleans = false;
            Ok(())
        })?;
        let end = json!({"id": flow.id, "outcome": flow.state, "reason": flow.why});
        let done = self.run_code(flow, "end", &end);
        self.with_flow(&flow.id, |f| {
            if let Err(e) = done {
                f.write(&format!("The cleanup failed: {}", e.0));
            }
            Ok(())
        })
    }

    /// Go on with a run that was paused, with the file as it is now.
    pub fn resume_flow(self: &Arc<Self>, id: &str) -> Result<(), Error> {
        let flow = self.flow(id)?;
        let code = self.copied(&self.script(&flow.name)?)?;
        if flow.state != State::Paused {
            return fail("That run is not paused");
        }
        let kept = self.still_works(&flow)?;
        self.with_flow(id, |f| {
            if f.state != State::Paused {
                return fail("That run is not paused");
            }
            for mark in &mut f.marks {
                if let Some(thread) = kept.get(&mark.name).filter(|_| !mark.done) {
                    (mark.works, mark.error, mark.at, mark.due) = (Some(thread.clone()), None, now(), None);
                    continue;
                }
                if mark.kind == Kind::Pool && !mark.left {
                    mark.done = false;
                }
                if !mark.done && mark.error.take().is_some() {
                    (mark.works, mark.value, mark.due, mark.at) = (None, Value::Null, None, now());
                    mark.round += 1;
                    mark.tries = if mark.kind == Kind::Invoke { mark.tries + 1 } else { 0 };
                }
            }
            (f.state, f.fresh, f.code) = (State::Queued, true, code);
            f.why.clear();
            Ok(())
        })?;
        self.admit();
        Ok(())
    }

    /// End a run for good, with its agents and the runs it waits for.
    pub fn cancel_flow(self: &Arc<Self>, id: &str, why: &str) -> Result<(), Error> {
        let flow = self.with_flow(id, |f| {
            if !f.state.live() {
                return fail("That run is over");
            }
            f.state = State::Cancelled;
            why.clone_into(&mut f.why);
            for mark in f.marks.iter_mut().filter(|m| m.kind == Kind::Agent && !m.done) {
                mark.stops = true;
            }
            Ok(f.clone())
        })?;
        if let Some(leash) = held(&self.runs.live).get(id) {
            leash.end();
        }
        self.stop_agents(&flow);
        let runs = flow.marks.iter().filter(|m| m.kind == Kind::Invoke && !m.done);
        for run in runs.filter_map(|m| m.works.as_ref()) {
            self.cancel_flow(run, why).ok();
        }
        self.wake(id);
        Ok(())
    }

    /// Answer a question of a run, or withdraw it with no answer.
    pub fn answer_flow(self: &Arc<Self>, id: &str, name: &str, answer: Option<(&str, &str)>) -> Result<(), Error> {
        self.with_flow(id, |f| {
            let running = f.state == State::Running;
            let ours = |m: &&mut Mark| running && m.kind == Kind::Ask && !m.done;
            let Some(mark) = f.mark(name).filter(ours) else {
                return fail("It is not asking that now");
            };
            let Some((choice, reason)) = answer else {
                mark.finish(Value::Null);
                f.fresh = true;
                return Ok(());
            };
            let offered = choices(mark);
            let picked = offered.iter().find(|c| c.value == choice);
            if !offered.is_empty() && picked.is_none() {
                return fail("That is none of its choices");
            }
            if reason.is_empty() && picked.is_some_and(|c| c.reason) {
                return fail("Say why");
            }
            mark.finish(json!({"choice": choice, "reason": reason, "at": now()}));
            f.fresh = true;
            Ok(())
        })?;
        self.wake(id);
        Ok(())
    }

    /// Say something to the runs of a workflow, or keep it until one listens.
    pub fn signal(self: &Arc<Self>, flow: &str, channel: &str, value: &Value) -> Result<(), Error> {
        if !sound(flow) || channel.is_empty() {
            return fail("Name the workflow and the channel");
        }
        self.with_signals(|all| {
            all.push(Signal {
                flow: flow.to_owned(),
                channel: channel.to_owned(),
                value: value.clone(),
                at: now(),
            });
        })?;
        for one in self
            .flows()
            .iter()
            .filter(|b| b.name == flow && b.state == State::Running)
        {
            self.wake(&one.id);
        }
        Ok(())
    }

    fn with_signals<T>(&self, change: impl FnOnce(&mut Vec<Signal>) -> T) -> Result<T, Error> {
        let world = self.world();
        let mut all: Vec<Signal> = world.db.get(SIGNALS)?.unwrap_or_default();
        all.retain(|s| s.at + BUFFERED > now());
        let out = change(&mut all);
        world.db.set(SIGNALS, &all)?;
        Ok(out)
    }

    pub(super) fn take_signal(&self, flow: &str, channel: &str) -> Result<Option<Value>, Error> {
        self.with_signals(|all| {
            let at = all.iter().position(|s| s.flow == flow && s.channel == channel)?;
            Some(all.remove(at).value)
        })
    }

    /// Start what is due and look after every run. Called every few seconds.
    pub fn mind_flows(self: &Arc<Self>, now: u64) {
        if !self.flows_on() {
            return;
        }
        let scripts = self.scripts();
        for script in scripts.iter().filter(|s| s.error.is_none()) {
            self.start_due(script, now).ok();
        }
        self.look_for_new(&scripts, now);
        self.admit();
        self.move_flows();
        let used = self.flows().into_iter().filter(|b| b.state.live() || b.cleans);
        let used: Vec<String> = used.filter_map(|b| Some(self.flow(&b.id).ok()?.code)).collect();
        self.drop_copies(&used);
    }

    /// Look at every run that goes on.
    pub fn move_flows(self: &Arc<Self>) {
        if !self.flows_on() {
            return;
        }
        for one in self.flows() {
            if one.state == State::Running || ((one.cleans || one.stops) && !one.state.live()) {
                self.wake(&one.id);
            }
        }
    }

    fn start_due(self: &Arc<Self>, script: &Script, now: u64) -> Result<(), Error> {
        let key = format!("flow-next/{}", script.name);
        let wish = format!("{:?} {:?}", script.every, script.daily);
        let next = script.next(now)?;
        let kept: Option<(String, u64)> = self.world().db.get(&key)?;
        let due = kept.filter(|(known, _)| *known == wish).map(|(_, at)| at);
        let Some(next) = next else {
            return Ok(());
        };
        if due.is_some_and(|at| at > now) {
            return Ok(());
        }
        self.world().db.set(&key, &(wish, next))?;
        let Some(at) = due.filter(|at| script.every.is_some() || now < at + LATE) else {
            return Ok(());
        };
        let given = json!({"at": at});
        self.start_flow(&script.name, given, Some(format!("time {at}")), None)
            .map(drop)
    }

    fn look_for_new(self: &Arc<Self>, scripts: &[Script], now: u64) {
        let wants = |s: &&Script| s.error.is_none() && (s.issues.is_some() || s.pulls.is_some());
        let wants: Vec<Script> = scripts.iter().filter(wants).cloned().collect();
        let mut looked: BTreeMap<String, u64> = self.world().db.get("flow-looked").ok().flatten().unwrap_or_default();
        if wants.is_empty() || looked.get("at").is_some_and(|at| at + LOOK > now) {
            return;
        }
        looked.insert("at".into(), now);
        self.world().db.set("flow-looked", &looked).ok();
        let hub = Arc::clone(self);
        std::thread::spawn(move || {
            for kind in ["issue", "pull"] {
                let of = |s: &Script| {
                    if kind == "issue" {
                        s.issues.clone()
                    } else {
                        s.pulls.clone()
                    }
                };
                let named: Vec<(Script, Option<Reach>)> = wants.iter().map(|s| (s.clone(), of(s))).collect();
                if named.iter().any(|(_, r)| r.is_some()) {
                    hub.start_for_new(kind, &named, &mut looked).ok();
                }
            }
            hub.world().db.set("flow-looked", &looked).ok();
        });
    }

    fn start_for_new(
        self: &Arc<Self>,
        kind: &str,
        wants: &[(Script, Option<Reach>)],
        looked: &mut BTreeMap<String, u64>,
    ) -> Result<(), Error> {
        for project in self.places() {
            let wants = wants.iter().filter(|(_, r)| Reach::holds(r.as_ref(), &project.name));
            let wants: Vec<&Script> = wants.map(|(s, _)| s).collect();
            if wants.is_empty() {
                continue;
            }
            let Some(forge) = self.forge_of(std::path::Path::new(&project.path)) else {
                continue;
            };
            let found = if kind == "issue" {
                forge.issues("open")
            } else {
                forge.pulls("open")
            };
            let Ok(found) = found else { continue };
            let key = format!("{kind}/{}", project.id);
            let last = looked.get(&key).copied();
            let newest = found.iter().map(|v| number(v, "/number")).max().unwrap_or(0);
            looked.insert(key, newest.max(last.unwrap_or(0)));
            for new in found.iter().filter(|v| last.is_some_and(|l| number(v, "/number") > l)) {
                let given = json!({
                    "kind": kind, "project": project.name, "number": number(new, "/number"),
                    "title": text(new, "/title"), "link": text(new, "/url"), "author": text(new, "/author/login"),
                    "opened": time(new, "/createdAt"),
                });
                for script in &wants {
                    let key = format!("{kind} {} {}", project.id, number(new, "/number"));
                    self.start_flow(&script.name, given.clone(), Some(key), None)?;
                }
            }
        }
        Ok(())
    }

    /// The secret end of the address that starts a workflow.
    pub fn flow_key(&self, name: &str) -> Result<String, Error> {
        let world = self.world();
        let mut all: BTreeMap<String, String> = world.db.get("flow-keys")?.unwrap_or_default();
        if let Some(known) = all.get(name) {
            return Ok(known.clone());
        }
        let new = new_token()?;
        all.insert(name.to_owned(), new.clone());
        world.db.set("flow-keys", &all)?;
        Ok(new)
    }

    pub fn drop_flow_key(&self, name: &str) -> Result<(), Error> {
        let world = self.world();
        let mut all: BTreeMap<String, String> = world.db.get("flow-keys")?.unwrap_or_default();
        all.remove(name);
        world.db.set("flow-keys", &all)
    }

    /// Start a workflow because another program called its address.
    pub fn flow_called(self: &Arc<Self>, key: &str, call: &Call) -> Result<End, No> {
        let all: BTreeMap<String, String> = self.world().db.get("flow-keys")?.unwrap_or_default();
        let found = all
            .iter()
            .find(|(_, known)| hash(known) == hash(key))
            .map(|(name, _)| name);
        let script = found.and_then(|name| self.script(name).ok());
        let script = script.filter(|s| s.hook == Some(true)).ok_or(No::Unknown)?;
        let log = format!("flow/{}", script.name);
        let named = NAMES.iter().find_map(|n| call.headers.get(*n)).cloned();
        let came = call.held.unwrap_or_else(now);
        let (often, repeated) = self.with_hook_log(&log, |log| {
            (log.often(came), log.repeated(named.unwrap_or_default(), now()))
        })?;
        if often {
            return Err(No::Often);
        }
        if repeated {
            return Ok(End::Repeated);
        }
        let given = Sent::new(call).whole();
        let started = self.start_flow(&script.name, given, None, None);
        Ok(if started.is_ok() { End::Started } else { End::Failed })
    }
}

/// One answer a question offers.
pub struct Choice {
    pub value: String,
    pub about: String,
    /// Whether it needs a reason.
    pub reason: bool,
}

/// The answers a question offers; none when any text will do.
pub fn choices(mark: &Mark) -> Vec<Choice> {
    let all = mark
        .wants
        .get("choices")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    all.map(|c| Choice {
        value: c.as_str().map_or_else(|| text(c, "/value"), str::to_owned),
        about: text(c, "/description"),
        reason: c.get("requireReason") == Some(&Value::Bool(true)),
    })
    .collect()
}
