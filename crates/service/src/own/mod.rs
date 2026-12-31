mod asks;
mod browser;
mod charts;
mod computers;
mod control;
mod devices;
mod guides;
mod issues;
mod linked;
mod mcp;
mod pulls;
mod secret;
mod send;
mod sketches;
mod tasks;
mod threads;

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_client::proto::tools::{Ref, Server, Source};
use shed_ui_core::Status;

pub use asks::{Ask, FILL, OVER, choice};
pub use browser::Asked;
pub use computers::{CARD, FULL, MOVE};
pub use mcp::{answer, lacking, serve, talk};
pub use send::NOT_AFAR;
pub use threads::{change_when, changes, pick, state, stopped};

use crate::auth::hash;
use crate::calls::Since;
use crate::db::Record;
use crate::hub::{Hub, World};
use crate::{Error, fail, far, now};

/// What agents call the service's own MCP server.
pub const OWN: &str = "shed-ui";

const VIEWS: &str = "views";
const CONTROL: &str = "control";

/// Something the service does for an agent. One file holds one tool, or a few that belong together.
pub struct Tool {
    pub name: &'static str,
    pub about: &'static str,
    /// Its parameters: a JSON schema's `properties`, and the ones that must be there.
    pub takes: fn() -> Value,
    pub needs: &'static [&'static str],
    /// Runs it for a thread. The answer is text for the agent.
    pub run: fn(&Arc<Hub>, &str, &Value) -> Result<String, Error>,
}

/// Tools the person turns on and off together.
pub struct Group {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    tools: &'static [Tool],
}

pub const GROUPS: &[Group] = &[
    Group {
        id: "browser",
        name: "Browser",
        about: "Use the pages beside its thread, in the app on the Mac",
        tools: browser::TOOLS,
    },
    Group {
        id: "charts",
        name: "Charts",
        about: "Show numbers as a chart in its thread",
        tools: charts::TOOLS,
    },
    Group {
        id: "computers",
        name: "Other computers",
        about: "See which computers you linked, and ask you to link one",
        tools: computers::TOOLS,
    },
    Group {
        id: CONTROL,
        name: "Control thread",
        about: "Keep a note, choose its news and see what is open. Only the control thread gets these",
        tools: control::TOOLS,
    },
    Group {
        id: "devices",
        name: "Simulators and phones",
        about: "Open and use the devices you turned on in the settings",
        tools: devices::TOOLS,
    },
    Group {
        id: "guides",
        name: "Review guides",
        about: "Write and read the guides of pull requests",
        tools: guides::TOOLS,
    },
    Group {
        id: "issues",
        name: "Issues",
        about: "Read the issues of its project, and change them when you ask for it",
        tools: issues::TOOLS,
    },
    Group {
        id: "links",
        name: "Links",
        about: "Link its thread to the pull requests and issues its work has to do with",
        tools: linked::TOOLS,
    },
    Group {
        id: "pages",
        name: "Pages it makes",
        about: "Show a diagram, a mockup or pictures in its thread",
        tools: sketches::TOOLS,
    },
    Group {
        id: "pulls",
        name: "Pull requests",
        about: "Read them, hear when a check fails or somebody comments, and change them when you ask for it",
        tools: pulls::TOOLS,
    },
    Group {
        id: "secrets",
        name: "Secrets",
        about: "Ask you for a key in a private form",
        tools: secret::TOOLS,
    },
    Group {
        id: "tasks",
        name: "Scheduled tasks",
        about: "Schedule a prompt when you ask for it",
        tools: tasks::TOOLS,
    },
    Group {
        id: "threads",
        name: "Threads",
        about: "Hand work to other agents, and use other threads",
        tools: threads::TOOLS,
    },
    Group {
        id: VIEWS,
        name: "Views from servers",
        about: "Show what an MCP server draws for its tools",
        tools: &[],
    },
];

/// A tool as the protocol describes it.
pub fn described(name: &str, about: &str, takes: &Value, needs: &[&str]) -> Value {
    json!({
        "name": name,
        "description": about,
        "inputSchema": {"type": "object", "properties": takes, "required": needs},
    })
}

fn listed(tool: &Tool, linked: bool) -> Value {
    let mut takes = (tool.takes)();
    if let Some(takes) = takes
        .as_object_mut()
        .filter(|_| linked && far::CARRIED.contains(&tool.name))
    {
        takes.insert("computer".into(), json!({"type": "string", "description": far::ABOUT}));
    }
    described(tool.name, tool.about, &takes, tool.needs)
}

/// A text parameter without the blanks around it.
pub fn text<'a>(params: &'a Value, key: &str) -> &'a str {
    params.get(key).and_then(Value::as_str).map_or("", str::trim)
}

/// A yes or no, when one was given.
pub fn flag(params: &Value, key: &str) -> Option<bool> {
    let value = params.get(key)?;
    value.as_bool().or_else(|| value.as_str()?.parse().ok())
}

const REACHING: [&str; 2] = ["computers", "tasks"];

fn reaches(name: &str) -> bool {
    let far = GROUPS.iter().filter(|g| REACHING.contains(&g.id));
    far.flat_map(|g| g.tools).any(|t| t.name == name)
}

impl Hub {
    /// The groups of own tools that agents do not get.
    pub fn withheld(&self) -> Vec<String> {
        self.world().db.get("own-off").ok().flatten().unwrap_or_default()
    }

    fn own_tools(&self, thread: &str) -> impl Iterator<Item = &'static Tool> + use<> {
        let (off, controls) = (self.withheld(), self.world().is_control(thread));
        let on = GROUPS
            .iter()
            .filter(move |g| !off.iter().any(|o| o == g.id) && (controls || g.id != CONTROL));
        on.flat_map(|g| g.tools)
    }

    fn pass(&self, thread: &str) -> String {
        hash(&format!("{} agent {thread}", self.local))
    }

    /// The servers of a thread's agent, with this service in between where it can show their views.
    pub fn with_views(&self, thread: &str, servers: Vec<Server>) -> Vec<Server> {
        let (Some(program), Some(port)) = (&self.config.relay, self.config.port) else {
            return servers;
        };
        let views = !self.withheld().iter().any(|o| o == VIEWS);
        let near = |server: Server| {
            let at = format!("http://127.0.0.1:{port}/relay/{thread}/{}", server.name);
            crate::relay::between(server, program, at, self.pass(thread), views)
        };
        servers.into_iter().map(near).collect()
    }

    /// The service's own tools, for the agent of one thread.
    pub fn own_server(&self, thread: &str) -> Option<Server> {
        let port = self.config.port.filter(|_| self.own_tools(thread).next().is_some())?;
        let pass = Ref::Plain(format!("Bearer {}", self.pass(thread)));
        Some(Server {
            name: OWN.to_owned(),
            source: Source::Http {
                url: format!("http://127.0.0.1:{port}/mcp/{thread}"),
                headers: BTreeMap::from([("Authorization".to_owned(), pass)]),
            },
            tools: None,
            keys: None,
        })
    }
}

fn in_turn(record: &Record) -> bool {
    let status = record.thread.status;
    status.busy() && !(status == Status::Approval && record.left.is_free())
}

pub(crate) struct AgentCall<'a> {
    hub: &'a Hub,
    pub own: &'a str,
    pub waits: bool,
    pub since: Since,
    alone: bool,
}

impl Hub {
    pub(crate) fn agent_call<'a>(&'a self, own: &'a str, waits: bool) -> Result<AgentCall<'a>, Error> {
        let mut world = self.world();
        let since = world.live(own)?.since();
        if waits {
            world.still(own, since)?;
            listening()?;
        }
        let record = &world.live(own)?.record;
        let alone = waits && !in_turn(record);
        if alone {
            if !matches!(record.thread.status, Status::Idle | Status::Approval)
                || record.thread.archived
                || !record.left.told
            {
                return fail("That turn is over");
            }
            world.begin_wait(own, since.n, &|e| self.emit(e))?;
        }
        Ok(AgentCall {
            hub: self,
            own,
            since,
            waits,
            alone,
        })
    }
}

impl AgentCall<'_> {
    pub(crate) fn check(&self, world: &World) -> Result<(), Error> {
        world.still(self.own, self.since)?;
        let Some(live) = world.threads.get(self.own) else {
            return fail("This thread is gone");
        };
        let record = &live.record;
        if record.began != self.since.began {
            return fail("Another turn began since then");
        }
        let works = if self.alone {
            record.left.waits.contains(&self.since.n)
        } else {
            in_turn(record)
        };
        if !works {
            return fail("That turn is over");
        }
        listening()
    }
}

fn listening() -> Result<(), Error> {
    if mcp::awaited() {
        Ok(())
    } else {
        fail("The agent does not wait for this any more")
    }
}

impl Drop for AgentCall<'_> {
    fn drop(&mut self) {
        if self.alone {
            self.hub.world().end_wait(self.own, self.since.n, now());
        }
    }
}
