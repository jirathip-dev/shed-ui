use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use shed_ui_core::call::StartThread;
use shed_ui_core::shelf::group_name;
use shed_ui_core::{Access, Agent, Body, Reply, Stand, Thread};

use super::mcp::awaited;
use super::{Tool, flag, text};
use crate::calls::Since;
use crate::db::{Held, Record, new_key};
use crate::hub::{Hub, Seat, World};
use crate::{Error, fail};

const PATIENCE: Duration = Duration::from_mins(20);
const LOOK: Duration = Duration::from_secs(5);
const AT_ONCE: usize = 8;
const APART: &str = "Another computer started this thread over a link without full access, so it only changes threads of \
                     that link";

const TOLD: &str = "You are told here when it is done, fails or needs the person";

type May<'a> = &'a dyn Fn(&World, &[String]) -> Result<(), Error>;

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "delegate",
        about: "Give a piece of work to another agent and get its answer. It knows nothing of this conversation, so \
                say everything it needs. It works in this folder, or in a worktree of its own from the last commit. \
                The person sees it beside this thread and approves its requests there. For work in parallel, set \
                wait to false. You are told here when it is done, fails or needs the person, so go on with other work or \
                end your turn, and do not ask again and again. At most eight can start to work for one thread at once; \
                what already waited for its turn or for a usage limit goes on beside them.",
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
        about: "Send a message to another thread. While that agent works it waits, and then arrives together with \
                what else waits there from agents. The answer says how many of yours wait.",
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
            let id = text(given, "thread");
            hub.world().hush(own, id)?;
            let left = hub.stop_when(id, &|world, id| world.reach(own, id).map(drop))?;
            Ok(stopped(left))
        },
    },
    Tool {
        name: "thread_change",
        about: "Rename a thread, settle it when its work is done, or list threads in a group with others that share \
                their goal, also across projects. This thread when none is given. A new name makes a new group.",
        takes: changes,
        needs: &[],
        run: change,
    },
];

/// What a tool says after it stopped a thread, of whose helpers this many go on.
pub fn stopped(left: usize) -> String {
    match left {
        0 => "Stopped".into(),
        1 => "Stopped, but one of its helpers goes on: you may not direct that one".into(),
        n => format!("Stopped, but {n} of its helpers go on: you may not direct those"),
    }
}

/// The parameters for changing threads.
pub fn changes() -> Value {
    json!({"thread": {"type": "string", "description": "Its id"},
                "threads": {"type": "array", "items": {"type": "string"}, "maxItems": 100,
                    "description": "Several ids at once, for group and settled"},
                "title": {"type": "string"}, "settled": {"type": "boolean"},
                "group": {"type": "string", "description": "The group's name; threads lists them. Empty: in no group"},
                "rename_group": {"type": "string", "description":
                    "A group there is, that is called what group says from now on. Give no thread then"}})
}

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
    let seat = if flag(given, "worktree") == Some(true) {
        Seat::New
    } else {
        Seat::Beside(own.to_owned())
    };
    let thread = hub.begin_for(own, given, None, seat)?;
    if flag(given, "wait") == Some(false) {
        return Ok(format!("{TOLD}. Started as thread {}", thread.id));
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
    let mut records: Vec<&Record> = world.threads.values().map(|l| &l.record).collect();
    records.retain(|r| !r.thread.archived && r.thread.title.to_lowercase().contains(&query));
    records.sort_by_key(|r| std::cmp::Reverse(r.thread.updated));
    for record in records.into_iter().take(40) {
        let thread = &record.thread;
        let mark = if thread.id == own { ", this one" } else { "" };
        let state = state(record);
        let group = thread.group.as_ref().map_or_default(|g| format!(", in group {g}"));
        writeln!(
            out,
            "- {}: {} ({state}, {}{group}{mark})",
            thread.id, thread.title, thread.cwd
        )?;
    }
    Ok(out)
}

/// How a thread stands, in one word for agents and programs.
pub fn state(record: &Record) -> &'static str {
    match record.outlook() {
        Stand::NeedsYou => "waits for the person",
        Stand::Failed => "failed",
        Stand::Starting => "starting",
        Stand::Stopped => "stopped",
        Stand::Done if record.thread.settled => "settled",
        Stand::Done => "done",
        _ => "working",
    }
}

fn read(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let id = text(given, "thread");
    if id != own && flag(given, "wait") == Some(true) {
        return hub.told_when_done(own, id);
    }
    hub.told_of(own, id, awaited())
}

fn sent(waiting: usize) -> String {
    match waiting {
        0 => "Sent".into(),
        1 => "Sent. It waits there until that agent can read it".into(),
        n => format!("Sent. {n} messages of yours wait there now"),
    }
}

fn send(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    let (id, prompt) = (
        text(given, "thread"),
        Held::new(text(given, "text").to_owned(), Vec::new()).sent_by(Held::agent_of(own)),
    );
    let since = hub.world().live(own)?.since();
    hub.accept_itself(id, prompt, |world| {
        world.still(own, since)?;
        world.reach(own, id)?;
        world.has_room(id)
    })?;
    if flag(given, "wait") == Some(true) {
        return hub.told_when_done(own, id);
    }
    Ok(sent(hub.world().waiting_of(id, &Held::agent_of(own))))
}

fn meant(own: &str, given: &Value) -> Vec<String> {
    let many = given.get("threads").and_then(Value::as_array).into_iter().flatten();
    let one = Some(text(given, "thread")).filter(|t| !t.is_empty());
    let mut seen = BTreeSet::new();
    let given = many.filter_map(Value::as_str).chain(one).filter(|id| seen.insert(*id));
    let mut ids: Vec<String> = given.map(str::to_owned).collect();
    if ids.is_empty() {
        ids.push(own.to_owned());
    }
    ids
}

fn rename_group(hub: &Hub, given: &Value, may: May<'_>) -> Result<String, Error> {
    let (from, to) = (text(given, "rename_group"), text(given, "group"));
    let from = group_name(from).unwrap_or_default();
    if to.is_empty() || !text(given, "thread").is_empty() || given.get("threads").is_some() {
        return fail("Give the new name as group, and no thread");
    }
    let may = |world: &World, ids: &[String]| match ids {
        [] => fail("There is no such group. Call threads to see them"),
        _ => may(world, ids),
    };
    hub.world().regroup(&from, Some(to), may, &|e| hub.emit(e))?;
    Ok(format!("{from} is called {to} now"))
}

fn change(hub: &Arc<Hub>, own: &str, given: &Value) -> Result<String, Error> {
    change_when(hub, own, given, &|world, ids| world.kin(own, ids))
}

/// Rename, group or settle the threads that are named, or `own` when none is, if `may` allows it for all of them.
pub fn change_when(hub: &Hub, own: &str, given: &Value, may: May<'_>) -> Result<String, Error> {
    if !text(given, "rename_group").is_empty() {
        return rename_group(hub, given, may);
    }
    let (ids, title, emit) = (meant(own, given), text(given, "title"), |e| hub.emit(e));
    if !title.is_empty() && ids.len() > 1 {
        return fail("Only one thread at a time gets a title");
    }
    let mut world = hub.world();
    may(&world, &ids)?;
    if let Some(id) = ids.first().filter(|_| !title.is_empty()) {
        world.rename(id, title, &emit)?;
    }
    if let Some(group) = given.get("group").and_then(Value::as_str) {
        world.group_up(&ids, Some(group.trim()).filter(|g| !g.is_empty()), &emit)?;
    }
    if let Some(settled) = flag(given, "settled") {
        for id in &ids {
            world.put_away(id, settled, &emit)?;
        }
    }
    Ok("Changed".into())
}

impl World {
    fn kin(&self, own: &str, ids: &[String]) -> Result<(), Error> {
        let by = |id: &str| {
            let known = self.thread(id).map(|_| self.threads.get(id));
            known.map(|l| l.and_then(|l| l.record.by.as_deref()))
        };
        let (mine, mut apart) = (by(own)?, false);
        for id in ids {
            apart |= by(id)? != mine;
        }
        if apart && self.bounded(own) {
            fail(APART)
        } else {
            Ok(())
        }
    }

    /// Another thread that the agent of `own` may direct, or why not. What it then does to it goes under the same lock.
    pub fn reach(&self, own: &str, id: &str) -> Result<&Thread, Error> {
        self.kin(own, &[id.to_owned()])?;
        let (own, other) = (self.thread(own)?, self.thread(id)?);
        if own.id == other.id {
            return fail("That is this thread");
        }
        if other.access > own.access {
            return fail("That thread may act without asking and this one may not, so only the person can direct it");
        }
        Ok(other)
    }

    /// The threads an agent handed work to.
    pub fn tasks(&self, own: &str) -> Vec<Thread> {
        let threads = self.threads.values().map(|l| &l.record.thread);
        let mine = threads.filter(|t| t.task && t.parent.as_deref() == Some(own));
        mine.cloned().collect()
    }

    /// Whether the agent of a thread may start another one now, as a helper when it is a `task`.
    pub fn may_begin(&self, own: &str, access: Access, task: bool, since: Since) -> Result<(), Error> {
        self.still(own, since)?;
        if self.thread(own)?.access < access {
            return fail("The person changed what this thread may do. Try again");
        }
        if task { self.room_under(own) } else { Ok(()) }
    }

    /// Whether one more agent may work for a thread.
    pub fn room_under(&self, above: &str) -> Result<(), Error> {
        let here = self.tasks(above).into_iter().filter(|t| t.status.busy()).count();
        let running = here + self.thread(above)?.helpers.iter().filter(|h| h.runs()).count();
        if running >= AT_ONCE {
            return fail(format!(
                "{running} agents already work for one thread. Wait for one first"
            ));
        }
        Ok(())
    }

    /// Whether a message may start the agent of this thread, as one more that works for the same thread.
    pub fn has_room(&self, id: &str) -> Result<(), Error> {
        let thread = self.thread(id)?;
        let above = thread.parent.as_ref().filter(|_| thread.task && !thread.status.busy());
        above.map_or(Ok(()), |above| self.room_under(above))
    }
}

impl Hub {
    /// The same as [`World::tasks`].
    pub fn tasks(&self, own: &str) -> Vec<Thread> {
        self.world().tasks(own)
    }

    fn begin_for(
        self: &Arc<Self>,
        own: &str,
        given: &Value,
        project: Option<&str>,
        seat: Seat,
    ) -> Result<Thread, Error> {
        let (title, task) = (text(given, "title"), project.is_none());
        let (start, mode, by, since) = {
            let world = self.world();
            let live = world.threads.get(own);
            let live = live.ok_or_else(|| Error("This thread is gone".into()))?;
            let (record, since) = (&live.record, live.since());
            world.still(own, since)?;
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
            (start, record.mode.clone().filter(|_| same), record.by.clone(), since)
        };
        let access = start.access;
        let may = |world: &World| world.may_begin(own, access, task, since);
        let change = |record: &mut Record| {
            if !title.is_empty() {
                title.clone_into(&mut record.thread.title);
            }
            (record.mode, record.by) = (mode, by);
            record.review = flag(given, "review") == Some(true);
            record.thread.task = task;
            record.thread.parent = task.then(|| own.to_owned());
            record.ties.handed = new_key();
        };
        match self.launch_when(start, seat, Some(Held::agent_of(own)), change, may)? {
            Reply::Thread { thread } => Ok(*thread),
            _ => fail("The thread did not start"),
        }
    }

    /// Whether its agent works, or goes on by itself with a message or after a usage limit.
    pub fn working(&self, id: &str) -> Result<bool, Error> {
        let mut world = self.world();
        let record = &world.live(id)?.record;
        let stand = record.outlook();
        Ok(record.thread.status.busy() || !(stand.over() || stand == Stand::NeedsYou))
    }

    fn told_when_done(&self, own: &str, id: &str) -> Result<String, Error> {
        let mut events = self.listen();
        let until = Instant::now() + PATIENCE;
        let since = self.world().live(own)?.since();
        let hears = || {
            let world = self.world();
            world.still(own, since)?;
            if awaited() && world.thread(own)?.status.busy() {
                Ok(())
            } else {
                fail("The turn that asked for this is over, or its agent waits no longer")
            }
        };
        while self.working(id)? {
            hears()?;
            if Instant::now() > until {
                let ours = self.world().tasks(own).iter().any(|t| t.id == id);
                let or = if ours {
                    ", or end your turn: you are told here when it is done"
                } else {
                    ""
                };
                return Ok(format!(
                    "Thread {id} still works. Call thread_read with wait to go on waiting{or}"
                ));
            }
            let next = async { tokio::time::timeout(LOOK, events.recv()).await };
            tokio::runtime::Handle::current().block_on(next).ok();
        }
        let hears = hears().is_ok();
        if hears {
            self.world()
                .edit(id, &|e| self.emit(e), |r| r.thread.unread &= !r.thread.task)?;
        }
        self.told_of(own, id, hears)
    }

    fn told_of(&self, own: &str, id: &str, hears: bool) -> Result<String, Error> {
        let (thread, path) = self.written(id)?;
        let (last, state) = {
            let mut world = self.world();
            let state = state(&world.live(id)?.record);
            let items = &world.fold(id)?.items;
            let said = |b: &Body| {
                if let Body::Assistant { text } = b {
                    Some(text.clone())
                } else {
                    None
                }
            };
            let last = items.iter().rev().find_map(|i| said(&i.body));
            let last = last.unwrap_or_default();
            if hears {
                world.knows_of(own, id).ok();
            }
            (last, state)
        };
        let mut out = format!("Thread {id} \"{}\": {state}\nFolder: {}\n", thread.title, thread.cwd);
        if let Some(branch) = &thread.branch {
            writeln!(out, "Branch: {branch}")?;
        }
        writeln!(out, "Whole conversation: {}", path.display())?;
        if let Some(why) = thread.error.as_ref().filter(|_| state != "stopped") {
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
