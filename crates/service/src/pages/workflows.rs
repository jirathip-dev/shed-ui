use std::sync::Arc;

use shed_ui_core::{Access, Action, Block, Glyph, Outcome, Page, Row, Tone, fmt};

use super::projects::{access, access_of};
use super::{Args, Doors, done, empty, go, line, pick, section, sure, switch, text, unknown};
use crate::hub::Hub;
use crate::workflow::{Kind, Run, State, Step, Workflow, steps};
use crate::{Error, fail, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("workflows", |hub, _| Ok(hub.workflows_page())),
        ("workflow", |hub, rest| hub.workflow_page(rest)),
        ("run", |hub, rest| hub.run_page(rest)),
    ],
    acts: &[("workflow", Hub::workflow_act), ("run", Hub::run_act)],
};

const HELP: &str = "Each step is a prompt. Put a line with `---` between steps.\n\n\
    - `ask:` stops and asks you; the next steps can use `{{answer}}`\n\
    - `new:` continues in a fresh thread, in the same folder\n\
    - `also:` runs beside the step before it\n\
    - `{{last}}` is what the agent said last";

const fn state(run: &Run) -> (&'static str, Tone) {
    match run.state {
        State::Running => ("Running", Tone::Info),
        State::Asking => ("Waiting for you", Tone::Warn),
        State::Done => ("Done", Tone::Good),
        State::Failed => ("Failed", Tone::Bad),
        State::Stopped => ("Stopped", Tone::Plain),
    }
}

fn listed(run: &Run) -> Row {
    let (word, tone) = state(run);
    let total = run.steps.len();
    Row::new(Glyph::Flow, &run.workflow.name)
        .about(format!("Step {} of {total}", (run.at + 1).min(total)))
        .side(fmt::ago(now(), run.started))
        .tone(tone)
        .tag(word, tone)
        .to(format!("run/{}", run.id))
}

const fn verb(step: &Step) -> &'static str {
    match step.kind {
        Kind::Say => "Prompt",
        Kind::New => "In a fresh thread",
        Kind::Also => "At the same time",
        Kind::Ask => "Asks you",
    }
}

fn step_row(index: usize, step: &Step) -> Row {
    let glyph = if step.kind == Kind::Ask {
        Glyph::Person
    } else {
        Glyph::Chat
    };
    Row::new(glyph, step.text.lines().next().unwrap_or_default())
        .about(verb(step))
        .side(format!("{}", index + 1))
}

impl Hub {
    fn flow_form(&self, name: &str, flow: Option<&Workflow>) -> Action {
        Action::new(name, "workflow.save")
            .input(line("name", "Name").value(flow.map_or("", |f| &f.name)))
            .input(pick(
                "project",
                "Project",
                None,
                self.project_choices(),
                flow.map(|f| f.project.as_str()),
            ))
            .input(
                text("steps", "Steps")
                    .hint("One prompt per step, with a line of --- between them")
                    .value(flow.map_or("", |f| &f.steps)),
            )
            .input(pick(
                "agent",
                "Agent",
                Some("The project's own"),
                self.agent_choices(),
                flow.and_then(|f| f.agent.as_deref()),
            ))
            .input(access(flow.map_or(Access::Ask, |f| f.access)))
            .input(switch(
                "worktree",
                "In its own worktree",
                flow.is_none_or(|f| f.worktree),
            ))
    }

    pub(super) fn workflows_page(&self) -> Page {
        let flows = self.workflows();
        let mut blocks: Vec<Block> = Vec::new();
        for flow in &flows {
            let count = steps(&flow.steps).map_or(0, |s| s.len());
            blocks.push(
                Row::new(Glyph::Flow, &flow.name)
                    .about(format!("{count} steps"))
                    .to(format!("workflow/{}", flow.id))
                    .act(Action::new("Run", "workflow.run").arg("id", &flow.id))
                    .into(),
            );
        }
        if flows.is_empty() {
            blocks.push(empty(
                "A workflow is a list of prompts that run one after another, or a file with code",
            ));
            blocks.push(Block::Markdown { text: HELP.into() });
        }
        let runs = self.runs();
        if !runs.is_empty() {
            blocks.push(section("Runs", ""));
            blocks.extend(runs.iter().take(30).map(|r| listed(r).into()));
        }
        blocks.extend(self.flow_blocks());
        let live = runs.iter().any(Run::live) || self.flows().iter().any(|r| r.state.live());
        Page {
            title: "Workflows".into(),
            actions: vec![self.flow_form("New workflow", None)],
            blocks,
            refresh: if live { 3 } else { 0 },
            ..Page::default()
        }
    }

    pub(super) fn workflow_page(&self, id: &str) -> Result<Page, Error> {
        let Some(flow) = self.workflows().into_iter().find(|f| f.id == id) else {
            return fail("That workflow is gone");
        };
        let written = steps(&flow.steps)?;
        let mut blocks: Vec<Block> = written.iter().enumerate().map(|(i, s)| step_row(i, s).into()).collect();
        blocks.push(section("Writing steps", ""));
        blocks.push(Block::Markdown { text: HELP.into() });
        let runs = self.runs();
        let ours: Vec<Block> = runs
            .iter()
            .filter(|r| r.workflow.id == id)
            .map(|r| listed(r).into())
            .collect();
        if !ours.is_empty() {
            blocks.push(section("Runs", ""));
            blocks.extend(ours);
        }
        Ok(Page {
            title: flow.name.clone(),
            back: Some("workflows".into()),
            actions: vec![
                Action::new("Run", "workflow.run").arg("id", id).tone(Tone::Good),
                self.flow_form("Edit", Some(&flow)).arg("id", id),
                sure("Delete", "workflow.delete", "Delete this workflow? Its threads stay.").arg("id", id),
            ],
            blocks,
            refresh: 5,
            ..Page::default()
        })
    }

    pub(super) fn run_page(&self, id: &str) -> Result<Page, Error> {
        let Some(run) = self.runs().into_iter().find(|r| r.id == id) else {
            return fail("That run is gone");
        };
        let mut head = listed(&run);
        head.place = None;
        let mut blocks: Vec<Block> = vec![head.into()];
        if let Some(why) = &run.error {
            blocks.push(
                Row::new(Glyph::Alert, "What went wrong")
                    .about(why)
                    .tone(Tone::Bad)
                    .into(),
            );
        }
        let now_on = run.at..run.at + run.group().len();
        for (index, step) in run.steps.iter().enumerate() {
            let mut row = step_row(index, step);
            row.thread = run
                .threads
                .iter()
                .rfind(|(at, _)| *at == index)
                .map(|(_, id)| id.clone());
            row = if index < run.at || run.state == State::Done {
                row.tone(Tone::Good).tag("Done", Tone::Good)
            } else if now_on.contains(&index) {
                let (word, tone) = state(&run);
                row.tone(tone).tag(word, tone)
            } else {
                row
            };
            blocks.push(row.into());
        }
        if !run.last.is_empty() {
            blocks.push(section("Last answer", ""));
            blocks.push(Block::Markdown { text: run.last.clone() });
        }
        let act = |name: &str, verb: &str| Action::new(name, format!("run.{verb}")).arg("id", id);
        let question = run.group().first().map_or_default(|s| s.text.clone());
        let mut actions = match run.state {
            State::Asking => vec![
                act("Answer", "answer")
                    .tone(Tone::Good)
                    .input(text("answer", &question)),
            ],
            State::Failed | State::Stopped => vec![act("Try that step again", "retry")],
            State::Running | State::Done => Vec::new(),
        };
        if run.live() {
            actions.push(sure("Stop", "run.stop", "Stop this run and its agents?").arg("id", id));
        }
        Ok(Page {
            title: run.workflow.name.clone(),
            back: Some("workflows".into()),
            actions,
            blocks,
            refresh: if run.live() { 3 } else { 0 },
            ..Page::default()
        })
    }

    pub(super) fn workflow_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "save" => {
                let flow = Workflow {
                    id: args.some("id").map_or_else(crate::auth::new_id, Ok)?,
                    name: args.need("name")?.to_owned(),
                    project: args.need("project")?.to_owned(),
                    agent: args.some("agent"),
                    access: access_of(args),
                    worktree: args.on("worktree"),
                    steps: args.need("steps")?.to_owned(),
                };
                steps(&flow.steps)?;
                let mut all = self.workflows();
                let place = format!("workflow/{}", flow.id);
                match all.iter_mut().find(|f| f.id == flow.id) {
                    Some(have) => *have = flow,
                    None => all.push(flow),
                }
                self.world().db.set("workflows", &all)?;
                Ok(go(place))
            }
            "run" => Ok(go(format!("run/{}", self.start_run(args.need("id")?)?))),
            "delete" => {
                let mut all = self.workflows();
                all.retain(|f| f.id != args.get("id"));
                self.world().db.set("workflows", &all)?;
                Ok(go("workflows"))
            }
            _ => unknown(),
        }
    }

    pub(super) fn run_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let id = args.need("id")?;
        match verb {
            "answer" => {
                let answer = args.need("answer")?.to_owned();
                self.change_run(id, |r| {
                    if r.state != State::Asking {
                        return fail("It is not asking anything now");
                    }
                    (r.answer, r.state, r.at) = (answer, State::Running, r.at + 1);
                    Ok(())
                })?;
                self.step_runs();
            }
            "retry" => {
                self.change_run(id, |r| {
                    r.active.clear();
                    (r.state, r.error) = (State::Running, None);
                    Ok(())
                })?;
                self.step_runs();
            }
            "stop" => self.stop_run(id)?,
            _ => return unknown(),
        }
        Ok(done("Done"))
    }
}
