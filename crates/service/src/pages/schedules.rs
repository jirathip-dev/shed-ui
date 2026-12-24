use std::sync::Arc;

use shed_ui_core::{Access, Action, Block, Glyph, Outcome, Page, Row, Tone, fmt};

use super::projects::{access, access_of};
use super::{Args, done, empty, go, line, pick, section, sure, switch, text, unknown};
use crate::hub::Hub;
use crate::schedule::{Schedule, When};
use crate::{Error, fail, now};

const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

fn kind(when: &When) -> (String, String, String, String) {
    let nine = || "09:00".to_owned();
    match when {
        When::Every { minutes } => ("every".into(), minutes.to_string(), nine(), String::new()),
        When::On { time, days } => {
            let kind = match days.as_slice() {
                [1, 2, 3, 4, 5, 6, 7] => "daily".to_owned(),
                [day] => format!("day{day}"),
                _ => "weekdays".to_owned(),
            };
            (kind, "60".into(), time.clone(), String::new())
        }
        When::Once { at } => ("once".into(), "60".into(), nine(), at.clone()),
    }
}

fn read(args: &Args) -> Result<When, Error> {
    let on = |days: Vec<i8>| -> Result<When, Error> {
        Ok(When::On {
            time: args.need("time")?.to_owned(),
            days,
        })
    };
    match args.get("when") {
        "every" => Ok(When::Every {
            minutes: i64::try_from(args.number("minutes")?).unwrap_or(0),
        }),
        "daily" => on((1..=7).collect()),
        "weekdays" => on((1..=5).collect()),
        "once" => Ok(When::Once {
            at: args.need("at")?.to_owned(),
        }),
        day => match day.strip_prefix("day").and_then(|d| d.parse().ok()) {
            Some(day) => on(vec![day]),
            None => fail("Pick when it runs"),
        },
    }
}

fn listed(task: &Schedule, project: Option<&String>) -> Row {
    let next = match task.next.filter(|_| task.on) {
        Some(at) if at > now() => format!("in {}", fmt::duration(at - now())),
        Some(_) => "now".to_owned(),
        None => String::new(),
    };
    let row = Row::new(Glyph::Clock, &task.name)
        .about(format!("{} · {}", project.map_or("", |p| p), task.when.words()))
        .side(next)
        .to(format!("schedule/{}", task.id));
    let row = if task.on {
        row.tone(Tone::Good)
    } else {
        row.tag("Off", Tone::Plain)
    };
    match task.ran.first() {
        Some(ran) if ran.error.is_some() => row.tag("Failed", Tone::Bad),
        _ => row,
    }
}

impl Hub {
    fn task_form(&self, name: &str, verb: &str, task: Option<&Schedule>) -> Action {
        let daily = When::On {
            time: "09:00".into(),
            days: (1..=7).collect(),
        };
        let (when, minutes, time, at) = kind(task.map_or(&daily, |t| &t.when));
        let mut whens: Vec<(String, String)> = [
            ("daily", "Every day"),
            ("weekdays", "On weekdays"),
            ("every", "Every few minutes"),
            ("once", "Once"),
        ]
        .map(|(id, name)| (id.to_owned(), name.to_owned()))
        .to_vec();
        whens.extend(
            (1..)
                .zip(DAYS)
                .map(|(n, day)| (format!("day{n}"), format!("On {day}s"))),
        );
        let workflows = self.workflows().into_iter().map(|w| (w.id, w.name)).collect();
        let value = |f: fn(&Schedule) -> &str| task.map_or("", f).to_owned();
        let form = Action::new(name, format!("schedule.{verb}"))
            .input(line("name", "Name").value(value(|t| &t.name)))
            .input(pick(
                "project",
                "Project",
                None,
                self.project_choices(),
                task.map(|t| t.project.as_str()),
            ))
            .input(text("prompt", "Prompt").value(value(|t| &t.prompt)))
            .input(pick(
                "workflow",
                "Or run a workflow",
                Some("No, send the prompt"),
                workflows,
                task.and_then(|t| t.workflow.as_deref()),
            ))
            .input(pick("when", "When", None, whens, Some(&when)))
            .input(line("time", "Time").hint("For days, HH:MM").value(time))
            .input(line("minutes", "Minutes").hint("For every few minutes").value(minutes))
            .input(line("at", "Moment").hint("For once, YYYY-MM-DD HH:MM").value(at));
        let agent = task.and_then(|t| t.agent.as_deref());
        form.input(pick(
            "agent",
            "Agent",
            Some("The project's own"),
            self.agent_choices(),
            agent,
        ))
        .input(access(task.map_or(Access::Ask, |t| t.access)))
        .input(switch(
            "worktree",
            "In its own worktree",
            task.is_some_and(|t| t.worktree),
        ))
    }

    fn project_name(&self, id: &str) -> Option<String> {
        self.world().project(id).ok().map(|p| p.name.clone())
    }

    pub(super) fn schedules_page(&self) -> Page {
        let mut tasks = self.schedules();
        tasks.sort_by_key(|t| (!t.on, t.next));
        let mut blocks: Vec<Block> = tasks
            .iter()
            .map(|t| listed(t, self.project_name(&t.project).as_ref()).into())
            .collect();
        if blocks.is_empty() {
            blocks.push(empty(
                "Nothing is scheduled. A task starts a thread by itself, even while the apps are closed.",
            ));
        }
        Page {
            title: "Scheduled tasks".into(),
            actions: vec![self.task_form("New task", "save", None)],
            blocks,
            refresh: 15,
            ..Page::default()
        }
    }

    pub(super) fn schedule_page(&self, id: &str) -> Result<Page, Error> {
        let Some(task) = self.schedules().into_iter().find(|t| t.id == id) else {
            return fail("That task is gone");
        };
        let mut row = listed(&task, self.project_name(&task.project).as_ref());
        row.place = None;
        let mut blocks: Vec<Block> = vec![row.into()];
        match &task.workflow {
            Some(workflow) => blocks.push(
                Row::new(Glyph::Flow, "Runs a workflow")
                    .to(format!("workflow/{workflow}"))
                    .into(),
            ),
            None => blocks.push(Block::Markdown {
                text: task.prompt.clone(),
            }),
        }
        blocks.push(section("Runs", ""));
        blocks.extend(task.ran.iter().map(|ran| {
            let row = Row::new(Glyph::Chat, fmt::since(now(), ran.at));
            let mut row = match &ran.error {
                Some(why) => row.about(why).tone(Tone::Bad),
                None => row.about("Started").tone(Tone::Good),
            };
            row.thread.clone_from(&ran.thread);
            row.place = ran.run.as_ref().map(|r| format!("run/{r}"));
            row.into()
        }));
        if task.ran.is_empty() {
            blocks.push(empty("It has not run yet"));
        }
        let act = |name: &str, verb: &str| Action::new(name, format!("schedule.{verb}")).arg("id", id);
        Ok(Page {
            title: task.name.clone(),
            back: Some("schedules".into()),
            actions: vec![
                act("Run now", "run"),
                act(if task.on { "Turn off" } else { "Turn on" }, "toggle"),
                self.task_form("Edit", "save", Some(&task)).arg("id", id),
                sure("Delete", "schedule.delete", "Delete this task?").arg("id", id),
            ],
            blocks,
            refresh: 15,
            ..Page::default()
        })
    }

    /// Save a task as its form gives it.
    pub fn save_task(&self, args: &Args) -> Result<Outcome, Error> {
        let workflow = args.some("workflow");
        let old = args.some("id");
        let mut task = Schedule {
            id: old.clone().map_or_else(crate::auth::new_id, Ok)?,
            name: args.need("name")?.to_owned(),
            project: args.need("project")?.to_owned(),
            prompt: if workflow.is_some() {
                args.get("prompt")
            } else {
                args.need("prompt")?
            }
            .to_owned(),
            workflow,
            agent: args.some("agent"),
            access: access_of(args),
            worktree: args.on("worktree"),
            when: read(args)?,
            on: true,
            next: None,
            ran: Vec::new(),
        };
        task.plan(now())?;
        if !task.on {
            return fail("That moment has passed");
        }
        let place = format!("schedule/{}", task.id);
        self.with_schedules(|all| {
            match all.iter_mut().find(|t| t.id == task.id) {
                Some(have) => {
                    task.ran = std::mem::take(&mut have.ran);
                    *have = task;
                }
                None => all.push(task),
            }
            Ok(())
        })?;
        Ok(go(place))
    }

    pub(super) fn schedule_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "save" => self.save_task(args),
            "run" => {
                let ran = self.run_task(args.need("id")?, now(), false)?;
                match ran.error {
                    Some(why) => fail(why),
                    None => Ok(Outcome {
                        thread: ran.thread,
                        place: ran.run.map(|r| format!("run/{r}")),
                        ..Outcome::default()
                    }),
                }
            }
            "toggle" => {
                self.with_schedules(|all| {
                    let Some(task) = all.iter_mut().find(|t| t.id == args.get("id")) else {
                        return fail("That task is gone");
                    };
                    task.on = !task.on;
                    if task.on {
                        task.plan(now())?;
                    }
                    if task.on || task.next.is_some() {
                        Ok(())
                    } else {
                        fail("Its moment has passed. Edit it to run again.")
                    }
                })?;
                Ok(done("Saved"))
            }
            "delete" => {
                self.with_schedules(|all| {
                    all.retain(|t| t.id != args.get("id"));
                    Ok(())
                })?;
                Ok(go("schedules"))
            }
            _ => unknown(),
        }
    }
}
