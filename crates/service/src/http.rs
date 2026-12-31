use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::sse::{Event as Frame, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use futures_util::{Stream, stream};
use shed_ui_core::call::{APP, Failure, PairRequest, Paired};
use shed_ui_core::fmt::UPLOAD_LIMIT;
use shed_ui_core::{Command, Event, Reply};
use tokio::sync::broadcast::error::RecvError;

use crate::Error;
use crate::gone::WithHome;
use crate::health::Level;
use crate::hub::Hub;

#[derive(Clone)]
struct Who(String);

fn app(device: &str, headers: &HeaderMap) -> Option<String> {
    let name = headers
        .get(APP)
        .and_then(|v| v.to_str().ok())
        .filter(|n| n.len() <= 64)?;
    Some(format!("{device} {name}"))
}

pub fn refuse(status: StatusCode, why: impl Into<String>) -> Response {
    (status, Json(Failure { error: why.into() })).into_response()
}

/// The service's HTTP API. Every route but `health` and `pair` needs a device's token.
pub fn router(hub: Arc<Hub>) -> Router {
    Router::new()
        .route("/api/v1/snapshot", get(snapshot))
        .route("/api/v1/call", post(call))
        .route("/api/v1/stream", get(events))
        .route(
            "/api/v1/upload/{name}",
            post(upload).layer(DefaultBodyLimit::max(UPLOAD_LIMIT)),
        )
        .route("/api/v1/upload/{id}/{name}", get(uploaded))
        .route("/api/v1/file/{thread}/{*path}", get(file))
        .route("/api/v1/tunnel/{port}", get(tunnel))
        .route("/api/v1/glass/{kind}/{name}", get(crate::glass::serve))
        .layer(from_fn_with_state(Arc::clone(&hub), check))
        .route("/api/v1/pair", post(pair))
        .route("/mcp/{thread}", post(crate::own::serve))
        .merge(outside())
        .route(
            "/relay/{thread}/{server}",
            post(crate::relay::serve).layer(DefaultBodyLimit::max(UPLOAD_LIMIT)),
        )
        .route(
            "/hook/{key}",
            post(crate::hooks::serve).layer(DefaultBodyLimit::max(1 << 20)),
        )
        .route(
            "/hook/{place}/{key}",
            post(crate::hooks::hold).layer(DefaultBodyLimit::max(1 << 20)),
        )
        .route("/signed-in", get(crate::oauth::back))
        .route("/api/v1/health", get(|| async { "shed-ui" }))
        .with_state(hub)
}

fn outside() -> Router<Arc<Hub>> {
    use crate::outside::{about, enter, given, join, part, register, resource, serve, ticket};
    let near = DefaultBodyLimit::max(64 << 10);
    Router::new()
        .route("/mcp", post(serve))
        .route("/.well-known/oauth-protected-resource", get(resource))
        .route("/.well-known/oauth-protected-resource/mcp", get(resource))
        .route("/.well-known/oauth-authorization-server", get(about))
        .route("/outside/register", post(register).layer(near))
        .route("/outside/enter", get(enter).post(given).layer(near))
        .route("/outside/token", post(ticket).layer(near))
        .route("/outside/link", post(join).delete(part).layer(near))
        .route("/outside/bring", post(crate::far::bring))
        .route("/outside/bring/asking", post(crate::far::bring))
        .route("/outside/brought", post(crate::far::brought).layer(near))
        .route("/outside/helpers", post(crate::far::helpers))
        .route("/outside/list", post(crate::far::list))
        .route("/outside/held", post(crate::hooks::fetch).delete(crate::hooks::release))
        .route("/outside/file/{name}", post(crate::far::take_file))
}

async fn check(State(hub): State<Arc<Hub>>, mut request: Request, next: Next) -> Response {
    let header = request.headers().get(AUTHORIZATION).and_then(|v| v.to_str().ok());
    let token = header.and_then(|v| v.strip_prefix("Bearer "));
    let Some(device) = token.and_then(|t| hub.device(t)) else {
        return refuse(StatusCode::UNAUTHORIZED, "This device is not paired");
    };
    request.extensions_mut().insert(Who(device));
    next.run(request).await
}

async fn snapshot(State(hub): State<Arc<Hub>>) -> Json<WithHome> {
    let snapshot = tokio::task::spawn_blocking(move || hub.snapshot()).await;
    Json(snapshot.unwrap_or_default().into())
}

async fn call(
    State(hub): State<Arc<Hub>>,
    Extension(Who(device)): Extension<Who>,
    headers: HeaderMap,
    command: Result<Json<Command>, JsonRejection>,
) -> Response {
    let Json(command) = match command {
        Ok(command) => command,
        Err(why) => {
            let gone = crate::gone::refusal(&why);
            return gone.map_or_else(
                || why.into_response(),
                |gone| refuse(StatusCode::UNPROCESSABLE_ENTITY, gone),
            );
        }
    };
    let area = command.area();
    let own = Arc::clone(&hub);
    let by = app(&device, &headers).filter(|_| matches!(command, Command::Terminal(_)));
    let device = by.unwrap_or(device);
    let once = headers.get("x-once").and_then(|v| v.to_str().ok()).map(str::to_owned);
    let named = once.is_some();
    let done = tokio::task::spawn_blocking(move || match once {
        Some(once) => own.call_once(command, &device, &once),
        None => own.call(command, &device),
    })
    .await;
    match done.unwrap_or_else(|_| Err(Error("The service failed on that command".into()))) {
        Ok(reply) => Json(reply).into_response(),
        Err(e) => {
            hub.health.journal.write(Level::Bad, &format!("{area}: {}", e.0));
            let status = if named && e.is_own() {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::UNPROCESSABLE_ENTITY
            };
            refuse(status, e.0)
        }
    }
}

async fn upload(State(hub): State<Arc<Hub>>, Path(name): Path<String>, body: Bytes) -> Response {
    let done = tokio::task::spawn_blocking(move || hub.keep_upload(&name, &body)).await;
    match done.unwrap_or_else(|_| Err(Error("The upload failed".into()))) {
        Ok(text) => Json(Reply::Text { text }).into_response(),
        Err(e) => refuse(StatusCode::SERVICE_UNAVAILABLE, e.0),
    }
}

async fn bytes(read: impl FnOnce() -> Result<Vec<u8>, Error> + Send + 'static) -> Response {
    let done = tokio::task::spawn_blocking(read).await;
    match done.unwrap_or_else(|_| Err(Error("Reading the file failed".into()))) {
        Ok(bytes) => bytes.into_response(),
        Err(e) => refuse(StatusCode::NOT_FOUND, e.0),
    }
}

async fn uploaded(State(hub): State<Arc<Hub>>, Path((id, name)): Path<(String, String)>) -> Response {
    bytes(move || hub.read_upload(&format!("{id}/{name}"))).await
}

async fn file(State(hub): State<Arc<Hub>>, Path((thread, path)): Path<(String, String)>) -> Response {
    bytes(move || hub.read_raw(&thread, &path)).await
}

async fn tunnel(
    State(hub): State<Arc<Hub>>,
    Extension(Who(device)): Extension<Who>,
    Path(port): Path<u16>,
    request: Request,
) -> Response {
    match crate::tunnel::open(hub, device, port, request).await {
        Ok(response) => response,
        Err((status, why)) => refuse(status, why),
    }
}

async fn pair(State(hub): State<Arc<Hub>>, Json(ask): Json<PairRequest>) -> Response {
    let host = hub.config.called();
    let done = tokio::task::spawn_blocking(move || hub.pair(&ask.code, &ask.name)).await;
    match done.unwrap_or_else(|_| Err(Error("Pairing failed".into()))) {
        Ok(token) => Json(Paired { token, host }).into_response(),
        Err(e) => refuse(StatusCode::FORBIDDEN, e.0),
    }
}

fn frame(number: u64, event: &Event) -> Frame {
    Frame::default()
        .id(number.to_string())
        .json_data(event)
        .unwrap_or_default()
}

async fn events(
    State(hub): State<Arc<Hub>>,
    Extension(Who(device)): Extension<Who>,
    headers: HeaderMap,
) -> Sse<impl Stream<Item = Result<Frame, Infallible>>> {
    hub.known_at(&crate::outside::base(&headers));
    let named = app(&device, &headers);
    let by = named.clone().unwrap_or_else(|| device.clone());
    let seat = named.map(|app| hub.sits(app));
    let receiver = hub.listen();
    let first = stream::once(async { Ok(frame(0, &Event::Resync)) });
    let rest = stream::unfold(
        (hub, device, by, seat, receiver),
        |(hub, device, by, seat, mut receiver)| async move {
            loop {
                let next = tokio::time::timeout(Duration::from_secs(10), receiver.recv()).await;
                if !hub.knows(&device) {
                    return None;
                }
                let (number, event) = match next {
                    Err(_) => continue,
                    Ok(Ok(event)) => event,
                    Ok(Err(RecvError::Lagged(_))) => (0, Event::Resync),
                    Ok(Err(RecvError::Closed)) => return None,
                };
                if matches!(&event, Event::Screen { terminal, .. } if !hub.watches(&by, terminal)) {
                    continue;
                }
                return Some((Ok(frame(number, &event)), (hub, device, by, seat, receiver)));
            }
        },
    );
    Sse::new(stream::StreamExt::chain(first, rest)).keep_alive(KeepAlive::default())
}
