use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse as _, Response};
use serde_json::{Value, json};

use super::fill::Call;
use super::{End, No};
use crate::hub::Hub;

fn pairs(query: &str) -> BTreeMap<String, String> {
    let address = reqwest::Url::parse(&format!("http://localhost/?{query}"));
    address.map_or_default(|a| a.query_pairs().into_owned().collect())
}

fn call(query: Option<String>, headers: &HeaderMap, body: &Bytes) -> Call {
    let named = |(name, value): (&axum::http::HeaderName, &axum::http::HeaderValue)| {
        Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned()))
    };
    Call {
        headers: headers.iter().filter_map(named).collect(),
        query: pairs(&query.unwrap_or_default()),
        body: body.to_vec(),
        held: None,
    }
}

fn refused(no: &No) -> (StatusCode, Value) {
    let (status, why) = match no {
        No::Unknown => (StatusCode::NOT_FOUND, "no such address"),
        No::Unsigned => (StatusCode::UNAUTHORIZED, "the signature is wrong"),
        No::Often => (StatusCode::TOO_MANY_REQUESTS, "too often"),
        No::Broken(_) => (StatusCode::INTERNAL_SERVER_ERROR, "something went wrong"),
    };
    (status, json!({"error": why}))
}

/// Take a call for a linked computer, which fetches it when it is on.
pub async fn hold(
    State(hub): State<Arc<Hub>>,
    Path((place, key)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let call = call(query, &headers, &body);
    let done = tokio::task::spawn_blocking(move || hub.hold_call(&place, &key, &call)).await;
    let (status, said) = match done.unwrap_or_else(|_| Err(No::Broken("the service failed".into()))) {
        Ok(()) => (StatusCode::ACCEPTED, json!({"status": "held"})),
        Err(no) => refused(&no),
    };
    (status, Json(said)).into_response()
}

/// Take a call from another program. Its address is the only thing that lets it in, unless it also signs.
pub async fn serve(
    State(hub): State<Arc<Hub>>,
    Path(key): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let call = call(query, &headers, &body);
    let done = tokio::task::spawn_blocking(move || hub.called(&key, &call)).await;
    let (status, said) = match done.unwrap_or_else(|_| Err(No::Broken("the service failed".into()))) {
        Ok(End::Failed) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"error": "the task did not start"}),
        ),
        Ok(end) => (StatusCode::ACCEPTED, json!({"status": end})),
        Err(no) => refused(&no),
    };
    (status, Json(said)).into_response()
}
