use std::sync::Arc;

use axum::Json;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{Map, Value, json};

use super::{KINDS, Wanted, stream};
use crate::hub::Hub;
use crate::now;
use crate::outside::Outsider;
use crate::own::{answer, text};

/// The name of this part of the protocol.
pub const EXTENSION: &str = "io.modelcontextprotocol/events";
const VERSIONS: [&str; 2] = ["2026-07-28", "2025-06-18"];
const USUAL: u64 = 100;
const MOST: u64 = 1_000;
const NEXT_MS: u32 = 5_000;
const LISTS: [(&str, &str); 3] = [
    ("threads", "Only these threads, by id"),
    ("projects", "Only the threads and workflows of these projects, by id"),
    ("workflows", "Only these workflows, by name"),
];

/// Why something an app asked for does not happen.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub code: i32,
    pub why: String,
    pub data: Value,
}

impl Refusal {
    pub fn new(code: i32, why: impl Into<String>, data: Value) -> Self {
        let why = why.into();
        Self { code, why, data }
    }

    pub fn wrong(why: impl Into<String>) -> Self {
        Self::new(-32602, why, Value::Null)
    }

    /// The app was removed, or its time is over.
    pub fn removed() -> Self {
        Self::new(-32024, "Forbidden", json!({"reason": "Access revoked"}))
    }

    pub fn told(&self) -> Value {
        let mut told = json!({"code": self.code, "message": self.why});
        if let Some(told) = told.as_object_mut().filter(|_| !self.data.is_null()) {
            told.insert("data".into(), self.data.clone());
        }
        told
    }

    fn to(&self, id: &Value) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "error": self.told()})
    }
}

/// What an app asks to hear of, and from where on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub wanted: Wanted,
    pub cursor: Option<String>,
    /// Events from before this moment are left out.
    pub since: Option<u64>,
}

/// A whole number that may be left out.
pub fn number(given: &Value, key: &str) -> Result<Option<u64>, Refusal> {
    match given.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_u64() {
            Some(number) => Ok(Some(number)),
            None => Err(Refusal::wrong(format!("{key} must be a whole number"))),
        },
    }
}

fn list(given: &Map<String, Value>, key: &str) -> Result<Option<Vec<String>>, Refusal> {
    let Some(value) = given.get(key) else { return Ok(None) };
    let all = value.as_array().filter(|all| all.len() <= 100);
    let all: Option<Vec<String>> = all.and_then(|all| all.iter().map(|v| v.as_str().map(str::to_owned)).collect());
    match all {
        Some(all) => Ok(Some(all)),
        None => Err(Refusal::wrong(format!("{key} must be a list of up to 100 texts"))),
    }
}

fn wanted(params: &Value) -> Result<Wanted, Refusal> {
    let kind = text(params, "name");
    if !KINDS.iter().any(|(name, _)| *name == kind) {
        return Err(Refusal::new(-32023, "NotFound", json!({"kind": "event"})));
    }
    let none = Map::new();
    let given = match params.get("arguments") {
        None | Some(Value::Null) => &none,
        Some(Value::Object(given)) => given,
        Some(_) => return Err(Refusal::wrong("arguments must be an object")),
    };
    let known = |key: &str| key == "subagents" || LISTS.iter().any(|(name, _)| *name == key);
    if let Some(odd) = given.keys().find(|k| !known(k)) {
        return Err(Refusal::wrong(format!("There is no argument {odd}")));
    }
    let subagents = match given.get("subagents") {
        None => false,
        Some(Value::Bool(on)) => *on,
        Some(_) => return Err(Refusal::wrong("subagents must be true or false")),
    };
    Ok(Wanted {
        kind: kind.to_owned(),
        threads: list(given, "threads")?,
        projects: list(given, "projects")?,
        workflows: list(given, "workflows")?,
        subagents,
    })
}

impl Ask {
    fn read(params: &Value) -> Result<Self, Refusal> {
        let cursor = match params.get("cursor") {
            None | Some(Value::Null) => None,
            Some(Value::String(cursor)) => Some(cursor.clone()),
            Some(_) => return Err(Refusal::wrong("cursor must be a text")),
        };
        let age = number(params, "maxAgeMs")?;
        Ok(Self {
            wanted: wanted(params)?,
            cursor,
            since: age.map(|ms| now().saturating_sub(ms.div_ceil(1_000))),
        })
    }
}

fn takes() -> Value {
    let list =
        |about: &str| json!({"type": "array", "items": {"type": "string"}, "maxItems": 100, "description": about});
    let mut all: Map<String, Value> = LISTS.iter().map(|(k, about)| ((*k).to_owned(), list(about))).collect();
    let also = json!({"type": "boolean", "default": false, "description": "Also threads that an agent handed on"});
    all.insert("subagents".into(), also);
    json!({"type": "object", "properties": all, "additionalProperties": false})
}

fn gives(kind: &str) -> Value {
    let (base, more): (&[&str], &[&str]) = match kind {
        "thread.run_settled" => (&["thread", "title", "project", "parent"], &["outcome", "error"]),
        "thread.needs_input" => (&["thread", "title", "project", "parent"], &["request", "question"]),
        "thread.guest_request_resolved" => (&["thread", "title", "project", "parent"], &["request", "outcome"]),
        "thread.input_resolved" | "thread.guest_request" => (&["thread", "title", "project", "parent"], &["request"]),
        "pr.watch_wake" => (&["thread", "title", "project", "parent"], &["link"]),
        _ => (&["run", "workflow", "project"], &["question", "outcome", "error"]),
    };
    let words = base.iter().chain(more);
    let mut all: Map<String, Value> = words
        .map(|k| ((*k).to_owned(), json!({"type": ["string", "null"]})))
        .collect();
    if !kind.starts_with("workflow.") {
        all.insert("subagent".into(), json!({"type": "boolean"}));
    }
    if kind == "pr.watch_wake" {
        all.insert("lines".into(), json!({"type": "array", "items": {"type": "string"}}));
    }
    json!({"type": "object", "properties": all})
}

fn listed() -> Value {
    let event = |(name, about): &(&str, &str)| {
        json!({
            "name": name, "description": about, "delivery": ["webhook", "push", "poll"],
            "inputSchema": takes(), "payloadSchema": gives(name),
        })
    };
    let all: Vec<Value> = KINDS.iter().map(event).collect();
    json!({"resultType": "complete", "events": all})
}

fn polled(hub: &Hub, params: &Value) -> Result<Value, Refusal> {
    let ask = Ask::read(params)?;
    let most = number(params, "maxEvents")?.unwrap_or(USUAL).clamp(1, MOST);
    let log = &hub.gate.log;
    let (from, gap) = log.start(ask.cursor.as_deref(), ask.since);
    let batch = log.read(&from, &ask.wanted, usize::try_from(most).unwrap_or(1));
    let lost = batch.is_none();
    let batch = batch.unwrap_or_default();
    let events: Vec<Value> = batch.all.iter().map(super::Tiding::told).collect();
    Ok(json!({
        "resultType": "complete", "events": events, "truncated": gap || lost, "hasMore": batch.more,
        "cursor": if lost { from } else { batch.cursor }, "nextPollMs": NEXT_MS,
    }))
}

fn mismatch(id: &Value, why: &str) -> Response {
    let why = Refusal::new(-32020, why, Value::Null).to(id);
    (StatusCode::BAD_REQUEST, Json(why)).into_response()
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// The answer to an app that speaks a version of the protocol this service does not know.
pub fn strange(headers: &HeaderMap, message: &Value) -> Option<Response> {
    let id = message.get("id")?;
    let asked = message.pointer("/params/_meta/io.modelcontextprotocol~1protocolVersion");
    let asked = asked.and_then(Value::as_str)?;
    if !VERSIONS.contains(&asked) {
        let data = json!({"supported": VERSIONS, "requested": asked});
        let why = Refusal::new(-32022, "Unsupported protocol version", data).to(id);
        return Some((StatusCode::BAD_REQUEST, Json(why)).into_response());
    }
    let said = header(headers, "mcp-protocol-version").is_none_or(|v| v == asked);
    (!said).then(|| mismatch(id, "MCP-Protocol-Version does not match the message"))
}

/// What this server is and can, for an app that asks before anything else.
pub fn discover(id: &Value, can: &Value) -> Response {
    let about = json!({
        "resultType": "complete", "ttlMs": 0, "cacheScope": "private",
        "supportedVersions": VERSIONS, "capabilities": can,
        "_meta": {"io.modelcontextprotocol/serverInfo": {
            "name": "shed-ui", "version": env!("CARGO_PKG_VERSION"),
        }},
    });
    Json(answer(id, &about)).into_response()
}

/// Answer what an app asks about events.
pub async fn serve(hub: Arc<Hub>, who: Outsider, headers: &HeaderMap, message: &Value) -> Response {
    let Some(id) = message.get("id").filter(|id| id.is_string() || id.is_number()).cloned() else {
        return StatusCode::ACCEPTED.into_response();
    };
    let method = text(message, "method").to_owned();
    if method == "events/list" {
        return Json(answer(&id, &listed())).into_response();
    }
    let params = message.get("params").cloned().unwrap_or_default();
    if header(headers, "mcp-name") != Some(text(&params, "name")) {
        return mismatch(&id, "Mcp-Name does not match the message");
    }
    if method == "events/stream" {
        let ask = Ask::read(&params).and_then(|ask| Ok((ask, number(&params, "heartbeatMs")?)));
        return match ask {
            Ok((ask, beat)) => stream::open(hub, who, id, ask, beat),
            Err(why) => Json(why.to(&id)).into_response(),
        };
    }
    let work = move || match method.as_str() {
        "events/poll" => polled(&hub, &params),
        "events/subscribe" => hub.subscribe(&who, &params, &Ask::read(&params)?),
        "events/unsubscribe" => hub.unsubscribe(&who, &params, &wanted(&params)?),
        _ => Err(Refusal::new(
            -32601,
            "The service does not know that method",
            Value::Null,
        )),
    };
    let done = tokio::task::spawn_blocking(work).await;
    let done = done.unwrap_or_else(|_| Err(Refusal::new(-32603, "The service failed on that call", Value::Null)));
    Json(done.map_or_else(|why| why.to(&id), |result| answer(&id, &result))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_says_what_it_wants_in_a_way_this_service_knows() {
        let read = |given: Value| Ask::read(&given);
        let good = read(json!({
            "name": "thread.run_settled", "cursor": null, "maxAgeMs": 1500,
            "arguments": {"threads": ["a"], "subagents": true},
        }));
        let good = good.unwrap();
        assert!(good.wanted.subagents && good.cursor.is_none() && good.since.is_some());
        assert_eq!(good.wanted.threads, Some(vec!["a".to_owned()]));
        let code = |given: Value| read(given).unwrap_err().code;
        assert_eq!(code(json!({"name": "thread.other"})), -32023);
        for bad in [
            json!({"threads": "a"}),
            json!({"threads": [1]}),
            json!({"other": 1}),
            json!({"subagents": "yes"}),
            json!([]),
        ] {
            assert_eq!(
                code(json!({"name": "pr.watch_wake", "arguments": bad})),
                -32602,
                "{bad}"
            );
        }
        assert_eq!(code(json!({"name": "pr.watch_wake", "cursor": 4})), -32602);
        assert_eq!(code(json!({"name": "pr.watch_wake", "maxAgeMs": -4})), -32602);
    }

    #[test]
    fn every_event_says_what_it_takes_and_gives() {
        let all = listed();
        let all = all["events"].as_array().unwrap();
        assert_eq!(all.len(), KINDS.len());
        for event in all {
            assert_eq!(event["inputSchema"]["additionalProperties"], false);
            assert!(event["payloadSchema"]["properties"]["project"].is_object(), "{event}");
        }
    }
}
