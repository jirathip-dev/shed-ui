use std::collections::BTreeMap;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use shed_ui_core::applet::{Csp, Kept, Offered, unfold};
use shed_ui_core::{Applet, Body};
use tokio::sync::Notify;

use super::{Said, Sent, Shown};
use crate::hub::Hub;
use crate::own::text;
use crate::{Error, fail};

const ROUND: Duration = Duration::from_secs(20);
const GONE: Duration = Duration::from_secs(30);
const ANSWER: Duration = Duration::from_mins(5);

/// The relays that wait for work, by thread and server.
pub type Lines = Mutex<BTreeMap<(String, String), Line>>;

pub struct Line {
    seen: Instant,
    out: Vec<Sent>,
    waits: BTreeMap<String, Sender<Value>>,
    bell: Arc<Notify>,
}

fn offered(tool: &Value) -> Offered {
    let name = text(tool, "name");
    let titles = [
        text(tool, "title"),
        tool.pointer("/annotations/title").and_then(Value::as_str).unwrap_or(""),
    ];
    let title = titles.into_iter().find(|t| !t.is_empty()).unwrap_or(name);
    let seen = tool.pointer("/_meta/ui/visibility").and_then(Value::as_array);
    Offered {
        name: name.to_owned(),
        title: title.to_owned(),
        reads: tool.pointer("/annotations/readOnlyHint") == Some(&Value::Bool(true)),
        open: seen.is_none_or(|all| all.iter().any(|who| who == "app")),
    }
}

impl Hub {
    fn line<T>(&self, thread: &str, server: &str, with: impl FnOnce(&mut Line) -> T) -> T {
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        let line = lines.entry((thread.to_owned(), server.to_owned()));
        with(line.or_insert_with(|| Line {
            seen: Instant::now(),
            out: Vec::new(),
            waits: BTreeMap::new(),
            bell: Arc::default(),
        }))
    }

    async fn next_asked(&self, thread: &str, server: &str) -> Vec<Sent> {
        let (now, bell) = self.line(thread, server, |line| {
            line.seen = Instant::now();
            (std::mem::take(&mut line.out), Arc::clone(&line.bell))
        });
        if !now.is_empty() || tokio::time::timeout(ROUND, bell.notified()).await.is_err() {
            return now;
        }
        self.line(thread, server, |line| {
            line.seen = Instant::now();
            std::mem::take(&mut line.out)
        })
    }

    /// Ask a thread's server something, through the relay its agent runs. The answer has a `result` or an `error`.
    pub fn ask_server(&self, thread: &str, server: &str, method: &str, params: Value) -> Result<Value, Error> {
        let key = (thread.to_owned(), server.to_owned());
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(line) = lines.get_mut(&key).filter(|l| l.seen.elapsed() < GONE) else {
            return fail("The agent is not running now. Send it a message to use this view again");
        };
        let id = crate::auth::new_id()?;
        let (tell, hear) = channel();
        line.waits.insert(id.clone(), tell);
        line.out.push(Sent {
            id: id.clone(),
            method: method.to_owned(),
            params,
        });
        line.bell.notify_one();
        drop(lines);
        let answer = hear.recv_timeout(ANSWER);
        self.line(thread, server, |line| line.waits.remove(&id));
        answer.map_err(|_| Error("The server took too long".into()))
    }

    fn show_view(&self, thread: &str, server: &str, shown: Shown) -> Result<(), Error> {
        let page = &shown.resource;
        if !text(page, "mimeType").starts_with("text/html") {
            return fail("That view is not a page");
        }
        let html = page.get("text").and_then(Value::as_str).map(str::to_owned);
        let blob = || String::from_utf8(unfold(text(page, "blob"))?).ok();
        let html = html.or_else(blob).ok_or_else(|| Error("That view is empty".into()))?;
        let csp = page.pointer("/_meta/ui/csp").cloned().unwrap_or_default();
        let csp: Option<Csp> = serde_json::from_value(csp).unwrap_or_default();
        let title = offered(&shown.tool).title;
        let kept = Kept {
            html,
            csp: csp.unwrap_or_default(),
            tool: shown.tool,
            input: shown.input,
            result: shown.result,
            tools: shown.tools.iter().map(offered).collect(),
        };
        let applet = Applet {
            title,
            server: server.to_owned(),
            file: self.keep_upload("view.json", &serde_json::to_vec(&kept)?)?,
        };
        self.world().say(thread, &|e| self.emit(e), Body::Applet(applet))?;
        Ok(())
    }
}

/// What the relay of one server of a thread's agent says and waits for.
pub async fn serve(
    State(hub): State<Arc<Hub>>,
    Path((thread, server)): Path<(String, String)>,
    headers: HeaderMap,
    Json(said): Json<Said>,
) -> Response {
    if !hub.is_agent_of(&thread, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match said {
        Said::Wait => return Json(hub.next_asked(&thread, &server).await).into_response(),
        Said::Did { id, answer } => {
            if let Some(tell) = hub.line(&thread, &server, |line| line.waits.remove(&id)) {
                tell.send(answer).ok();
            }
        }
        Said::Sign { held } => {
            let work = move || hub.renew(&thread, &server, held.map(|h| *h));
            return Json(tokio::task::spawn_blocking(work).await.unwrap_or_default()).into_response();
        }
        Said::Show(shown) => {
            let done = tokio::task::spawn_blocking(move || hub.show_view(&thread, &server, *shown)).await;
            if !matches!(done, Ok(Ok(()))) {
                return StatusCode::UNPROCESSABLE_ENTITY.into_response();
            }
        }
    }
    Json(Vec::<Sent>::new()).into_response()
}
