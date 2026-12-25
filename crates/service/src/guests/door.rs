use std::collections::BTreeSet;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_SECURITY_POLICY, CONTENT_TYPE, COOKIE, REFERRER_POLICY, SET_COOKIE,
    X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event as Frame, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream;
use serde::{Deserialize, Serialize};
use shed_ui_core::{Body, Event, Item, Status, fmt};
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

use super::{LIFE, Share, TOTAL, draw};
use crate::hub::Hub;
use crate::outside::base;
use crate::{Error, fail};

const SAFE: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; \
    form-action 'none'; frame-ancestors 'none'; base-uri 'none'";
const SHOWN: usize = 200;
const SEAT: &str = "seat=";

#[derive(Serialize)]
struct Drawn {
    id: u64,
    html: String,
}

#[derive(Serialize)]
struct Sent {
    text: String,
}

#[derive(Serialize)]
struct Sight {
    title: String,
    busy: bool,
    asks: Option<String>,
    until: u64,
    all: bool,
    earlier: bool,
    items: Vec<Drawn>,
    sent: Vec<Sent>,
}

#[derive(Deserialize)]
struct Said {
    text: String,
    #[serde(default)]
    files: Vec<Enclosed>,
}

#[derive(Deserialize)]
struct Enclosed {
    name: String,
    size: usize,
}

type Sheet<'a> = (String, &'a [u8]);

fn seat(headers: &HeaderMap) -> Option<&str> {
    let all = headers.get(COOKIE)?.to_str().ok()?;
    all.split(';').find_map(|c| c.trim().strip_prefix(SEAT))
}

fn drawn(share: &Share, items: &[Item]) -> Vec<Drawn> {
    let at = format!("/guest/{}", share.id);
    let one = |item: &Item| Drawn {
        id: item.id,
        html: draw::item(item, &at),
    };
    items.iter().map(one).collect()
}

fn split(body: &[u8]) -> Result<(String, Vec<Sheet<'_>>), Error> {
    let torn = || Error("That message did not arrive whole".into());
    let end = body.iter().position(|b| *b == b'\n').ok_or_else(torn)?;
    let (head, rest) = body.split_at(end);
    let said: Said = serde_json::from_slice(head)?;
    let mut rest = rest.get(1..).unwrap_or_default();
    let mut files = Vec::new();
    for file in said.files {
        let (own, next) = rest.split_at_checked(file.size).ok_or_else(torn)?;
        files.push((file.name, own));
        rest = next;
    }
    if rest.is_empty() {
        Ok((said.text, files))
    } else {
        Err(torn())
    }
}

impl Hub {
    fn sight(&self, share: &Share, changed: Option<&BTreeSet<u64>>) -> Result<Sight, Error> {
        let mut world = self.world();
        let items = &world.fold(&share.thread)?.items;
        let from = items.len().saturating_sub(SHOWN);
        let shown = match changed {
            None => drawn(share, items.get(from..).unwrap_or_default()),
            Some(ids) => {
                let near: Vec<Item> = items.iter().filter(|i| ids.contains(&i.id)).cloned().collect();
                drawn(share, &near)
            }
        };
        let live = world.live(&share.thread)?;
        let asks = live.blocked().then(|| live.waiting()).flatten();
        let thread = &live.record.thread;
        Ok(Sight {
            title: thread.title.clone(),
            busy: thread.status.busy() && thread.status != Status::Approval,
            asks: asks.map(|a| a.heading().to_owned()),
            until: share.until(),
            all: changed.is_none(),
            earlier: from > 0,
            items: shown,
            sent: share.letters.iter().map(|l| Sent { text: l.whole() }).collect(),
        })
    }

    fn earlier(&self, share: &Share, before: u64) -> Result<Vec<Drawn>, Error> {
        let mut world = self.world();
        let items = &world.fold(&share.thread)?.items;
        let end = items.iter().position(|i| i.id == before).unwrap_or(0);
        let from = end.saturating_sub(SHOWN);
        Ok(drawn(share, items.get(from..end).unwrap_or_default()))
    }

    fn shown_file(&self, share: &Share, item: u64, at: usize) -> Result<(String, Vec<u8>), Error> {
        let gone = || Error("That file is not there".into());
        let body = {
            let mut world = self.world();
            let items = &world.fold(&share.thread)?.items;
            items.iter().find(|i| i.id == item).map(|i| i.body.clone())
        };
        match body.ok_or_else(gone)? {
            Body::User { files, .. } => {
                let upload = files.get(at).ok_or_else(gone)?;
                Ok((fmt::upload_name(upload).to_owned(), self.read_upload(upload)?))
            }
            Body::Assistant { text } => {
                let all = draw::pictures(&text);
                let path = all.get(at).filter(|p| fmt::is_picture(p)).ok_or_else(gone)?;
                Ok((fmt::upload_name(path).to_owned(), self.read_raw(&share.thread, path)?))
            }
            _ => Err(gone()),
        }
    }
}

fn refused(why: &str) -> Response {
    (StatusCode::FORBIDDEN, [(CACHE_CONTROL, "no-store")], why.to_owned()).into_response()
}

async fn off<T: Send + 'static>(run: impl FnOnce() -> Result<T, Error> + Send + 'static) -> Result<T, Error> {
    let done = tokio::task::spawn_blocking(run).await;
    done.unwrap_or_else(|_| fail("That did not work"))
}

async fn within<T: Send + 'static>(
    hub: Arc<Hub>,
    id: String,
    headers: &HeaderMap,
    run: impl FnOnce(&Hub, &Share) -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    let seat = seat(headers).map(str::to_owned);
    off(move || match hub.guest_at(&id, seat.as_deref()) {
        Some(share) => run(&hub, &share),
        None => fail("This link has ended"),
    })
    .await
}

async fn page() -> Response {
    let rules = [
        (CONTENT_SECURITY_POLICY, SAFE),
        (REFERRER_POLICY, "no-referrer"),
        (CACHE_CONTROL, "no-store"),
        (CONTENT_TYPE, "text/html; charset=utf-8"),
    ];
    (rules, include_str!("page.html")).into_response()
}

fn part(kind: &'static str, text: &'static str) -> Response {
    let rules = [(CONTENT_TYPE, kind), (CACHE_CONTROL, "no-cache")];
    (rules, text).into_response()
}

async fn enter(State(hub): State<Arc<Hub>>, Path(id): Path<String>, headers: HeaderMap, token: String) -> Response {
    let own = seat(&headers).map(str::to_owned);
    let known = id.clone();
    let done = off(move || hub.knock(&known, &token, own.as_deref())).await;
    match done {
        Err(e) => refused(&e.0),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Ok(Some(new)) => {
            let far = if base(&headers).starts_with("https") {
                "; Secure"
            } else {
                ""
            };
            let set = format!("{SEAT}{new}; Path=/guest/{id}; Max-Age={LIFE}; HttpOnly; SameSite=Strict{far}");
            (StatusCode::NO_CONTENT, [(SET_COOKIE, set)]).into_response()
        }
    }
}

async fn before(State(hub): State<Arc<Hub>>, Path((id, item)): Path<(String, u64)>, headers: HeaderMap) -> Response {
    match within(hub, id, &headers, move |hub, share| hub.earlier(share, item)).await {
        Ok(items) => Json(items).into_response(),
        Err(e) => refused(&e.0),
    }
}

fn kind(name: &str) -> Option<&'static str> {
    let name = name.to_lowercase();
    let known = [
        (".png", "image/png"),
        (".jpg", "image/jpeg"),
        (".jpeg", "image/jpeg"),
        (".gif", "image/gif"),
        (".webp", "image/webp"),
    ];
    known.iter().find(|(end, _)| name.ends_with(end)).map(|k| k.1)
}

async fn file(
    State(hub): State<Arc<Hub>>,
    Path((id, item, at)): Path<(String, u64, usize)>,
    headers: HeaderMap,
) -> Response {
    match within(hub, id, &headers, move |hub, share| hub.shown_file(share, item, at)).await {
        Ok((name, bytes)) => {
            let picture = kind(&name);
            let how = if picture.is_some() { "inline" } else { "attachment" };
            let rules = [
                (CONTENT_TYPE, picture.unwrap_or("application/octet-stream")),
                (CONTENT_DISPOSITION, how),
                (X_CONTENT_TYPE_OPTIONS, "nosniff"),
                (CONTENT_SECURITY_POLICY, "sandbox; default-src 'none'"),
                (CACHE_CONTROL, "private, no-store"),
            ];
            (rules, bytes).into_response()
        }
        Err(e) => refused(&e.0),
    }
}

async fn say(State(hub): State<Arc<Hub>>, Path(id): Path<String>, headers: HeaderMap, body: Bytes) -> Response {
    let done = within(hub, id, &headers, move |hub, share| {
        let (text, files) = split(&body)?;
        hub.receive(&share.id, &text, &files)
    });
    match done.await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, e.0).into_response(),
    }
}

#[derive(Default)]
struct News {
    all: bool,
    any: bool,
    items: BTreeSet<u64>,
}

impl News {
    fn hear(&mut self, thread: &str, event: &Event) {
        match event {
            Event::Resync => (self.all, self.any) = (true, true),
            Event::Item { thread: t, item } if t == thread => {
                self.any = true;
                self.items.insert(item.id);
            }
            Event::Delta { thread: t, item, .. } if t == thread => {
                self.any = true;
                self.items.insert(*item);
            }
            Event::Approval { thread: t, .. } if t == thread => self.any = true,
            Event::Thread { thread: t } if t.id == thread => self.any = true,
            _ => {}
        }
    }

    async fn gather(&mut self, thread: &str, receiver: &mut Receiver<(u64, Event)>) -> Option<()> {
        while !self.any {
            match tokio::time::timeout(Duration::from_secs(10), receiver.recv()).await {
                Err(_) => break,
                Ok(Ok((_, event))) => self.hear(thread, &event),
                Ok(Err(RecvError::Lagged(_))) => self.hear(thread, &Event::Resync),
                Ok(Err(RecvError::Closed)) => return None,
            }
        }
        loop {
            match receiver.try_recv() {
                Ok((_, event)) => self.hear(thread, &event),
                Err(TryRecvError::Lagged(_)) => self.hear(thread, &Event::Resync),
                Err(_) => return Some(()),
            }
        }
    }
}

async fn events(State(hub): State<Arc<Hub>>, Path(id): Path<String>, headers: HeaderMap) -> Response {
    let receiver = hub.listen();
    let own = seat(&headers).map(str::to_owned);
    let known = id.clone();
    let thread = within(Arc::clone(&hub), known, &headers, |_, share| Ok(share.thread.clone())).await;
    let thread = match thread {
        Ok(thread) => thread,
        Err(e) => return refused(&e.0),
    };
    let first = News {
        all: true,
        any: true,
        ..News::default()
    };
    let state = (hub, receiver, first);
    let frames = stream::unfold(state, move |(hub, mut receiver, mut news)| {
        let (id, own, thread) = (id.clone(), own.clone(), thread.clone());
        async move {
            news.gather(&thread, &mut receiver).await?;
            let own_hub = Arc::clone(&hub);
            let sight = off(move || {
                let Some(share) = own_hub.guest_at(&id, own.as_deref()) else {
                    return fail("This link has ended");
                };
                let changed = (!news.all).then_some(&news.items);
                own_hub.sight(&share, changed)
            });
            let frame = Frame::default().json_data(sight.await.ok()?).ok()?;
            tokio::time::sleep(Duration::from_millis(150)).await;
            Some((Ok::<_, Infallible>(frame), (hub, receiver, News::default())))
        }
    });
    (
        [(CACHE_CONTROL, "no-store")],
        Sse::new(frames).keep_alive(KeepAlive::default()),
    )
        .into_response()
}

/// What a guest reaches. Everything but the empty page needs the seat of the link.
pub fn router() -> Router<Arc<Hub>> {
    Router::new()
        .route(
            "/guest/page.js",
            get(async || part("text/javascript", include_str!("page.js"))),
        )
        .route(
            "/guest/page.css",
            get(async || part("text/css", include_str!("page.css"))),
        )
        .route("/guest/{id}", get(page))
        .route("/guest/{id}/enter", post(enter).layer(DefaultBodyLimit::max(200)))
        .route("/guest/{id}/events", get(events))
        .route("/guest/{id}/before/{item}", get(before))
        .route("/guest/{id}/file/{item}/{at}", get(file))
        .route(
            "/guest/{id}/say",
            post(say).layer(DefaultBodyLimit::max(TOTAL + (256 << 10))),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_arrives_whole_with_its_files_or_not_at_all() {
        let head = br#"{"text":"Hi","files":[{"name":"a","size":2},{"name":"b","size":1}]}"#;
        let with = |rest: &[u8]| [head.as_slice(), rest].concat();
        let body = with(b"\nxyz");
        let (text, files) = split(&body).unwrap();
        assert_eq!(text, "Hi");
        assert_eq!(files, [("a".to_owned(), &b"xy"[..]), ("b".to_owned(), &b"z"[..])]);
        for torn in [&b"\nxy"[..], b"\nxyzz", b""] {
            assert!(split(&with(torn)).is_err());
        }
    }
}
