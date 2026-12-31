use std::cell::RefCell;
use std::convert::Infallible;
use std::sync::{Arc, Weak};

use axum::Json;
use axum::extract::{Path, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use serde_json::{Value, json};

use super::{OWN, listed, reaches};
use crate::auth::hash;
use crate::hub::Hub;

const PROTOCOL: &str = "2025-06-18";

thread_local! {
    static ASKED: RefCell<Option<Weak<()>>> = const { RefCell::new(None) };
}

/// Whether the client still waits for the answer of the tool that runs here.
pub fn awaited() -> bool {
    ASKED.with_borrow(|a| a.as_ref().is_none_or(|a| a.strong_count() > 0))
}

/// The answer to a message of the protocol.
pub fn answer(id: &Value, result: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn refusal(id: &Value, code: i32, why: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": why}})
}

fn lacks(given: &Value, key: &str) -> bool {
    match given.get(key) {
        None | Some(Value::Null) => true,
        Some(Value::String(text)) => text.trim().is_empty(),
        Some(_) => false,
    }
}

/// The first parameter that is missing.
pub fn lacking<'a>(needs: &[&'a str], given: &Value) -> Option<&'a str> {
    needs.iter().copied().find(|n| lacks(given, n))
}

fn run(hub: &Arc<Hub>, thread: &str, params: &Value) -> Value {
    let name = super::text(params, "name");
    let given = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let done = match hub.own_tools(thread).find(|t| t.name == name) {
        None => Err("There is no such tool".to_owned()),
        Some(tool) if (reaches(tool.name) || !super::text(&given, "computer").is_empty()) && hub.bounded(thread) => {
            Err(
                "Another computer started this thread over a link without full access, so it may not do this"
                    .to_owned(),
            )
        }
        Some(tool) => match lacking(tool.needs, &given) {
            Some(lacking) => Err(format!("Give {lacking}")),
            None => crate::gone::refuse_tool(tool.name, &given)
                .and_then(|()| {
                    let far = crate::far::carried(hub, thread, tool.name, &given);
                    far.unwrap_or_else(|| (tool.run)(hub, thread, &given))
                })
                .map_err(|e| e.0),
        },
    };
    let failed = done.is_err();
    let text = done.unwrap_or_else(|why| why);
    json!({"content": [{"type": "text", "text": text}], "isError": failed})
}

impl Hub {
    /// Whether a request comes from the agent of `thread`.
    pub fn is_agent_of(&self, thread: &str, headers: &HeaderMap) -> bool {
        let pass = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok());
        let pass = pass.and_then(|v| v.strip_prefix("Bearer ")).unwrap_or_default();
        hash(pass) == hash(&self.pass(thread)) && self.world().thread(thread).is_ok()
    }
}

/// One message of the Model Context Protocol from a thread's agent.
pub async fn serve(
    State(hub): State<Arc<Hub>>,
    Path(thread): Path<String>,
    headers: HeaderMap,
    Json(message): Json<Value>,
) -> Response {
    if !hub.is_agent_of(&thread, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let linked = !hub.computers().is_empty();
    let all: Vec<Value> = hub.own_tools(&thread).map(|t| listed(t, linked)).collect();
    talk(&message, &json!({"tools": {}}), &all, move |params| {
        run(&hub, &thread, params)
    })
}

/// Answer one message of the protocol, with what this server can, its tools and what runs them.
pub fn talk(
    message: &Value,
    can: &Value,
    tools: &[Value],
    run: impl FnOnce(&Value) -> Value + Send + 'static,
) -> Response {
    let Some(id) = message.get("id").cloned() else {
        return StatusCode::ACCEPTED.into_response();
    };
    let params = message.get("params").cloned().unwrap_or_default();
    match super::text(message, "method") {
        "initialize" => {
            let version = Some(super::text(&params, "protocolVersion")).filter(|v| !v.is_empty());
            let about = json!({
                "protocolVersion": version.unwrap_or(PROTOCOL),
                "capabilities": can,
                "serverInfo": {"name": OWN, "version": env!("CARGO_PKG_VERSION")},
            });
            Json(answer(&id, &about)).into_response()
        }
        "ping" => Json(answer(&id, &json!({}))).into_response(),
        "tools/list" => Json(answer(&id, &json!({"tools": tools}))).into_response(),
        "tools/call" => {
            let work = async move {
                let waits = Arc::new(());
                let asked = Arc::downgrade(&waits);
                let done = tokio::task::spawn_blocking(move || {
                    ASKED.set(Some(asked));
                    let said = run(&params);
                    ASKED.set(None);
                    said
                });
                let done = done.await;
                drop(waits);
                let message = done.map_or_else(
                    |_| refusal(&id, -32603, "The service failed on that call"),
                    |result| answer(&id, &result),
                );
                Ok::<_, Infallible>(Event::default().event("message").data(message.to_string()))
            };
            Sse::new(stream::once(work))
                .keep_alive(KeepAlive::default())
                .into_response()
        }
        _ => Json(refusal(&id, -32601, "The service does not know that method")).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt as _;
    use std::sync::mpsc::channel;

    #[test]
    fn a_tool_knows_whether_its_client_still_waits() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let _here = runtime.enter();
        for stays in [true, false] {
            let ((began, begins), (go, goes), (tell, told)) = (channel(), channel(), channel());
            let ask = json!({"id": 1, "method": "tools/call", "params": {}});
            let answer = talk(&ask, &json!({}), &[], move |_| {
                began.send(()).unwrap();
                goes.recv().unwrap();
                tell.send(awaited()).unwrap();
                json!({})
            });
            let mut body = answer.into_body().into_data_stream();
            let reading = runtime.spawn(async move { while body.next().await.is_some() {} });
            begins.recv().unwrap();
            if !stays {
                reading.abort();
                assert!(runtime.block_on(reading).unwrap_err().is_cancelled());
            }
            go.send(()).unwrap();
            assert_eq!(told.recv().unwrap(), stays);
        }
        assert!(awaited());
    }
}
