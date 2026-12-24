mod asks;
mod browser;
mod mcp;
mod secret;
mod tasks;
mod threads;

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_client::proto::tools::{Ref, Server, Source};

pub use asks::Ask;
pub use browser::Asked;
pub use mcp::serve;

use crate::Error;
use crate::auth::hash;
use crate::hub::Hub;

/// What agents call the service's own MCP server.
pub const OWN: &str = "shed-ui";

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
];

fn listed(tool: &Tool) -> Value {
    json!({
        "name": tool.name,
        "description": tool.about,
        "inputSchema": {"type": "object", "properties": (tool.takes)(), "required": tool.needs},
    })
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

impl Hub {
    /// The groups of own tools that agents do not get.
    pub fn withheld(&self) -> Vec<String> {
        self.world().db.get("own-off").ok().flatten().unwrap_or_default()
    }

    fn own_tools(&self) -> impl Iterator<Item = &'static Tool> + use<> {
        let off = self.withheld();
        let on = GROUPS.iter().filter(move |g| !off.iter().any(|o| o == g.id));
        on.flat_map(|g| g.tools)
    }

    fn pass(&self, thread: &str) -> String {
        hash(&format!("{} agent {thread}", self.local))
    }

    /// The service's own tools, for the agent of one thread.
    pub fn own_server(&self, thread: &str) -> Option<Server> {
        let port = self.config.port.filter(|_| self.own_tools().next().is_some())?;
        let pass = Ref::Plain(format!("Bearer {}", self.pass(thread)));
        Some(Server {
            name: OWN.to_owned(),
            source: Source::Http {
                url: format!("http://127.0.0.1:{port}/mcp/{thread}"),
                headers: BTreeMap::from([("Authorization".to_owned(), pass)]),
            },
            tools: None,
        })
    }
}
