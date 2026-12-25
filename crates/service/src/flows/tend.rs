use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_core::{Access, Body, Project, Reply, Status, Thread};
use shed_ui_forge::{many, number_in, text};

use super::{Flow, Kind, Mark, State, misfit};
use crate::hub::{Hub, Seat};
use crate::own::{OWN, flag, pick};
use crate::{Error, fail, now};

const TOOL: &str = "workflow_result";
const ASKS: usize = 3;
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

impl Hub {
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
                if due && let Some(thread) = &mark.works {
                    self.stop(thread).ok();
                }
                if due {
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

    fn start_agent(self: &Arc<Self>, mark: &Mark) -> Result<String, Error> {
        let known = mark.wish("thread");
        if !known.is_empty() {
            self.send(known, &brief(mark), Vec::new())?;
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
        match self.launch_with(start, Seat::New, |r| title.clone_into(&mut r.thread.title))? {
            Reply::Thread { thread } => Ok(thread.id),
            _ => fail("The thread did not start"),
        }
    }

    fn last_said(&self, thread: &str) -> Result<String, Error> {
        let mut world = self.world();
        let said = world.fold(thread)?.items.iter().rev().find_map(|i| match &i.body {
            Body::Assistant { text } => Some(text.clone()),
            _ => None,
        });
        Ok(said.unwrap_or_default())
    }

    fn tend_agent(self: &Arc<Self>, flow: &Flow, mark: &Mark) -> Result<(), Error> {
        let Some(id) = &mark.works else {
            let id = self.start_agent(mark)?;
            return self.change_mark(&flow.id, &mark.name, |m| m.works = Some(id));
        };
        let thread: Thread = self.world().thread(id)?.clone();
        if thread.status.busy() || thread.limit.is_some() {
            return Ok(());
        }
        if thread.status == Status::Failed {
            let why = thread.error.unwrap_or_else(|| "its agent failed".into());
            return fail(format!("{}: {why}", mark.name));
        }
        let given = mark.value.get("given").cloned();
        if given.is_none() && mark.wants.get("returns").is_some() {
            return self.remind(flow, mark, &thread);
        }
        let told = json!({"thread": id, "text": self.last_said(id)?, "value": given});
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
        let text = format!("The workflow still waits for your result. Call the tool {TOOL} of {OWN} with it.");
        self.send(&thread.id, &text, Vec::new())
    }

    /// Take the result that the agent of `thread` has for a workflow.
    pub fn take_result(self: &Arc<Self>, thread: &str, result: &Value) -> Result<(), Error> {
        for brief in self.flows().into_iter().filter(|b| b.state == State::Running) {
            let flow = self.flow(&brief.id)?;
            let ours = |m: &&Mark| m.kind == Kind::Agent && !m.done && m.works.as_deref() == Some(thread);
            let Some(mark) = flow.marks.iter().find(ours) else {
                continue;
            };
            if let Some(why) = mark.wants.get("returns").and_then(|s| misfit(s, result)) {
                return fail(format!("That does not fit: {why}"));
            }
            self.change_mark(&flow.id, &mark.name, |m| m.value = json!({"given": result}))?;
            return Ok(());
        }
        fail("No workflow waits for a result of this thread")
    }
}
