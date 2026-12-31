use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use shed_ui_core::call::StartThread;
use shed_ui_core::place::{parted, within};
use shed_ui_core::shelf::group_name;
use shed_ui_core::{Access, Project, Status, Thread};

use super::{Level, Outsider};
use crate::calls::spoken;
use crate::db::{Held, Record, Right, Sender, StopBy, is_calm};
use crate::far::start_name;
use crate::hub::{Hub, Seat, World};
use crate::own::{change_when, changes, flag, pick, state, stopped, text};
use crate::{Error, fail};

const LOOK: Duration = Duration::from_secs(5);
const LONGEST: u64 = 240;
const USUAL: u64 = 50;

/// What a tool answers: for reading, and for programs.
pub struct Said {
    pub text: String,
    pub data: Value,
}

/// Something an app from outside can do.
pub struct Tool {
    pub name: &'static str,
    pub about: &'static str,
    pub takes: fn() -> Value,
    pub needs: &'static [&'static str],
    /// The least it must be allowed.
    pub level: Level,
    pub run: fn(&Arc<Hub>, &Outsider, &Value) -> Result<Said, Error>,
}

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "threads",
        about: "List the projects, the agents with their models, and the threads of shed-ui, the newest first.",
        takes: || {
            json!({"query": {"type": "string", "description": "Words from a thread's title"},
                "project": {"type": "string", "description": "Only this one: name, id or folder"},
                "room": {"type": "boolean", "description": "Also tell how much more this computer can take on"}})
        },
        needs: &[],
        level: Level::Read,
        run: list,
    },
    Tool {
        name: "thread_read",
        about: "How a thread stands and the last messages in it.",
        takes: || {
            json!({"thread": {"type": "string", "description": "Its id"},
                "messages": {"type": "integer", "description": "How many, 6 when left out"}})
        },
        needs: &["thread"],
        level: Level::Read,
        run: |hub, who, given| {
            let id = text(given, "thread");
            let looks = flag(given, "seen") == Some(true) && {
                let world = hub.world();
                who.may_change(&world, id) && world.thread(id)?.unread
            };
            if looks {
                hub.edit(id, |r| r.thread.unread = false)?;
            }
            hub.shown(who, id, number(given, "messages").unwrap_or(6))
        },
    },
    Tool {
        name: "thread_wait",
        about: "Wait until a thread is done or waits for the person, then read it. Call it again when it still works.",
        takes: || {
            json!({"thread": {"type": "string", "description": "Its id"},
                "seconds": {"type": "integer", "description": "At most 240, 50 when left out"}})
        },
        needs: &["thread"],
        level: Level::Read,
        run: wait,
    },
    Tool {
        name: "thread_start",
        about: "Start a thread: an agent works on the prompt, in shed-ui on the person's computer. Follow it with \
                thread_wait.",
        takes: || {
            json!({
                "prompt": {"type": "string"},
                "project": {"type": "string", "description": "Name, id or folder. Left out: a new folder of its own"},
                "title": {"type": "string", "description": "A few words"},
                "agent": {"type": "string", "description": "Such as claude or codex. The project's when left out"},
                "model": {"type": "string", "description": "A model of that agent; threads lists them"},
                "worktree": {"type": "boolean", "description": "In a git worktree of its own"},
                "review": {"type": "boolean", "description": "True when it only reads and judges work"},
                "base": {"type": "string", "description": "The branch or commit the worktree starts from"},
                "effort": {"type": "string", "description": "How hard it thinks, one the agent knows"},
                "mode": {"type": "string", "description": "One of the agent's own modes"},
                "access": {"type": "string", "enum": ["ask", "full"],
                    "description": "Whether its agent asks the person before it acts. ask when left out"},
            })
        },
        needs: &["prompt"],
        level: Level::Ask,
        run: start,
    },
    Tool {
        name: "project_add",
        about: "Clone a repository beside the other projects and add it as a project. One that is there already stays.",
        takes: || json!({"address": {"type": "string", "description": "Where git clones it from"}}),
        needs: &["address"],
        level: Level::Full,
        run: |hub, _, given| {
            let project = hub.project_from(text(given, "address"))?;
            Ok(Said {
                text: format!("{} is a project now, in {}", project.name, project.path),
                data: json!({"project": project.id}),
            })
        },
    },
    Tool {
        name: "thread_send",
        about: "Send a message to a thread. It waits its turn when the agent is working.",
        takes: || json!({"thread": {"type": "string", "description": "Its id"}, "text": {"type": "string"}}),
        needs: &["thread", "text"],
        level: Level::Ask,
        run: send,
    },
    Tool {
        name: "thread_stop",
        about: "Stop the agent of a thread.",
        takes: || {
            json!({"thread": {"type": "string", "description": "Its id"},
                "turn": {"type": "integer", "description": "The turn that thread_start named. Any other goes on"}})
        },
        needs: &["thread"],
        level: Level::Ask,
        run: |hub, who, given| {
            let id = text(given, "thread");
            let turn = turn(given)?;
            let (ran, own) = {
                let world = hub.world();
                (world.has_work(id), world.thread(id).is_ok_and(Thread::active))
            };
            let by = if who.by_hand {
                StopBy::Person
            } else if who.computer.is_some() && flag(given, "by_agent") == Some(true) {
                StopBy::Agent
            } else {
                StopBy::Other
            };
            let left = hub.stop_when(id, by, &|world, one| {
                who.current(world, "thread_stop", one)?;
                turn.filter(|_| one == id).map_or(Ok(()), |turn| world.runs(id, turn))
            });
            let mut world = hub.world();
            if ran && left.is_ok() || own && world.thread(id).is_ok_and(|t| !t.active()) {
                world.came(who, id, "Stopped", &|e| hub.emit(e));
            }
            drop(world);
            Ok(short(&stopped(left?), id))
        },
    },
    Tool {
        name: "thread_settle",
        about: "Take a finished thread out of the list of open ones, or bring it back.",
        takes: || {
            json!({"thread": {"type": "string", "description": "Its id"},
                "settled": {"type": "boolean", "description": "True when left out"}})
        },
        needs: &["thread"],
        level: Level::Ask,
        run: |hub, who, given| {
            let (id, settled) = (text(given, "thread"), flag(given, "settled") != Some(false));
            let mut world = hub.world();
            who.current(&world, "thread_settle", id)?;
            let was = world.thread(id)?.settled;
            world.put_away(id, settled, &|e| hub.emit(e))?;
            if was != settled {
                let what = if settled { "Settled" } else { "Opened again" };
                world.came(who, id, what, &|e| hub.emit(e));
            }
            Ok(short(if settled { "Settled" } else { "Open again" }, id))
        },
    },
    Tool {
        name: "thread_change",
        about: "Rename a thread, settle several, or list threads in a group with others that share their goal, also \
                across projects. A new name makes a new group.",
        takes: changes,
        needs: &[],
        level: Level::Ask,
        run: |hub, who, given| {
            let may = |world: &World, ids: &[String]| {
                if ids.iter().any(String::is_empty) {
                    return fail("Give thread or threads");
                }
                ids.iter().try_for_each(|id| who.reach(world, id).map(drop))
            };
            let text = change_when(hub, "", given, &may)?;
            Ok(Said { text, data: json!({}) })
        },
    },
    super::hand::TOOL,
];

fn short(done: &str, thread: &str) -> Said {
    Said {
        text: done.to_owned(),
        data: json!({"thread": thread}),
    }
}

fn number(given: &Value, key: &str) -> Option<u64> {
    let value = given.get(key)?;
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn turn(given: &Value) -> Result<Option<u64>, Error> {
    let Some(named) = given.get("turn") else {
        return Ok(None);
    };
    match named.as_u64() {
        Some(turn) if turn > 0 => Ok(Some(turn)),
        _ => fail("turn has to be the number that thread_start gave. Nothing was stopped"),
    }
}

fn told(record: &Record) -> Value {
    let thread = &record.thread;
    json!({
        "id": thread.id, "title": thread.title, "status": state(record), "project": thread.project,
        "folder": thread.cwd, "branch": thread.branch, "agent": thread.agent, "model": thread.model,
        "settled": thread.settled, "updated": thread.updated, "error": thread.error,
        "full_access": thread.access == Access::Full,
    })
}

fn project<'a>(all: &'a [Project], wanted: &str) -> Result<&'a Project, Error> {
    let small = wanted.to_lowercase();
    let named = all.iter().find(|p| p.id == wanted || p.name.to_lowercase() == small);
    let holds = |p: &&Project| wanted.starts_with('/') && Path::new(wanted).starts_with(&p.path);
    let inside = || all.iter().filter(holds).max_by_key(|p| p.path.len());
    let found = named.or_else(inside);
    found.ok_or_else(|| Error("There is no such project. Call threads to see them".into()))
}

fn ours(world: &World, who: &Outsider) -> BTreeMap<String, String> {
    let own = |r: &&Record| who.computer.is_some() && r.by == who.computer;
    let threads = world.threads.values().map(|l| &l.record).filter(own);
    let works = threads.filter(|r| r.thread.status.busy() && !r.thread.archived);
    works.map(|r| (r.thread.id.clone(), r.thread.title.clone())).collect()
}

fn listed(p: &Project) -> Value {
    let address = shed_ui_forge::git::remote(Path::new(&p.path));
    let repo = address.as_ref().map(|a| shed_ui_forge::place(a).to_lowercase());
    let repository = address
        .as_ref()
        .map(|a| shed_ui_forge::place_with_port(a).to_lowercase());
    json!({"id": p.id, "name": p.name, "path": p.path, "repo": repo, "repository": repository})
}

fn list(hub: &Arc<Hub>, who: &Outsider, given: &Value) -> Result<Said, Error> {
    let world = hub.world();
    let query = text(given, "query").to_lowercase();
    let only = match text(given, "project") {
        "" => None,
        wanted => Some(project(&world.projects, wanted)?.id.clone()),
    };
    let mut threads: Vec<&Record> = world.threads.values().map(|l| &l.record).collect();
    threads.retain(|r| !r.thread.archived && r.thread.title.to_lowercase().contains(&query));
    threads.retain(|r| only.is_none() || r.thread.project == only);
    threads.sort_by_key(|r| std::cmp::Reverse(r.thread.updated));
    threads.truncate(60);
    let mut out = String::from("Projects:\n");
    for project in &world.projects {
        writeln!(out, "- {} ({}): {}", project.name, project.id, project.path)?;
    }
    out.push_str("\nAgents:\n");
    let agents: Vec<_> = world.agents.iter().filter(|a| a.installed).collect();
    for agent in &agents {
        let models: Vec<&str> = agent.models.iter().map(|m| m.id.as_str()).collect();
        writeln!(out, "- {}: {}", agent.id, models.join(", "))?;
    }
    out.push_str("\nThreads:\n");
    for record in &threads {
        let thread = &record.thread;
        writeln!(out, "- {}: {} ({})", thread.id, thread.title, state(record))?;
    }
    let projects = world.projects.iter().map(listed);
    let agents = agents.iter();
    let agents = agents.map(|a| {
        let models: Vec<&str> = a.models.iter().map(|m| m.id.as_str()).collect();
        json!({"id": a.id, "name": a.name, "models": models})
    });
    let mut data = json!({
        "projects": projects.collect::<Vec<_>>(),
        "agents": agents.collect::<Vec<_>>(),
        "threads": threads.into_iter().map(told).collect::<Vec<_>>(),
    });
    let ours = ours(&world, who);
    drop(world);
    if flag(given, "room") == Some(true)
        && let Some(data) = data.as_object_mut()
    {
        data.insert("room".into(), json!(hub.room()));
        data.insert("repeats".into(), json!(true));
        data.insert("disk".into(), json!(hub.free_disk()));
        data.insert("ours".into(), json!(ours));
    }
    Ok(Said { text: out, data })
}

fn wait(hub: &Arc<Hub>, who: &Outsider, given: &Value) -> Result<Said, Error> {
    let id = text(given, "thread");
    let seconds = number(given, "seconds").unwrap_or(USUAL).clamp(1, LONGEST);
    let mut events = hub.listen();
    let until = Instant::now() + Duration::from_secs(seconds);
    let now = || hub.still(who).ok_or_else(|| Error("This link has ended".into()));
    while hub.working(id)? && hub.world().thread(id)?.status != Status::Approval {
        now()?;
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let next = async { tokio::time::timeout(left.min(LOOK), events.recv()).await };
        tokio::runtime::Handle::current().block_on(next).ok();
    }
    hub.shown(&now()?, id, 1)
}

fn send(hub: &Arc<Hub>, who: &Outsider, given: &Value) -> Result<Said, Error> {
    let (id, words) = (text(given, "thread"), text(given, "text").to_owned());
    let once = Some(text(given, "once")).filter(|once| !once.is_empty());
    let once = who.computer.as_ref().zip(once);
    let once = once.map(|(from, once)| start_name(from, once));
    let _alone = once.as_ref().map(|name| hub.doing.alone(name));
    if let Some(name) = &once {
        let mut world = hub.world();
        who.current(&world, "thread_send", id)?;
        if world.live(id)?.record.took.contains(name) {
            return Ok(short("Sent", id));
        }
    }
    let mut prompt = match who.sender() {
        Some(sender) => Held::new(words, Vec::new()).sent_from(sender),
        None => Held::of_person(words, Vec::new()),
    };
    prompt.once = once;
    let mut last = 0;
    hub.accept_itself(id, prompt, |world| {
        who.current(world, "thread_send", id)?;
        let record = &world.live(id)?.record;
        last = record
            .log
            .last()
            .filter(|_| record.by == who.computer)
            .map_or(0, |e| e.n);
        world.has_room(id)?;
        world.goes_on_here(id)?;
        world.came(who, id, "Message", &|e| hub.emit(e));
        Ok(())
    })?;
    let mut said = short("Sent", id);
    if let Some(data) = said.data.as_object_mut().filter(|_| last > 0) {
        data.insert("last".into(), last.into());
    }
    Ok(said)
}

fn detailed(start: &mut StartThread, who: &Outsider, given: &Value) -> Result<(), Error> {
    let some = |key: &str| Some(text(given, key).to_owned()).filter(|t| !t.is_empty());
    let list = |key: &str| {
        let all = given.get(key)?.as_array()?.iter();
        Some(all.filter_map(|v| v.as_str().map(str::to_owned)).collect::<Vec<_>>())
    };
    start.effort = some("effort").or_else(|| start.effort.take());
    start.mode = some("mode");
    if who.level < Level::Full && start.mode.as_ref().is_some_and(|m| !is_calm(m)) {
        return fail("Without full access a thread cannot start in that mode");
    }
    if who.computer.is_some() {
        start.files = list("files").unwrap_or_default();
        start.repos = list("repos");
        start.group = group_name(text(given, "group"));
    }
    Ok(())
}

fn begun(thread: &Thread) -> Said {
    short(&format!("Started as thread {}", thread.id), &thread.id)
}

fn start(hub: &Arc<Hub>, who: &Outsider, given: &Value) -> Result<Said, Error> {
    let once = Some(text(given, "once")).filter(|once| !once.is_empty());
    let Some((from, once)) = who.computer.as_ref().zip(once) else {
        return start_as(hub, who, given, None);
    };
    let name = start_name(from, once);
    let _alone = hub.doing.alone(&name);
    if let Some(thread) = hub.started(&name)? {
        who.may_start(&hub.world())?;
        return Ok(begun(&thread));
    }
    start_as(hub, who, given, Some(&name))
}

fn start_as(hub: &Arc<Hub>, who: &Outsider, given: &Value, name: Option<&str>) -> Result<Said, Error> {
    let (named, part) = parted(text(given, "project"));
    let wanted = match named {
        "" => None,
        wanted => Some(project(&hub.world().projects, wanted)?.clone()),
    };
    let full = text(given, "access") == "full";
    if full && who.level < Level::Full {
        return fail("This app may only start threads that ask first");
    }
    let mut start = hub.starting(wanted.as_ref())?;
    start.project = wanted.as_ref().map(|p| within(&p.id, part.as_deref()));
    let (agent, model) = (text(given, "agent"), text(given, "model"));
    if !agent.is_empty() || !model.is_empty() {
        let world = hub.world();
        let (agent, model) = pick(&world.agents, &start.agent, agent, model)?;
        if agent.id != start.agent || model.is_some() {
            (start.effort, start.model) = (None, model);
        }
        start.agent.clone_from(&agent.id);
    }
    text(given, "prompt").clone_into(&mut start.text);
    start.access = if full { Access::Full } else { Access::Ask };
    start.worktree = flag(given, "worktree").unwrap_or(start.worktree) && wanted.is_some();
    start.base = Some(text(given, "base").to_owned()).filter(|b| !b.is_empty() && start.worktree);
    if let (Some(base), Some(project)) = (&start.base, &start.project) {
        let at = hub.project_at(project)?;
        if !shed_ui_forge::git::finds(Path::new(&at.path), base) {
            return fail(format!("{} has no {base}. Push it first", at.name));
        }
    }
    detailed(&mut start, who, given)?;
    let title = text(given, "title").to_owned();
    let (by, review) = (who.computer.clone(), flag(given, "review") == Some(true));
    let named = |record: &mut Record| {
        if !title.is_empty() {
            record.thread.title = title;
        }
        (record.by, record.review) = (by, review);
        record.note_name(name);
    };
    let may = |world: &World| who.may_start(world).map(|()| Some(who.clone()));
    let (thread, turn) = hub.launch_as(start, Seat::New, who.sender(), named, may)?;
    let mut said = begun(&thread);
    if let Some(data) = said.data.as_object_mut() {
        data.insert("turn".into(), turn.into());
    }
    Ok(said)
}

impl Outsider {
    /// What its messages may do now.
    pub fn right(&self) -> Right {
        if self.by_hand {
            Right::Person
        } else if self.level < Level::Full {
            Right::Asks
        } else {
            Right::Full
        }
    }

    fn sender(&self) -> Option<Sender> {
        if self.by_hand {
            return None;
        }
        let own = || format!("app {}", self.id);
        Some(Sender {
            name: self.computer.as_ref().map_or_else(own, |c| format!("computer {c}")),
            right: self.right(),
        })
    }

    /// A thread that this app may direct, or why not. What it then does to it goes under the same lock.
    pub fn reach<'a>(&self, world: &'a World, id: &str) -> Result<&'a Thread, Error> {
        let thread = world.thread(id)?;
        if self.by_hand {
            return Ok(thread);
        }
        if self.computer.is_some() && self.level < Level::Full {
            let by = world.threads.get(id).and_then(|l| l.record.by.as_ref());
            if by != self.computer.as_ref() {
                return fail("With this link that computer only changes threads it started itself");
            }
        }
        if world.most_access(id)? == Access::Full && self.level < Level::Full {
            return fail("That thread acts without asking, and this app may only use threads that ask first");
        }
        Ok(thread)
    }
}

impl Hub {
    fn shown(&self, who: &Outsider, id: &str, count: u64) -> Result<Said, Error> {
        let mut world = self.world();
        let record = &world.live(id)?.record;
        let thread = record.thread.clone();
        let started = who.computer.is_some() && record.by == who.computer;
        let read = record.log.last().filter(|_| started).map(|e| e.n);
        let (state, mut data) = (state(record), told(record));
        let count = usize::try_from(count).unwrap_or(1).clamp(1, 200);
        let said = world.fold(id)?.items.iter().rev();
        let said = said.filter_map(|i| Some((i.at, spoken(&i.body)?)));
        let said = said.filter(|(_, (who, _))| *who != "You used a tool");
        let mut said: Vec<Value> = said
            .take(count)
            .map(|(at, (who, text))| {
                let who = if who == "Me" { "person" } else { "agent" };
                json!({"from": who, "at": at, "text": text})
            })
            .collect();
        said.reverse();
        let more = who.computer.is_some().then(|| world.shown_to(who, id)).transpose()?;
        drop(world);
        let mut out = format!("Thread {id} \"{}\": {state}\nFolder: {}\n", thread.title, thread.cwd);
        if let Some(branch) = &thread.branch {
            writeln!(out, "Branch: {branch}")?;
        }
        if let Some(why) = thread.error.as_ref().filter(|_| state != "stopped") {
            writeln!(out, "It failed: {why}")?;
        }
        for one in &said {
            let who = if text(one, "from") == "person" {
                "Person"
            } else {
                "Agent"
            };
            write!(out, "\n## {who}\n\n{}\n", text(one, "text"))?;
        }
        if let Some(data) = data.as_object_mut() {
            data.insert("messages".into(), json!(said));
            data.extend(read.map(|n| ("read".to_owned(), json!(n))));
            if let Some(Value::Object(more)) = more {
                data.extend(more);
            }
        }
        Ok(Said { text: out, data })
    }
}
