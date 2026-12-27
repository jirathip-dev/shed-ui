use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError};

use serde::{Deserialize, Serialize};
use shed_ui_core::call::StartThread;
use shed_ui_core::{Access, Reply, Status};

use crate::db::{Held, Record, Span};
use crate::hub::{Hub, Seat};
use crate::{Error, fail, now};

/// What a step does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Say,
    New,
    Also,
    Ask,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub kind: Kind,
    pub text: String,
}

/// Steps an agent takes one after another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workflow {
    pub id: String,
    pub name: String,
    pub project: String,
    pub agent: Option<String>,
    pub access: Access,
    pub worktree: bool,
    pub steps: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Running,
    Asking,
    Done,
    Failed,
    Stopped,
}

/// One time a workflow was started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub workflow: Workflow,
    pub steps: Vec<Step>,
    /// The step it is on.
    pub at: usize,
    /// The thread each started step went to.
    pub threads: Vec<(usize, String)>,
    /// The threads the current step waits for.
    pub active: Vec<String>,
    pub main: Option<String>,
    pub last: String,
    pub answer: String,
    pub state: State,
    pub error: Option<String>,
    pub started: u64,
    pub updated: u64,
}

/// Read steps written as paragraphs with a line of dashes between them.
pub fn steps(text: &str) -> Result<Vec<Step>, Error> {
    let mut out: Vec<Step> = Vec::new();
    let mut part = String::new();
    for line in text.lines().chain(["---"]) {
        if line.trim() != "---" {
            part.push_str(line);
            part.push('\n');
            continue;
        }
        let text = std::mem::take(&mut part);
        let text = text.trim();
        let kinds = [("new:", Kind::New), ("also:", Kind::Also), ("ask:", Kind::Ask)];
        let (kind, text) = kinds
            .into_iter()
            .find_map(|(word, kind)| Some((kind, text.strip_prefix(word)?.trim())))
            .unwrap_or((Kind::Say, text));
        if !text.is_empty() {
            out.push(Step {
                kind,
                text: text.to_owned(),
            });
        }
    }
    match out.first() {
        None => fail("Write at least one step"),
        Some(step) if step.kind == Kind::Also => fail("The first step has nothing to run beside"),
        Some(_) => Ok(out),
    }
}

impl State {
    pub const fn live(self) -> bool {
        matches!(self, Self::Running | Self::Asking)
    }
}

impl Run {
    /// The steps that run now: the current one and those beside it.
    pub fn group(&self) -> &[Step] {
        let rest = self.steps.get(self.at..).unwrap_or_default();
        let beside = rest.iter().skip(1).take_while(|s| s.kind == Kind::Also).count();
        rest.get(..=beside).unwrap_or(rest)
    }

    fn fill(&self, text: &str) -> String {
        text.replace("{{last}}", &self.last).replace("{{answer}}", &self.answer)
    }

    fn order(&self) -> String {
        format!("written/{}/{}", self.id, self.at)
    }

    pub const fn live(&self) -> bool {
        self.state.live()
    }
}

impl Hub {
    pub fn workflows(&self) -> Vec<Workflow> {
        self.world().db.get("workflows").ok().flatten().unwrap_or_default()
    }

    pub fn runs(&self) -> Vec<Run> {
        self.world().db.get("runs").ok().flatten().unwrap_or_default()
    }

    /// Change the saved runs as one step.
    pub fn with_runs<T>(&self, change: impl FnOnce(&mut Vec<Run>) -> Result<T, Error>) -> Result<T, Error> {
        let world = self.world();
        let mut all: Vec<Run> = world.db.get("runs")?.unwrap_or_default();
        let was: BTreeMap<String, State> = all.iter().map(|r| (r.id.clone(), r.state)).collect();
        let out = change(&mut all)?;
        world.db.set("runs", &all)?;
        drop(world);
        for run in &all {
            self.tell_run(was.get(&run.id).copied(), run);
        }
        Ok(out)
    }

    pub fn change_run(&self, id: &str, change: impl FnOnce(&mut Run) -> Result<(), Error>) -> Result<Run, Error> {
        self.with_runs(|all| {
            let Some(run) = all.iter_mut().find(|r| r.id == id) else {
                return fail("That run is gone");
            };
            change(run)?;
            run.updated = now();
            Ok(run.clone())
        })
    }

    pub fn start_run(self: &Arc<Self>, workflow: &str) -> Result<String, Error> {
        let Some(workflow) = self.workflows().into_iter().find(|w| w.id == workflow) else {
            return fail("That workflow is gone");
        };
        let run = Run {
            id: crate::auth::new_id()?,
            steps: steps(&workflow.steps)?,
            workflow,
            at: 0,
            threads: Vec::new(),
            active: Vec::new(),
            main: None,
            last: String::new(),
            answer: String::new(),
            state: State::Running,
            error: None,
            started: now(),
            updated: now(),
        };
        let id = run.id.clone();
        self.with_runs(|all| {
            all.insert(0, run);
            all.truncate(100);
            Ok(())
        })?;
        self.step_runs();
        Ok(id)
    }

    /// Move every run on whose threads have finished.
    pub fn step_runs(self: &Arc<Self>) {
        let turn = self.runs.turn.lock().unwrap_or_else(PoisonError::into_inner);
        for run in self.runs() {
            if run.state == State::Running
                && let Err(e) = self.step(run.clone())
            {
                self.change_run(&run.id, |r| {
                    (r.state, r.error) = (State::Failed, Some(e.0));
                    Ok(())
                })
                .ok();
            }
        }
        drop(turn);
        self.move_flows();
    }

    fn step(self: &Arc<Self>, mut run: Run) -> Result<(), Error> {
        if !run.active.is_empty() {
            let mut said = Vec::new();
            for id in &run.active {
                let Some(answer) = self.step_answer(&run, id)? else {
                    return Ok(());
                };
                said.extend(Some(answer).filter(|a| !a.is_empty()));
            }
            run.last = said.join("\n\n");
            run.at += run.group().len();
            run.active.clear();
        }
        let group = run.group().to_vec();
        match group.first() {
            None => run.state = State::Done,
            Some(step) if step.kind == Kind::Ask => run.state = State::Asking,
            Some(_) => {
                for (beside, step) in group.iter().enumerate() {
                    let thread = self.start_step(&run, step)?;
                    if step.kind != Kind::Also {
                        run.main = Some(thread.clone());
                    }
                    run.threads.push((run.at + beside, thread.clone()));
                    run.active.push(thread);
                }
            }
        }
        self.change_run(&run.id.clone(), |saved| {
            if saved.live() {
                *saved = run;
            }
            Ok(())
        })
        .map(drop)
    }

    fn step_answer(&self, run: &Run, id: &str) -> Result<Option<String>, Error> {
        let (record, name) = (self.world().live(id)?.record.clone(), run.order());
        let (thread, ours) = (&record.thread, |given: Option<&String>| given == Some(&name));
        if record.held.iter().any(|h| ours(h.once.as_ref())) {
            return Ok(None);
        }
        if record.back.contains(&name) {
            return fail("The message of a step was taken back before the agent had it");
        }
        let turn = record.spans.iter().rfind(|s| s.name == name);
        if (ours(record.on.as_ref()) || turn.is_none()) && (thread.status.busy() || thread.limit.is_some()) {
            return Ok(None);
        }
        let failed = thread.status == Status::Failed;
        let title = || format!("“{}” failed", thread.title);
        match turn {
            Some(Span { why: Some(why), .. }) => {
                let shown = thread.error.clone().filter(|_| failed);
                fail(shown.unwrap_or_else(|| why.clone()))
            }
            None if failed => fail(thread.error.clone().unwrap_or_else(title)),
            Some(turn) => self.said_in(id, turn).map(Some),
            None => {
                let to = u64::MAX;
                self.said_in(id, &Span { to, ..Span::default() }).map(Some)
            }
        }
    }

    fn start_step(self: &Arc<Self>, run: &Run, step: &Step) -> Result<String, Error> {
        let text = run.fill(&step.text);
        if let (Kind::Say, Some(main)) = (step.kind, &run.main) {
            let prompt = Held {
                text,
                once: Some(run.order()),
                alone: true,
                ..Held::default()
            };
            self.accept(main, prompt)?;
            return Ok(main.clone());
        }
        let flow = &run.workflow;
        let project = self.world().project(&flow.project)?.clone();
        let base = self.starting(Some(&project))?;
        let own = flow.agent.as_ref().is_some_and(|a| *a != base.agent);
        let start = StartThread {
            project: Some(project.id),
            text,
            agent: flow.agent.clone().unwrap_or(base.agent),
            model: base.model.filter(|_| !own),
            effort: base.effort.filter(|_| !own),
            access: flow.access,
            worktree: flow.worktree && run.main.is_none(),
            ..StartThread::default()
        };
        let seat = match &run.main {
            Some(main) => Seat::Beside(main.clone()),
            None => Seat::New,
        };
        let named = |r: &mut Record| r.took.push(run.order());
        match self.launch_when(start, seat, true, named, |_| Ok(()))? {
            Reply::Thread { thread } => Ok(thread.id),
            _ => fail("The thread did not start"),
        }
    }

    pub fn stop_run(self: &Arc<Self>, id: &str) -> Result<(), Error> {
        let run = self.change_run(id, |r| {
            r.state = State::Stopped;
            Ok(())
        })?;
        for thread in &run.active {
            if self.world().thread(thread).is_ok_and(|t| t.status.busy()) {
                self.stop(thread)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_split_at_dashes_and_know_what_they_do() {
        let read =
            steps("Plan it\nwell\n---\nask: Go on?\n---\n\n---\nnew: Build {{answer}}\n---\nalso: Write docs").unwrap();
        let kinds: Vec<Kind> = read.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, [Kind::Say, Kind::Ask, Kind::New, Kind::Also]);
        assert_eq!(read[0].text, "Plan it\nwell");
        assert!(steps(" \n---\n").is_err());
        assert!(steps("also: x").is_err());
    }
}
