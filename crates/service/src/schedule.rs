use std::sync::Arc;

use jiff::civil::{Date, DateTime, Time};
use jiff::{Timestamp, ToSpan as _, Zoned};
use serde::{Deserialize, Serialize};
use shed_ui_core::call::StartThread;
use shed_ui_core::{Access, Reply};

use crate::db::Held;
use crate::hooks::Hook;
use crate::hub::{Hub, Seat};
use crate::{Error, fail};

/// When a task runs, in this computer's time zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "when", rename_all = "snake_case")]
pub enum When {
    Every { minutes: i64 },
    On { time: String, days: Vec<i8> },
    Once { at: String },
    Called,
}

/// Which thread a task's prompt goes to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Aim {
    #[default]
    New,
    One,
    Fresh,
}

/// How the last run went.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ran {
    pub at: u64,
    pub thread: Option<String>,
    pub run: Option<String>,
    pub error: Option<String>,
}

/// A prompt or a workflow that starts by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    pub id: String,
    pub name: String,
    /// None: every run gets a folder of its own.
    pub project: Option<String>,
    pub prompt: String,
    pub workflow: Option<String>,
    pub agent: Option<String>,
    pub access: Access,
    pub worktree: bool,
    #[serde(default)]
    pub aim: Aim,
    /// The one thread it goes to, once there is one.
    #[serde(default)]
    pub thread: Option<String>,
    /// Its prompt joins a running turn instead of waiting.
    #[serde(default)]
    pub joins: bool,
    pub when: When,
    #[serde(default)]
    pub hook: Option<Hook>,
    pub on: bool,
    pub next: Option<u64>,
    pub ran: Vec<Ran>,
}

fn clock(text: &str) -> Result<Time, Error> {
    let mut parts = text.split(':').map(|n| n.trim().parse::<i8>().ok());
    let time = match (parts.next(), parts.next(), parts.next()) {
        (Some(Some(hour)), Some(Some(minute)), None) => Time::new(hour, minute, 0, 0).ok(),
        _ => None,
    };
    time.ok_or_else(|| Error("Write the time as HH:MM, such as 09:30".into()))
}

fn moment(text: &str) -> Result<DateTime, Error> {
    let bad = || Error("Write the moment as YYYY-MM-DD HH:MM".into());
    let (date, time) = text.trim().split_once(' ').ok_or_else(bad)?;
    let date: Date = date.parse().map_err(|_| bad())?;
    Ok(date.to_datetime(clock(time)?))
}

impl When {
    /// The first time after `now`; none when there is none left.
    pub fn after(&self, now: &Zoned) -> Result<Option<Zoned>, Error> {
        let zone = |at: DateTime| at.to_zoned(now.time_zone().clone()).map_err(|e| Error(e.to_string()));
        match self {
            Self::Every { minutes } if *minutes >= 1 => now
                .checked_add((*minutes).minutes())
                .map(Some)
                .map_err(|e| Error(e.to_string())),
            Self::Called => Ok(None),
            Self::Every { .. } => fail("A task runs at most once a minute"),
            Self::On { time, days } => {
                let time = clock(time)?;
                for ahead in 0..=7_i64 {
                    let Ok(date) = now.date().checked_add(ahead.days()) else {
                        break;
                    };
                    let at = zone(date.to_datetime(time))?;
                    if days.contains(&date.weekday().to_monday_one_offset()) && at > *now {
                        return Ok(Some(at));
                    }
                }
                fail("Pick at least one day")
            }
            Self::Once { at } => Ok(Some(zone(moment(at)?)?).filter(|at| at > now)),
        }
    }

    pub fn words(&self) -> String {
        match self {
            Self::Every { minutes: 1 } => "Every minute".into(),
            Self::Every { minutes } if minutes % 60 == 0 => match minutes / 60 {
                1 => "Every hour".into(),
                hours => format!("Every {hours} hours"),
            },
            Self::Every { minutes } => format!("Every {minutes} minutes"),
            Self::On { time, days } => {
                let names = [
                    "Mondays",
                    "Tuesdays",
                    "Wednesdays",
                    "Thursdays",
                    "Fridays",
                    "Saturdays",
                    "Sundays",
                ];
                match days.as_slice() {
                    [1, 2, 3, 4, 5, 6, 7] => format!("Every day at {time}"),
                    [1, 2, 3, 4, 5] => format!("On weekdays at {time}"),
                    days => {
                        let on = days
                            .iter()
                            .filter_map(|d| names.get(usize::try_from(*d).ok()?.checked_sub(1)?));
                        format!("{} at {time}", on.copied().collect::<Vec<_>>().join(", "))
                    }
                }
            }
            Self::Once { at } => format!("Once, on {at}"),
            Self::Called => "When another program calls".into(),
        }
    }
}

fn unix(at: &Zoned) -> u64 {
    u64::try_from(at.timestamp().as_second()).unwrap_or(0)
}

impl Schedule {
    /// Set when it runs next, seen from `now` in seconds since 1970.
    pub fn plan(&mut self, now: u64) -> Result<(), Error> {
        let stamp = Timestamp::from_second(i64::try_from(now).unwrap_or(0)).map_err(|e| Error(e.to_string()))?;
        let next = self.when.after(&stamp.to_zoned(jiff::tz::TimeZone::system()))?;
        self.next = next.as_ref().map(unix);
        self.on = self.on && (self.next.is_some() || self.when == When::Called);
        Ok(())
    }
}

impl Hub {
    pub fn schedules(&self) -> Vec<Schedule> {
        self.world().db.get("schedules").ok().flatten().unwrap_or_default()
    }

    /// Change the saved tasks as one step.
    pub fn with_schedules<T>(&self, change: impl FnOnce(&mut Vec<Schedule>) -> Result<T, Error>) -> Result<T, Error> {
        let world = self.world();
        let mut all: Vec<Schedule> = world.db.get("schedules")?.unwrap_or_default();
        let out = change(&mut all)?;
        world.db.set("schedules", &all)?;
        Ok(out)
    }

    /// Start every task that is due and whose last thread is no longer working.
    pub fn run_due(self: &Arc<Self>, now: u64) {
        for task in self.schedules() {
            if !task.on || task.next.is_none_or(|at| at > now) {
                continue;
            }
            let ran = task.ran.first().and_then(|r| r.thread.as_ref());
            let last = task.thread.as_ref().or(ran).filter(|_| !task.joins);
            if last.is_some_and(|id| self.world().thread(id).is_ok_and(|t| t.status.busy())) {
                continue;
            }
            self.run_task(&task.id, now, None).ok();
        }
        self.run_gathered(now);
        self.step_runs();
        self.mind_flows(now);
    }

    /// Start a task because its time has come, or with the prompt a hook or a person gives it.
    pub fn run_task(self: &Arc<Self>, id: &str, now: u64, prompt: Option<String>) -> Result<Ran, Error> {
        let mut task = self.with_schedules(|all| {
            let Some(task) = all.iter_mut().find(|t| t.id == id) else {
                return fail("That task is gone");
            };
            if prompt.is_none() {
                task.plan(now)?;
            }
            Ok(task.clone())
        })?;
        task.prompt = prompt.unwrap_or(task.prompt);
        let ran = match self.launch(&task) {
            Ok((thread, run)) => Ran {
                at: now,
                thread,
                run,
                error: None,
            },
            Err(e) => Ran {
                at: now,
                error: Some(e.0),
                ..Ran::default()
            },
        };
        self.with_schedules(|all| {
            if let Some(task) = all.iter_mut().find(|t| t.id == id) {
                task.ran.insert(0, ran.clone());
                task.ran.truncate(20);
            }
            Ok(())
        })?;
        Ok(ran)
    }

    fn come_back(self: &Arc<Self>, task: &Schedule, id: &str) -> Result<(), Error> {
        let thread = self.world().thread(id)?.clone();
        if let Some(moved) = &thread.moved {
            self.unbind(id)?;
            return fail(format!("Its thread moved to {}. Make this task there", moved.name));
        }
        if thread.archived {
            return fail("Its thread is archived. Bring it back, and settle it to have it out of the way");
        }
        let busy = thread.status.busy();
        if task.aim == Aim::Fresh && !busy {
            self.clear(id)?;
        }
        let prompt = Held {
            text: task.prompt.clone(),
            ..Held::default()
        };
        self.send_call(id, prompt, task.joins)?;
        if !busy {
            self.edit(id, |r| r.quiet = true)?;
        }
        Ok(())
    }

    /// Turn off the tasks that go to a thread which is about to go.
    pub fn unbind(&self, thread: &str) -> Result<(), Error> {
        self.with_schedules(|all| {
            let own = all.iter_mut().filter(|t| t.thread.as_deref() == Some(thread));
            own.for_each(|t| (t.on, t.thread) = (false, None));
            Ok(())
        })
    }

    fn launch(self: &Arc<Self>, task: &Schedule) -> Result<(Option<String>, Option<String>), Error> {
        if let Some(workflow) = &task.workflow {
            return Ok((None, Some(self.start_run(workflow)?)));
        }
        if let Some(thread) = &task.thread {
            self.come_back(task, thread)?;
            return Ok((Some(thread.clone()), None));
        }
        let known = |id: &String| self.world().project(id).cloned();
        let project = task.project.as_ref().map(known).transpose()?;
        let base = self.starting(project.as_ref())?;
        let own = task.agent.as_ref().is_some_and(|a| *a != base.agent);
        let start = StartThread {
            text: task.prompt.clone(),
            agent: task.agent.clone().unwrap_or(base.agent),
            model: base.model.filter(|_| !own),
            effort: base.effort.filter(|_| !own),
            access: task.access,
            worktree: task.worktree,
            project: base.project,
            ..StartThread::default()
        };
        match self.start_on(start, Seat::New)? {
            Reply::Thread { thread } => {
                self.edit(&thread.id, |r| {
                    task.name.clone_into(&mut r.thread.title);
                    r.quiet = true;
                })?;
                if task.aim != Aim::New {
                    self.with_schedules(|all| {
                        let own = all.iter_mut().filter(|t| t.id == task.id);
                        own.for_each(|t| t.thread = Some(thread.id.clone()));
                        Ok(())
                    })?;
                }
                Ok((Some(thread.id), None))
            }
            _ => fail("The thread did not start"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(when: &When, now: &str) -> String {
        let now: Zoned = now.parse().unwrap();
        when.after(&now)
            .unwrap()
            .map_or_else(|| "never".into(), |z| z.strftime("%F %H:%M %a").to_string())
    }

    #[test]
    fn tasks_come_due_at_their_own_time_and_days() {
        let friday = "2030-03-01T10:00:00+07:00[Asia/Bangkok]";
        let on = |time: &str, days: &[i8]| When::On {
            time: time.into(),
            days: days.to_vec(),
        };
        assert_eq!(next(&When::Every { minutes: 90 }, friday), "2030-03-01 11:30 Fri");
        assert_eq!(next(&on("09:00", &[1, 2, 3, 4, 5]), friday), "2030-03-04 09:00 Mon");
        assert_eq!(next(&on("10:30", &[5]), friday), "2030-03-01 10:30 Fri");
        assert_eq!(next(&on("10:00", &[5]), friday), "2030-03-08 10:00 Fri");
        let once = |at: &str| When::Once { at: at.into() };
        assert_eq!(next(&once("2030-03-02 08:15"), friday), "2030-03-02 08:15 Sat");
        assert_eq!(next(&once("2030-02-02 08:15"), friday), "never");
    }

    #[test]
    fn a_task_that_could_never_run_or_reads_wrong_is_refused() {
        let now: Zoned = "2030-03-01T10:00:00+07:00[Asia/Bangkok]".parse().unwrap();
        let time = |time: &str, days: Vec<i8>| When::On {
            time: time.into(),
            days,
        };
        for bad in [
            When::Every { minutes: 0 },
            time("25:00", vec![1]),
            time("9", vec![1]),
            time("09:00", vec![]),
            When::Once { at: "tomorrow".into() },
        ] {
            assert!(bad.after(&now).is_err(), "{bad:?}");
        }
        assert_eq!(When::Every { minutes: 120 }.words(), "Every 2 hours");
        assert_eq!(time("09:00", vec![1, 3]).words(), "Mondays, Wednesdays at 09:00");
    }
}
