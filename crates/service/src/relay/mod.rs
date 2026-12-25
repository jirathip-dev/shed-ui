mod agent;
mod desk;
mod link;

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shed_client::proto::tools::{Ref, Refs, Server, Source};

pub use agent::run;
pub use desk::{Lines, serve};
pub use link::client;

use crate::oauth::{Grant, applies};

/// The variable that holds an [`Errand`].
pub const ERRAND: &str = "SHED_UI_RELAY";

/// What a relay between an agent and one MCP server has to know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Errand {
    at: String,
    pass: String,
    to: To,
    only: Option<Vec<String>>,
    views: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum To {
    Run {
        command: String,
        args: Vec<String>,
    },
    Web {
        url: String,
        headers: BTreeMap<String, String>,
        signs: bool,
    },
}

/// What a relay tells the service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
pub enum Said {
    Wait,
    Did { id: String, answer: Value },
    Show(Box<Shown>),
    Sign { held: Option<Box<Grant>> },
}

/// A call whose tool has a view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    tool: Value,
    tools: Vec<Value>,
    input: Value,
    result: Value,
    resource: Value,
}

/// A request of a view, for its server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    id: String,
    method: String,
    params: Value,
}

/// The same server with `program`, this service's own, between it and the agent.
pub fn between(server: Server, program: &Path, at: String, pass: String, views: bool) -> Server {
    let signs = applies(&server.source);
    if !views && !signs {
        return server;
    }
    let (to, mut env) = match server.source {
        Source::Stdio { command, args, env } => (To::Run { command, args }, env),
        Source::Http { url, headers } => {
            let (mut names, mut env) = (BTreeMap::new(), Refs::new());
            for (number, (header, value)) in headers.into_iter().enumerate() {
                let name = format!("{ERRAND}_{number}");
                env.insert(name.clone(), value);
                names.insert(header, name);
            }
            let to = To::Web {
                url,
                headers: names,
                signs,
            };
            (to, env)
        }
        source @ Source::Sse { .. } => return Server { source, ..server },
    };
    let errand = Errand {
        at,
        pass,
        to,
        only: server.tools.clone(),
        views,
    };
    let errand = serde_json::to_string(&errand).unwrap_or_default();
    env.insert(ERRAND.to_owned(), Ref::Plain(errand));
    Server {
        source: Source::Stdio {
            command: program.display().to_string(),
            args: vec!["relay".to_owned()],
            env,
        },
        ..server
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_stay_references_behind_a_relay() {
        let read = |json: &str| crate::servers::read(json, None).unwrap().remove(0).0.server;
        let web = read(r#"{"web": {"url": "https://mcp.test/", "headers": {"Authorization": "Bearer k"}}}"#);
        let put = |server| between(server, Path::new("/app/service"), "http://at".into(), "p".into(), true);
        let Source::Stdio { command, env, .. } = put(web).source else {
            panic!()
        };
        assert_eq!(command, "/app/service");
        assert_eq!(env["SHED_UI_RELAY_0"], Ref::Secret("web.Authorization".into()));
        let Ref::Plain(errand) = &env[ERRAND] else { panic!() };
        let errand: Errand = serde_json::from_str(errand).unwrap();
        let headers = BTreeMap::from([("Authorization".to_owned(), "SHED_UI_RELAY_0".to_owned())]);
        let url = "https://mcp.test/".to_owned();
        assert_eq!(
            errand.to,
            To::Web {
                url,
                headers,
                signs: false
            }
        );
        let old = read(r#"{"old": {"type": "sse", "url": "https://mcp.test/sse"}}"#);
        assert_eq!(put(old.clone()), old);
    }
}
