use std::convert::Infallible;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use serde_json::{Value, json};

use super::{OWN, listed};
use crate::auth::hash;
use crate::hub::Hub;

const PROTOCOL: &str = "2025-06-18";

fn answer(id: &Value, result: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn refusal(id: &Value, code: i32, why: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": why}})
}

fn run(hub: &Arc<Hub>, thread: &str, params: &Value) -> Value {
    let name = super::text(params, "name");
    let given = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let done = match hub.own_tools().find(|t| t.name == name) {
        None => Err("There is no such tool".to_owned()),
        Some(tool) => match tool.needs.iter().find(|n| super::text(&given, n).is_empty()) {
            Some(lacking) => Err(format!("Give {lacking}")),
            None => (tool.run)(hub, thread, &given).map_err(|e| e.0),
        },
    };
    let failed = done.is_err();
    let text = done.unwrap_or_else(|why| why);
    json!({"content": [{"type": "text", "text": text}], "isError": failed})
}

/// One message of the Model Context Protocol from a thread's agent.
pub async fn serve(
    State(hub): State<Arc<Hub>>,
    Path(thread): Path<String>,
    headers: HeaderMap,
    Json(message): Json<Value>,
) -> Response {
    let pass = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok());
    let pass = pass.and_then(|v| v.strip_prefix("Bearer ")).unwrap_or_default();
    if hash(pass) != hash(&hub.pass(&thread)) || hub.world().thread(&thread).is_err() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(id) = message.get("id").cloned() else {
        return StatusCode::ACCEPTED.into_response();
    };
    let params = message.get("params").cloned().unwrap_or_default();
    match super::text(&message, "method") {
        "initialize" => {
            let version = Some(super::text(&params, "protocolVersion")).filter(|v| !v.is_empty());
            let about = json!({
                "protocolVersion": version.unwrap_or(PROTOCOL),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": OWN, "version": env!("CARGO_PKG_VERSION")},
            });
            Json(answer(&id, &about)).into_response()
        }
        "ping" => Json(answer(&id, &json!({}))).into_response(),
        "tools/list" => {
            let all: Vec<Value> = hub.own_tools().map(listed).collect();
            Json(answer(&id, &json!({"tools": all}))).into_response()
        }
        "tools/call" => {
            let work = async move {
                let done = tokio::task::spawn_blocking(move || run(&hub, &thread, &params)).await;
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
