use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use shed_ui_core::call::StartThread;
use shed_ui_core::{Agent, Body, Reply, Status, Thread, ThreadCall};

use super::{Tool, flag, text};
use crate::hub::{Hub, Seat};
use crate::{Error, fail};

const PATIENCE: Duration = Duration::from_mins(20);
const LOOK: Duration = Duration::from_secs(5);
const AT_ONCE: usize = 8;
const APART: &str = "Another computer started this thread over a link without full access, so it only changes threads of \
                     that link";

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "delegate",
        about: "Give a piece of work to another agent and get its answer. It knows nothing of this conversation, so \
                say everything it needs. It works in this folder, or in a worktree of its own from the last commit. \
                The person sees it beside this thread and approves its requests there. For work in parallel, set \
                wait to false and call thread_read later.",
        takes: || {
            let wait = json!({"type": "boolean", "description": "Wait for the answer. True when left out"});
            starts("wait", &wait)
        },
        needs: &["prompt"],
        run: delegate,
    },
    Tool {
        name: "thread_start",
        about: "Start a separate thread that the person goes on with. Only when the person asks for a new thread; \
                use delegate for your own work.",
        takes: || {
            let project = json!({"type": "string", "description": "Name or id. This project when left out"});
            starts("project", &project)
        },
        needs: &["prompt"],
        run: start,
    },
    Tool {
        name: "threads",
        about: "List the projects, the agents with their models, and the threads, the newest first.",
        takes: || json!({"query": {"type": "string", "description": "Words from a thread's title"}}),
        needs: &[],
        run: list,
    },
    Tool {
        name: "thread_read",
        about: "How a thread stands, its last answer, and a file with the whole conversation.",
        takes: || {
            json!({"thread": {"type": "string", "description": "Its id"},
                "wait": {"type": "boolean", "description": "Wait until it is done first"}})
        },
        needs: &["thread"],
        run: read,
    },
    Tool {
        name: "thread_send",
        about: "Send a message to another thread. It waits its turn when that agent is working.",
        takes: || {
            json!({"thread": {"type": "string", "description": "Its id"}, "text": {"type": "string"},
                "wait": {"type": "boolean", "description": "Wait for the answer"}})
        },
        needs: &["thread", "text"],
        run: send,
    },
    Tool {
        name: "thread_stop",
        about: "Stop the agent of another thread.",
        takes: || json!({"thread": {"type": "string", "description": "Its id"}}),
        needs: &["thread"],
        run: |hub, own, given| {
            let thread = hub.reach(own, text(given, "thread"))?;
            hub.stop(&thread.id)?;
            Ok("Stopped".into())
        },
    },
    Tool {
        name: "thread_change",
        about: "Rename a thread, settle it when its work is done, or list it in a group with others that share its goal. \
                This thread when none is given.",
        takes: || {
            json!({"thread": {"type": "string", "description": "Its id"}, "title": {"type": "string"},
                "settled": {"type": "boolean"},
                "group": {"type": "string", "description": "The group's name; threads lists them. Empty: in no group"}})
        },
        needs: &[],
        run: change,
    },
];

fn starts(own: &str, about: &Value) -> Value {
    json!({
        "prompt": {"type": "string"},
        "title": {"type": "string", "description": "A few words"},
        "agent": {"type": "string", "description": "Such as claude or codex. The same as yours when left out"},
        "model": {"type": "string", "description": "A model of that agent; threads lists them"},
        "worktree": {"type": "boolean", "description": "In a git worktree of its own"},
        "review": {"type": "boolean", "description": "True when it only reads and judges work. The person sees that"},
        own: about,
    })
}

/// The agent and model that some words name, `own` before the others.
pub fn pick<'a>(
    agents: &'a [Agent],
    own: &str,
    agent: &str,
    model: &str,
) -> Result<(&'a Agent, Option<String>), Error> {
    let same = |a: &str, b: &str| a.to_lowercase().contains(&b.to_lowercase());
    let of = |a: &Agent| {
        let exact = a.models.iter().find(|m| m.id == model);
        let close = || a.models.iter().find(|m| same(&m.id, model) || same(&m.name, model));
        exact.or_else(close).map(|m| m.id.clone())
    };
    let mut fits: Vec<&Agent> = agents.iter().filter(|a| a.installed).collect();
    fits.sort_by_key(|a| a.id != own);
    if !agent.is_empty() {
        fits.retain(|a| same(&a.id, agent) || same(&a.name, agent));
    } else if model.is_empty() {
        fits.truncate(1);
    }
    let found = match model {
        "" => fits.first().map(|a| (*a, None)),
        _ => fits.iter().find_map(|a| of(a).map(|m| (*a, Some(m)))),
    };
    found.ok_or_else(|| Error("There is no such agent or model. Call threads to see them".into()))
}

fn delegate(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let running = hub.tasks(own).into_iter().filter(|t| t.status.busy()).count();
    if running >= AT_ONCE {
        return fail(format!("{running} agents already work for you. Wait for one first"));
    }
    let seat = if flag(given, "worktree") == Some(true) {
        Seat::New
    } else {
        Seat::Beside(own.to_owned())
    };
    let thread = hub.begin_for(own, given, None, seat)?;
    if flag(given, "wait") == Some(false) {
        return Ok(format!("Started as thread {}", thread.id));
    }
    hub.told_when_done(own, &thread.id)
}

fn start(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let wanted = text(given, "project").to_lowercase();
    let project = {
        let world = hub.world();
        let known = |p: &&shed_ui_core::Project| p.id == wanted || p.name.to_lowercase() == wanted;
        let found = world.projects.iter().find(known).map(|p| p.id.clone());
        match found {
            Some(id) => id,
            None if wanted.is_empty() => world.thread(own)?.project.clone().unwrap_or_default(),
            None => return fail("There is no such project. Call threads to see them"),
        }
    };
    let thread = hub.begin_for(own, given, Some(&project), Seat::New)?;
    Ok(format!("Started as thread {}", thread.id))
}

fn list(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let world = hub.world();
    let query = text(given, "query").to_lowercase();
    let mut out = String::from("Projects:\n");
    for project in &world.projects {
        writeln!(out, "- {}: {}", project.name, project.path)?;
    }
    out.push_str("\nAgents:\n");
    for agent in world.agents.iter().filter(|a| a.installed) {
        let models: Vec<&str> = agent.models.iter().map(|m| m.id.as_str()).collect();
        writeln!(out, "- {}: {}", agent.id, models.join(", "))?;
    }
    out.push_str("\nThreads:\n");
    let mut threads: Vec<&Thread> = world.threads.values().map(|l| &l.record.thread).collect();
    threads.retain(|t| !t.archived && t.title.to_lowercase().contains(&query));
    threads.sort_by_key(|t| std::cmp::Reverse(t.updated));
    for thread in threads.into_iter().take(40) {
        let mark = if thread.id == own { ", this one" } else { "" };
        let state = state(thread);
        let group = thread.group.as_ref().map_or_default(|g| format!(", in group {g}"));
        writeln!(
            out,
            "- {}: {} ({state}, {}{group}{mark})",
            thread.id, thread.title, thread.cwd
        )?;
    }
    Ok(out)
}

/// How a thread stands, in words.
pub const fn state(thread: &Thread) -> &'static str {
    match thread.status {
        Status::Idle if thread.settled => "settled",
        Status::Idle => "done",
        Status::Starting => "starting",
        Status::Working => "working",
        Status::Approval => "waits for the person",
        Status::Failed => "failed",
    }
}

fn read(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let id = text(given, "thread");
    if id != own && flag(given, "wait") == Some(true) {
        return hub.told_when_done(own, id);
    }
    hub.told_of(id)
}

fn send(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let thread = hub.reach(own, text(given, "thread"))?;
    hub.send_itself(&thread.id, text(given, "text"))?;
    if flag(given, "wait") == Some(true) {
        return hub.told_when_done(own, &thread.id);
    }
    Ok("Sent".into())
}

fn change(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let thread = match text(given, "thread") {
        "" => own.to_owned(),
        id if hub.kin(own, id)? => id.to_owned(),
        _ => return fail(APART),
    };
    let title = text(given, "title").to_owned();
    if !title.is_empty() {
        let thread = thread.clone();
        hub.call(ThreadCall::Rename { thread, title }, "")?;
    }
    if let Some(group) = given.get("group").and_then(Value::as_str) {
        hub.group_up(std::slice::from_ref(&thread), Some(group).filter(|g| !g.is_empty()))?;
    }
    if let Some(settled) = flag(given, "settled") {
        hub.call(ThreadCall::Settle { thread, settled }, "")?;
    }
    Ok("Changed".into())
}

impl Hub {
    fn kin(&self, own: &str, id: &str) -> Result<bool, Error> {
        let by = |id: &str| self.world().live(id).map(|l| l.record.by.clone());
        Ok(by(own)? == by(id)? || !self.bounded(own))
    }

    pub(super) fn reach(&self, own: &str, id: &str) -> Result<Thread, Error> {
        let kin = self.kin(own, id)?;
        let world = self.world();
        let (own, other) = (world.thread(own)?, world.thread(id)?);
        if own.id == other.id {
            return fail("That is this thread");
        }
        if !kin {
            return fail(APART);
        }
        if other.access > own.access {
            return fail("That thread may act without asking and this one may not, so only the person can direct it");
        }
        Ok(other.clone())
    }

    /// The threads an agent handed work to.
    pub fn tasks(&self, own: &str) -> Vec<Thread> {
        let world = self.world();
        let threads = world.threads.values().map(|l| &l.record.thread);
        let mine = threads.filter(|t| t.task && t.parent.as_deref() == Some(own));
        mine.cloned().collect()
    }

    fn begin_for(
        self: &Arc<Self>,
        own: &str,
        given: &Value,
        project: Option<&str>,
        seat: Seat,
    ) -> Result<Thread, Error> {
        let (title, task) = (text(given, "title"), project.is_none());
        let (start, mode, by) = {
            let world = self.world();
            let record = &world
                .threads
                .get(own)
                .ok_or_else(|| Error("This thread is gone".into()))?
                .record;
            let me = &record.thread;
            if me.task {
                return fail("You already work for another agent. Do this yourself");
            }
            let (agent, model) = pick(&world.agents, &me.agent, text(given, "agent"), text(given, "model"))?;
            let same = agent.id == me.agent;
            let project = project.map(str::to_owned).or_else(|| me.project.clone());
            let project = project.filter(|p| !p.is_empty());
            let here = project == me.project;
            let start = StartThread {
                project,
                text: text(given, "prompt").to_owned(),
                agent: agent.id.clone(),
                effort: me.effort.clone().filter(|_| same && model.is_none()),
                model: model.or_else(|| me.model.clone().filter(|_| same)),
                access: me.access,
                worktree: flag(given, "worktree") == Some(true),
                base: me.branch.clone().filter(|_| here),
                group: me.group.clone().filter(|_| !task),
                ..StartThread::default()
            };
            (start, record.mode.clone().filter(|_| same), record.by.clone())
        };
        let reply = self.launch_with(start, seat, |record| {
            if !title.is_empty() {
                title.clone_into(&mut record.thread.title);
            }
            (record.mode, record.by) = (mode, by);
            record.review = flag(given, "review") == Some(true);
            record.thread.task = task;
            record.thread.parent = task.then(|| own.to_owned());
        })?;
        match reply {
            Reply::Thread { thread } => Ok(*thread),
            _ => fail("The thread did not start"),
        }
    }

    /// Whether its agent works or a message waits for it.
    pub fn working(&self, id: &str) -> Result<bool, Error> {
        let mut world = self.world();
        let live = world.live(id)?;
        let waits = live.record.goes_on().is_some();
        Ok(live.record.thread.status.busy() || waits)
    }

    fn told_when_done(&self, own: &str, id: &str) -> Result<String, Error> {
        let mut events = self.listen();
        let until = Instant::now() + PATIENCE;
        while self.working(id)? {
            if !self.world().thread(own)?.status.busy() {
                return fail("The person stopped this turn");
            }
            if Instant::now() > until {
                return Ok(format!(
                    "Thread {id} still works. Call thread_read with wait to go on waiting"
                ));
            }
            let next = async { tokio::time::timeout(LOOK, events.recv()).await };
            tokio::runtime::Handle::current().block_on(next).ok();
        }
        self.world()
            .edit(id, &|e| self.emit(e), |r| r.thread.unread &= !r.thread.task)?;
        self.told_of(id)
    }

    fn told_of(&self, id: &str) -> Result<String, Error> {
        let (thread, path) = self.written(id)?;
        let last = {
            let mut world = self.world();
            let items = &world.fold(id)?.items;
            let said = |b: &Body| {
                if let Body::Assistant { text } = b {
                    Some(text.clone())
                } else {
                    None
                }
            };
            items.iter().rev().find_map(|i| said(&i.body)).unwrap_or_default()
        };
        let mut out = format!(
            "Thread {id} \"{}\": {}\nFolder: {}\n",
            thread.title,
            state(&thread),
            thread.cwd
        );
        if let Some(branch) = &thread.branch {
            writeln!(out, "Branch: {branch}")?;
        }
        writeln!(out, "Whole conversation: {}", path.display())?;
        if let Some(why) = &thread.error {
            writeln!(out, "It failed: {why}")?;
        }
        write!(out, "\nIts last answer:\n\n{last}")?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shed_ui_core::Named;

    #[test]
    fn a_model_finds_its_agent_and_the_own_agent_comes_first() {
        let agent = |id: &str, models: &[&str]| Agent {
            id: id.into(),
            name: id.into(),
            installed: true,
            models: models
                .iter()
                .map(|m| Named {
                    id: (*m).into(),
                    name: (*m).into(),
                })
                .collect(),
            ..Agent::default()
        };
        let all = [
            agent("codex-acp", &["gpt-6", "opus"]),
            agent("claude-acp", &["opus-5", "opus"]),
        ];
        let found = |agent: &str, model: &str| {
            pick(&all, "claude-acp", agent, model)
                .map(|(a, m)| (a.id.clone(), m))
                .ok()
        };
        let of = |agent: &str, model: Option<&str>| Some((agent.to_owned(), model.map(str::to_owned)));
        assert_eq!(found("", ""), of("claude-acp", None));
        assert_eq!(found("", "opus"), of("claude-acp", Some("opus")));
        assert_eq!(found("Codex", "opus"), of("codex-acp", Some("opus")));
        assert_eq!(found("", "GPT"), of("codex-acp", Some("gpt-6")));
        assert_eq!(found("claude", "gpt"), None);
    }
}
