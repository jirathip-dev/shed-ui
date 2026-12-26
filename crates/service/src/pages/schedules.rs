use std::sync::Arc;

use shed_ui_core::{Access, Action, Block, Glyph, Input, Outcome, Page, Row, Thread, Tone, fmt};

use super::projects::{access, access_of};
use super::{Args, Doors, done, empty, go, halves, hooks, line, pick, section, sure, switch, text, unknown};
use crate::hub::Hub;
use crate::schedule::{Aim, Ran, Schedule, When};
use crate::{Error, fail, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("schedules", |hub, _| Ok(hub.schedules_page())),
        ("schedule", |hub, rest| hub.schedule_page(rest)),
    ],
    acts: &[("schedule", Hub::schedule_act)],
};

const THREADS: usize = 50;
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
        When::Called => ("hook".into(), "60".into(), nine(), String::new()),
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
        "hook" => Ok(When::Called),
        day => match day.strip_prefix("day").and_then(|d| d.parse().ok()) {
            Some(day) => on(vec![day]),
            None => fail("Pick when it runs"),
        },
    }
}

fn aimed(args: &Args) -> Aim {
    match args.get("to") {
        "one" => Aim::One,
        "fresh" => Aim::Fresh,
        _ => Aim::New,
    }
}

fn listed(task: &Schedule, project: Option<&String>) -> Row {
    let next = match task.next.filter(|_| task.on) {
        Some(at) if at > now() => format!("in {}", fmt::duration(at - now())),
        Some(_) => "now".to_owned(),
        None => String::new(),
    };
    let row = Row::new(Glyph::Clock, &task.name)
        .about(format!(
            "{} · {}",
            project.map_or("No project", |p| p),
            task.when.words()
        ))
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

fn runs(task: &Schedule) -> Vec<Block> {
    let mut blocks = vec![section("Runs", "")];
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
    blocks
}

impl Hub {
    fn aim_inputs(&self, task: Option<&Schedule>) -> [Input; 3] {
        let ways = [
            ("one", "One thread, which keeps its conversation"),
            ("fresh", "One thread, with a new session each time"),
        ];
        let aim = match task.map(|t| t.aim) {
            Some(Aim::One) => "one",
            Some(Aim::Fresh) => "fresh",
            _ => "",
        };
        let ways = ways.map(|(id, name)| (id.to_owned(), name.to_owned())).to_vec();
        let mut threads: Vec<Thread> = self.snapshot().threads;
        let bound = task.and_then(|t| t.thread.as_deref());
        threads.retain(|t| bound == Some(&t.id) || !(t.archived || t.settled || t.parent.is_some()));
        threads.sort_by_key(|t| (bound != Some(&t.id), std::cmp::Reverse(t.updated)));
        let known = threads.into_iter().take(THREADS).map(|t| (t.id, t.title)).collect();
        [
            pick("to", "Goes to", Some("A new thread each time"), ways, Some(aim)),
            pick("thread", "For one thread, which", Some("One of its own"), known, bound)
                .hint("A thread you pick keeps its own project, agent and access")
                .only("to", &["one", "fresh"]),
            switch("joins", "Join a turn that is running", task.is_some_and(|t| t.joins)).only("to", &["one", "fresh"]),
        ]
    }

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
            ("hook", "When another program calls"),
        ]
        .map(|(id, name)| (id.to_owned(), name.to_owned()))
        .to_vec();
        whens.extend(
            (1..)
                .zip(DAYS)
                .map(|(n, day)| (format!("day{n}"), format!("On {day}s"))),
        );
        let value = |f: fn(&Schedule) -> &str| task.map_or("", f).to_owned();
        let clocked = |w: &&str| !matches!(*w, "every" | "once" | "hook");
        let days: Vec<&str> = whens.iter().map(|(id, _)| id.as_str()).filter(clocked).collect();
        let mut form = Action::new(name, format!("schedule.{verb}"))
            .input(line("name", "Name").value(value(|t| &t.name)))
            .input(pick("when", "When", None, whens.clone(), Some(&when)))
            .input(line("time", "Time").hint("HH:MM").value(time).only("when", &days))
            .input(line("minutes", "Minutes").value(minutes).only("when", &["every"]))
            .input(
                line("at", "Moment")
                    .hint("YYYY-MM-DD HH:MM")
                    .value(at)
                    .only("when", &["once"]),
            );
        let mut inputs = self.prompt_inputs(task);
        inputs.splice(1..1, hooks::inputs(task));
        for input in self.workflow_input(task).into_iter().chain(inputs) {
            form = form.input(input);
        }
        form
    }

    fn workflow_input(&self, task: Option<&Schedule>) -> Option<Input> {
        let known: Vec<_> = self.workflows().into_iter().map(|w| (w.id, w.name)).collect();
        let now = task.and_then(|t| t.workflow.as_deref());
        (!known.is_empty()).then(|| pick("workflow", "Runs", Some("A prompt"), known, now))
    }

    fn prompt_inputs(&self, task: Option<&Schedule>) -> Vec<Input> {
        let project = task.and_then(|t| t.project.as_deref());
        let agent = task.and_then(|t| t.agent.as_deref());
        let alone = Some("None, in a new folder");
        let mut inputs = vec![
            text("prompt", "Prompt")
                .hint("To hear only of news, tell it to say nothing when there is none")
                .value(task.map_or("", |t| &t.prompt)),
        ];
        inputs.extend(self.aim_inputs(task));
        inputs.extend([
            pick("project", "Project", alone, self.project_choices(), project),
            pick("agent", "Agent", Some("The usual one"), self.agent_choices(), agent),
            access(task.map_or(Access::Ask, |t| t.access)),
            switch("worktree", "In its own worktree", task.is_some_and(|t| t.worktree)),
        ]);
        inputs.into_iter().map(|i| i.only("workflow", &[""])).collect()
    }

    fn project_name(&self, task: &Schedule) -> Option<String> {
        self.world()
            .project(task.project.as_ref()?)
            .ok()
            .map(|p| p.name.clone())
    }

    pub(super) fn schedules_page(&self) -> Page {
        let mut tasks = self.schedules();
        tasks.sort_by_key(|t| (!t.on, t.next));
        let mut blocks: Vec<Block> = tasks
            .iter()
            .map(|t| listed(t, self.project_name(t).as_ref()).into())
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

    pub(super) fn schedule_page(&self, rest: &str) -> Result<Page, Error> {
        let (id, rest) = halves(rest);
        if let ("calls", call) = halves(rest) {
            return self.calls_page(id, call);
        }
        let Some(task) = self.schedules().into_iter().find(|t| t.id == id) else {
            return fail("That task is gone");
        };
        let mut row = listed(&task, self.project_name(&task).as_ref());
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
        blocks.extend(self.hook_blocks(&task));
        if let Some(id) = &task.thread {
            let title = self.world().thread(id).map(|t| t.title.clone())?;
            let mut row = Row::new(Glyph::Chat, title).about(if task.aim == Aim::Fresh {
                "It goes to this thread, with a new session each time"
            } else {
                "It goes on in this thread"
            });
            row.thread = Some(id.clone());
            blocks.push(row.into());
        }
        blocks.extend(runs(&task));
        let act = |name: &str, verb: &str| Action::new(name, format!("schedule.{verb}")).arg("id", id);
        Ok(Page {
            title: task.name.clone(),
            back: Some("schedules".into()),
            actions: vec![
                if task.hook.is_some() {
                    Self::hook_action(&task)
                } else {
                    act("Run now", "run")
                },
                act(if task.on { "Turn off" } else { "Turn on" }, "toggle"),
                self.task_form("Edit", "save", Some(&task)).arg("id", id),
                sure("Delete", "schedule.delete", "Delete this task?").arg("id", id),
            ],
            blocks,
            refresh: 15,
            ..Page::default()
        })
    }

    fn run_now(self: &Arc<Self>, id: &str) -> Result<Ran, Error> {
        let Some(task) = self.schedules().into_iter().find(|t| t.id == id) else {
            return fail("That task is gone");
        };
        self.run_task(id, now(), Some(task.prompt))
    }

    /// Save a task as its form gives it.
    pub fn save_task(&self, args: &Args) -> Result<Outcome, Error> {
        let workflow = args.some("workflow");
        let old = args.some("id");
        let aim = aimed(args);
        let thread = args.some("thread").filter(|_| aim != Aim::New && workflow.is_none());
        if let Some(thread) = &thread {
            self.world().thread(thread)?;
        }
        let when = read(args)?;
        let known = self.schedules().into_iter().find(|t| Some(&t.id) == old.as_ref());
        let hook = (when == When::Called).then(|| hooks::read(args, known.and_then(|t| t.hook)));
        let mut task = Schedule {
            hook: hook.transpose()?,
            aim,
            thread,
            joins: args.on("joins"),
            id: old.clone().map_or_else(crate::auth::new_id, Ok)?,
            name: args.need("name")?.to_owned(),
            project: args.some("project"),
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
            when,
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
                let ran = self.run_now(args.need("id")?)?;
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
                    if task.on || task.next.is_some() || task.when == When::Called {
                        Ok(())
                    } else {
                        fail("Its moment has passed. Edit it to run again.")
                    }
                })?;
                Ok(done("Saved"))
            }
            "rotate" => self.rotate(args.need("id")?),
            "delete" => {
                self.with_schedules(|all| {
                    all.retain(|t| t.id != args.get("id"));
                    Ok(())
                })?;
                self.forget_hook(args.get("id"))?;
                Ok(go("schedules"))
            }
            _ => unknown(),
        }
    }
}
