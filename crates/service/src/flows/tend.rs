use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_core::{Access, Body, Project, Reply, Status, Thread};
use shed_ui_forge::{many, number_in, text};

use super::{Flow, Kind, Mark, State, misfit, place};
use crate::db::{Held, Record, Span};
use crate::hub::{Hub, Seat, World};
use crate::own::{OWN, flag, pick};
use crate::{Error, fail, now};

const TOOL: &str = "workflow_result";
const ASKS: usize = 3;
const AGAIN: &str = " again ";
const OVER: &str = "This step is not wanted any more";
const A_MINUTE: u64 = 60;

fn seconds(mark: &Mark, key: &str) -> Option<u64> {
    mark.wants.get(key).and_then(Value::as_u64)
}

fn brief(mark: &Mark) -> String {
    let brief = mark.wish("brief");
    match mark.wants.get("returns") {
        None => brief.to_owned(),
        Some(schema) => format!(
            "{brief}\n\nWhen you are done, call the tool {TOOL} of {OWN} with `result` as this JSON schema \
             describes it:\n{schema}"
        ),
    }
}

fn says(body: &Body, brief: &str) -> bool {
    matches!(body, Body::User { text, .. } if text == brief)
}

fn order(flow: &Flow, mark: &Mark) -> String {
    format!("{}/{}/{}", flow.id, mark.name, mark.round)
}

fn asked(flow: &Flow, mark: &Mark, name: Option<&String>) -> bool {
    let rest = name.and_then(|name| name.strip_prefix(&order(flow, mark)));
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(AGAIN))
}

fn wanted(world: &World, flow: &Flow, mark: &Mark) -> Result<(), Error> {
    let kept: Option<Flow> = world.db.get(&place(&flow.id))?;
    let same = |m: &Mark| m.name == mark.name && m.round == mark.round && !m.done;
    if kept.is_some_and(|f| f.state == State::Running && f.marks.iter().any(same)) {
        return Ok(());
    }
    fail(OVER)
}

impl Hub {
    fn manned(&self, flow: &Flow, mark: &Mark) -> Result<Mark, Error> {
        let mut mark = mark.clone();
        if mark.kind == Kind::Agent
            && mark.works.is_none()
            && let Some(thread) = self.taker(&order(flow, &mark))
        {
            mark.works = Some(thread.id.clone());
            self.change_mark(&flow.id, &mark.name, |m| m.works = Some(thread.id))?;
        }
        Ok(mark)
    }

    pub(super) fn still_works(self: &Arc<Self>, flow: &Flow) -> Result<BTreeMap<String, String>, Error> {
        let mut kept = BTreeMap::new();
        let broke = |m: &&Mark| m.kind == Kind::Agent && !m.done && m.error.is_some();
        for mark in flow.marks.iter().filter(broke) {
            match self.taker(&order(flow, mark)).filter(|_| mark.works.is_none()) {
                Some(thread) => drop(kept.insert(mark.name.clone(), thread.id)),
                None => self.let_go(flow, mark)?,
            }
        }
        Ok(kept)
    }

    pub(super) fn stop_agents(self: &Arc<Self>, flow: &Flow) {
        for mark in flow.marks.iter().filter(|m| m.stops) {
            let gone = self.manned(flow, mark).and_then(|m| self.let_go(flow, &m));
            if gone.is_ok() {
                self.change_mark(&flow.id, &mark.name, |m| m.stops = false).ok();
            }
        }
    }

    fn let_go(self: &Arc<Self>, flow: &Flow, mark: &Mark) -> Result<(), Error> {
        let Some(id) = &mark.works else { return Ok(()) };
        let mut world = self.world();
        let Ok(record) = world.live(id).map(|l| l.record.clone()) else {
            return Ok(());
        };
        let ours = |h: &Held| asked(flow, mark, h.once.as_ref());
        if record.held.iter().any(ours) {
            world.keep(id, |r| r.held.retain(|h| !ours(h)))?;
            self.emit(world.live(id)?.waits(id));
            return Ok(());
        }
        drop(world);
        let works = |r: &Record| {
            let runs = r.thread.status.busy() || r.unstopped;
            runs && (r.took.is_empty() || asked(flow, mark, r.on.as_ref()))
        };
        self.stop_when(id, &works)
    }

    fn finish_mark(&self, flow: &str, name: &str, value: Value) -> Result<(), Error> {
        self.with_flow(flow, |f| {
            if let Some(mark) = f.mark(name).filter(|m| !m.done) {
                mark.finish(value);
                f.fresh = true;
            }
            Ok(())
        })
    }

    fn change_mark(&self, flow: &str, name: &str, change: impl FnOnce(&mut Mark)) -> Result<(), Error> {
        self.with_flow(flow, |f| {
            if let Some(mark) = f.mark(name) {
                change(mark);
            }
            Ok(())
        })
    }

    pub(super) fn tend(self: &Arc<Self>, flow: &Flow, mark: &Mark) -> Result<(), Error> {
        let limit = seconds(mark, if mark.kind == Kind::Sleep { "seconds" } else { "timeout" });
        if let (None, Some(limit), false) = (mark.due, limit, mark.kind == Kind::Step) {
            self.change_mark(&flow.id, &mark.name, |m| m.due = Some(m.at + limit))?;
        }
        let due = mark.due.or(limit.map(|l| mark.at + l)).is_some_and(|at| at <= now());
        match mark.kind {
            Kind::Step if due => self.with_flow(&flow.id, |f| {
                if let Some(mark) = f.mark(&mark.name) {
                    mark.due = None;
                }
                f.fresh = true;
                Ok(())
            }),
            Kind::Agent => {
                let mark = &self.manned(flow, mark)?;
                if due {
                    self.let_go(flow, mark)?;
                    return fail(format!("{} took longer than it may", mark.name));
                }
                self.tend_agent(flow, mark)
            }
            Kind::Sleep | Kind::Ask | Kind::Wait | Kind::Pull if due => {
                self.finish_mark(&flow.id, &mark.name, Value::Null)
            }
            Kind::Step | Kind::Sleep | Kind::Ask => Ok(()),
            Kind::Wait => match self.take_signal(&flow.name, mark.wish("channel"))? {
                Some(value) => self.finish_mark(&flow.id, &mark.name, value),
                None => Ok(()),
            },
            Kind::Invoke => self.tend_invoked(flow, mark),
            Kind::Pull => self.tend_pull(flow, mark),
            Kind::Pool => self.enter_pool(flow, mark),
        }
    }

    fn tend_invoked(self: &Arc<Self>, flow: &Flow, mark: &Mark) -> Result<(), Error> {
        let Some(run) = &mark.works else {
            let given = mark.wants.get("given").cloned().unwrap_or_default();
            let key = format!("{}/{}/{}", flow.id, mark.name, mark.tries);
            let run = self.start_flow(mark.wish("flow"), given, Some(key), Some(flow.id.clone()))?;
            return self.change_mark(&flow.id, &mark.name, |m| m.works = Some(run));
        };
        let child = self.flow(run)?;
        match child.state {
            State::Done => self.finish_mark(&flow.id, &mark.name, child.result),
            State::Stopped => self.finish_mark(&flow.id, &mark.name, Value::Null),
            State::Cancelled => fail(format!("{} was cancelled", mark.name)),
            State::Queued | State::Running | State::Paused => Ok(()),
        }
    }

    fn enter_pool(&self, flow: &Flow, mark: &Mark) -> Result<(), Error> {
        let pool = mark.wish("pool");
        let limit = mark.wants.get("limit").and_then(Value::as_u64).unwrap_or(1).max(1);
        let running = self.flows().into_iter().filter(|b| b.state == State::Running);
        let flows: Vec<Flow> = running.filter_map(|b| self.flow(&b.id).ok()).collect();
        let mut held = 0;
        let mut first: Option<(u64, String)> = None;
        for one in &flows {
            let ours = |m: &&Mark| m.kind == Kind::Pool && !m.left && m.wish("pool") == pool;
            for other in one.marks.iter().filter(ours) {
                if other.done {
                    held += 1;
                } else {
                    let place = (other.at, format!("{}{}", one.id, other.name));
                    first = Some(first.map_or(place.clone(), |f| f.min(place)));
                }
            }
        }
        let me = (mark.at, format!("{}{}", flow.id, mark.name));
        if held < limit && first.is_none_or(|f| f == me) {
            self.finish_mark(&flow.id, &mark.name, Value::Null)?;
        }
        Ok(())
    }

    fn tend_pull(&self, flow: &Flow, mark: &Mark) -> Result<(), Error> {
        let looked = mark.value.get("looked").and_then(Value::as_u64).unwrap_or(0);
        if looked + A_MINUTE > now() {
            return Ok(());
        }
        let looked = json!({"looked": now()});
        self.change_mark(&flow.id, &mark.name, |m| m.value = looked)?;
        let link = mark.wish("link");
        let project = self.flow_project(mark.wish("project"))?;
        let number = number_in(link).ok_or_else(|| Error(format!("{link} is no pull request")))?;
        let Ok(pull) = self.forge_at(Path::new(&project.path))?.pull(number) else {
            return Ok(());
        };
        let state = text(&pull, "/state").to_lowercase();
        let checks = many(&pull, "/statusCheckRollup");
        let ends = |c: &Value| [text(c, "/conclusion"), text(c, "/state")].concat();
        let ended = !checks.is_empty()
            && checks
                .iter()
                .all(|c| !matches!(ends(c).as_str(), "" | "PENDING" | "EXPECTED"));
        let good = |c: &Value| matches!(ends(c).as_str(), "SUCCESS" | "NEUTRAL" | "SKIPPED");
        let over = matches!(state.as_str(), "merged" | "closed");
        if over || (mark.wish("until") == "checks" && ended) {
            let told = json!({"state": state, "passed": ended && checks.iter().all(good), "link": link});
            self.finish_mark(&flow.id, &mark.name, told)?;
        }
        Ok(())
    }

    pub(super) fn flow_project(&self, wanted: &str) -> Result<Project, Error> {
        let world = self.world();
        let same = |p: &&Project| p.id == wanted || p.name.eq_ignore_ascii_case(wanted) || p.path == wanted;
        let found = world.projects.iter().find(same).cloned();
        found.ok_or_else(|| Error(format!("There is no project called “{wanted}”")))
    }

    fn start_agent(self: &Arc<Self>, flow: &Flow, mark: &Mark) -> Result<String, Error> {
        let name = order(flow, mark);
        let known = mark.wish("thread");
        if !known.is_empty() {
            let prompt = Held {
                text: brief(mark),
                once: Some(name),
                alone: true,
                ..Held::default()
            };
            self.accept_when(known, prompt, |world| wanted(world, flow, mark))?;
            return Ok(known.to_owned());
        }
        let project = Some(mark.wish("project")).filter(|p| !p.is_empty());
        let project = project.map(|p| self.flow_project(p)).transpose()?;
        let mut start = self.starting(project.as_ref())?;
        let (agent, model) = (mark.wish("agent"), mark.wish("model"));
        if !agent.is_empty() || !model.is_empty() {
            let world = self.world();
            let (agent, model) = pick(&world.agents, &start.agent, agent, model)?;
            if agent.id != start.agent || model.is_some() {
                (start.effort, start.model) = (None, model);
            }
            start.agent.clone_from(&agent.id);
        }
        start.text = brief(mark);
        let full = mark.wish("access") == "full";
        start.access = if full { Access::Full } else { Access::Ask };
        start.worktree = flag(&mark.wants, "worktree").unwrap_or(start.worktree) && project.is_some();
        start.base = Some(mark.wish("base").to_owned()).filter(|b| !b.is_empty() && start.worktree);
        let title = mark.wish("title");
        let title = if title.is_empty() { &mark.name } else { title };
        let named = |r: &mut Record| {
            title.clone_into(&mut r.thread.title);
            r.took.push(name);
        };
        match self.launch_when(start, Seat::New, true, named, |world| wanted(world, flow, mark))? {
            Reply::Thread { thread } => Ok(thread.id),
            _ => fail("The thread did not start"),
        }
    }

    pub(crate) fn said_in(&self, thread: &str, turn: &Span) -> Result<String, Error> {
        let mut world = self.world();
        let all = world.fold(thread)?.items.iter().rev();
        let mut items = all.filter(|i| (turn.from..=turn.to).contains(&i.id));
        let said = items.find_map(|i| match &i.body {
            Body::Assistant { text } => Some(text.clone()),
            _ => None,
        });
        Ok(said.unwrap_or_default())
    }

    fn traced(&self, thread: &str, mark: &Mark) -> Result<Option<Span>, Error> {
        let (mut world, brief) = (self.world(), brief(mark));
        let items = &world.fold(thread)?.items;
        let Some(at) = items.iter().rposition(|i| says(&i.body, &brief)) else {
            return Ok(None);
        };
        let of = items.get(at..).unwrap_or_default();
        let end = of.iter().find(|i| matches!(i.body, Body::TurnEnd { .. }));
        let alone = !of.iter().skip(1).any(|i| matches!(i.body, Body::User { .. }));
        let end = end.or_else(|| of.last().filter(|_| alone));
        Ok(of.first().zip(end).map(|(from, to)| Span {
            from: from.id,
            to: to.id,
            ..Span::default()
        }))
    }

    fn on_brief(&self, thread: &str, mark: &Mark) -> Result<bool, Error> {
        let (mut world, brief) = (self.world(), brief(mark));
        let mut items = world.fold(thread)?.items.iter().rev();
        let last = items.find(|i| matches!(i.body, Body::User { .. }));
        Ok(last.is_some_and(|i| says(&i.body, &brief)))
    }

    fn tend_agent(self: &Arc<Self>, flow: &Flow, mark: &Mark) -> Result<(), Error> {
        let Some(id) = &mark.works else {
            let id = match self.start_agent(flow, mark) {
                Err(e) if e.0 == OVER => return Ok(()),
                started => started?,
            };
            return self.change_mark(&flow.id, &mark.name, |m| m.works = Some(id));
        };
        let record = self.world().live(id)?.record.clone();
        let thread = &record.thread;
        let ours = |name: &String| asked(flow, mark, Some(name));
        let on = record.on.as_ref().is_some_and(ours);
        if record.held.iter().any(|h| h.once.as_ref().is_some_and(ours)) {
            return Ok(());
        }
        if record.back.iter().any(ours) {
            return fail(format!(
                "{}: its message was taken back before the agent had it",
                mark.name
            ));
        }
        let turn = record.spans.iter().rfind(|s| ours(&s.name));
        if (on || turn.is_none()) && (thread.status.busy() || thread.limit.is_some()) {
            return Ok(());
        }
        let failed = || thread.error.clone().unwrap_or_else(|| "its agent failed".into());
        let why = match turn {
            Some(turn) => turn.why.clone(),
            None => (thread.status == Status::Failed).then(failed),
        };
        if let Some(why) = why {
            return fail(format!("{}: {why}", mark.name));
        }
        let given = mark.value.get("given").cloned();
        if given.is_none() && mark.wants.get("returns").is_some() {
            return self.remind(flow, mark, thread);
        }
        let turn = turn
            .cloned()
            .map_or_else(|| self.traced(id, mark), |turn| Ok(Some(turn)))?;
        let Some(turn) = turn else {
            return fail(format!(
                "{}: nobody knows what its agent answered. Look at its thread",
                mark.name
            ));
        };
        let told = json!({"thread": id, "text": self.said_in(id, &turn)?, "value": given});
        self.finish_mark(&flow.id, &mark.name, told)
    }

    fn remind(self: &Arc<Self>, flow: &Flow, mark: &Mark, thread: &Thread) -> Result<(), Error> {
        let quiet = seconds(mark, "quiet").unwrap_or(0);
        if thread.updated + quiet > now() {
            return Ok(());
        }
        if mark.tries >= ASKS {
            return fail(format!("{}: its agent gave no result", mark.name));
        }
        self.change_mark(&flow.id, &mark.name, |m| m.tries += 1)?;
        let prompt = Held {
            text: format!("The workflow still waits for your result. Call the tool {TOOL} of {OWN} with it."),
            once: Some(format!("{}{AGAIN}{}", order(flow, mark), mark.tries)),
            alone: true,
            ..Held::default()
        };
        match self.accept_when(&thread.id, prompt, |world| wanted(world, flow, mark)) {
            Err(e) if e.0 == OVER => Ok(()),
            sent => sent,
        }
    }

    /// Take the result that the agent of `thread` has for a workflow.
    pub fn take_result(self: &Arc<Self>, thread: &str, result: &Value) -> Result<(), Error> {
        let running = self.flows().into_iter().filter(|b| b.state == State::Running);
        let flows: Vec<Flow> = running.filter_map(|b| self.flow(&b.id).ok()).collect();
        let record = self.world().live(thread)?.record.clone();
        let all = || flows.iter().flat_map(|f| f.marks.iter().map(move |m| (f, m)));
        let asks = |(f, m): &(&Flow, &Mark)| asked(f, m, record.on.as_ref());
        let open = |(f, m): &(&Flow, &Mark)| {
            let waits = record.held.iter().any(|h| asked(f, m, h.once.as_ref()));
            m.kind == Kind::Agent && !m.done && m.works.as_deref() == Some(thread) && !waits
        };
        let own = |(_, m): &(&Flow, &Mark)| m.wish("thread").is_empty();
        let found = if all().any(|one| asks(&one)) {
            all().find(|one| open(one) && asks(one))
        } else {
            let old = |(_, m): &(&Flow, &Mark)| record.took.is_empty() && self.on_brief(thread, m).unwrap_or(false);
            all().find(|one| open(one) && own(one) && old(one))
        };
        if let Some((flow, mark)) = found {
            if let Some(why) = mark.wants.get("returns").and_then(|s| misfit(s, result)) {
                return fail(format!("That does not fit: {why}"));
            }
            return self.change_mark(&flow.id, &mark.name, |m| m.value = json!({"given": result}));
        }
        fail("No workflow waits for a result of this thread")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;

    #[test]
    fn a_run_that_was_cancelled_meanwhile_starts_no_agent() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let config = Config {
            home: at("home"),
            data: at("data"),
            shed: at("shed"),
            gh: at("gh"),
            op: at("op"),
            ssh: at("ssh"),
            browser: None,
            bench: None,
            port: None,
            relay: None,
        };
        let hub = Hub::open(config).unwrap();
        hub.world().agents = vec![shed_ui_core::Agent {
            id: "claude-acp".into(),
            installed: true,
            ..shed_ui_core::Agent::default()
        }];
        let mark = Mark::new("look".into(), Kind::Agent, json!({"brief": "Look around"}));
        let flow = Flow {
            id: "f".into(),
            state: State::Running,
            marks: vec![mark.clone()],
            ..Flow::default()
        };
        let over = Flow {
            state: State::Cancelled,
            ..flow.clone()
        };
        hub.add_flow(&over).unwrap();
        hub.tend_agent(&flow, &mark).unwrap();
        assert!(hub.world().threads.is_empty());
        hub.with_flow("f", |f| {
            f.state = State::Running;
            Ok(())
        })
        .unwrap();
        hub.tend_agent(&flow, &mark).unwrap();
        assert_eq!(hub.world().threads.len(), 1);
    }
}
