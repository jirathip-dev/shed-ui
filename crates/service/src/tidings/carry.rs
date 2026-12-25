use std::io::Read as _;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use super::post::{Post, signed};
use super::reach::Near;
use super::speak::Refusal;
use super::stream::LOOK;
use crate::auth::{hash, new_token};
use crate::hub::Hub;
use crate::{Error, now};

const TRIES: [u64; 6] = [0, 1, 4, 16, 64, 256];

/// One call, with the name it keeps when it is tried again.
#[derive(Clone)]
pub struct Envelope {
    name: String,
    body: String,
}

impl Envelope {
    pub fn new(kind: Option<&str>, body: String) -> Result<Self, Error> {
        let kind = kind.map_or_default(|k| format!("{k}_"));
        let name = format!("msg_{kind}{}", new_token()?);
        Ok(Self { name, body })
    }

    fn send(&self, near: &Near, post: &Post, id: &str) -> Result<reqwest::blocking::Response, &'static str> {
        let at = now();
        let headers = [
            ("webhook-id", self.name.clone()),
            ("webhook-timestamp", at.to_string()),
            ("webhook-signature", signed(&post.secrets(), &self.name, at, &self.body)),
            ("x-mcp-subscription-id", id.to_owned()),
        ];
        near.send(&post.url, &headers, self.body.clone())
    }
}

/// Send a riddle that only an address that wants the calls answers.
pub fn prove(near: &Near, post: &Post, id: &str, letter: &Envelope, nonce: &str) -> Result<(), &'static str> {
    let answer = letter
        .send(near, post, id)
        .map_err(|why| if why == "gone" { "http_4xx" } else { why })?;
    let mut said = String::new();
    answer
        .take(8 << 10)
        .read_to_string(&mut said)
        .map_err(|_| "challenge_failed")?;
    let said: Value = serde_json::from_str(&said).unwrap_or_default();
    let echo = said.get("challenge").and_then(Value::as_str).unwrap_or_default();
    if hash(echo) == hash(nonce) {
        Ok(())
    } else {
        Err("challenge_failed")
    }
}

impl Hub {
    fn try_once(&self, id: &str, born: &str, letter: &Envelope) -> Option<bool> {
        let posts = &self.gate.log.posts;
        let post = posts.get(id, born)?;
        let done = letter.send(&self.near(), &post, id).map(drop);
        posts.change(id, born, |post| match done {
            Ok(()) => (post.health.last, post.health.error, post.health.since) = (Some(now()), None, None),
            Err(why) => {
                post.health.error = Some(if why == "gone" { "http_4xx" } else { why });
                post.health.since = post.health.since.or(Some(now()));
            }
        });
        Some(matches!(done, Ok(()) | Err("gone")))
    }

    /// Whether an app may still listen.
    pub async fn still_in(self: &Arc<Self>, who: &str) -> bool {
        let (hub, who) = (Arc::clone(self), who.to_owned());
        let known = tokio::task::spawn_blocking(move || hub.admits(&who)).await;
        known.unwrap_or(false)
    }
}

async fn bring(hub: &Arc<Hub>, id: &str, born: &str, kind: Option<&str>, body: Value) -> Option<()> {
    let letter = Envelope::new(kind, body.to_string()).ok()?;
    for wait in TRIES {
        sleep(Duration::from_secs(wait)).await;
        let who = hub.gate.log.posts.get(id, born)?.who;
        if !hub.still_in(&who).await {
            return Some(());
        }
        let (own, letter) = (Arc::clone(hub), letter.clone());
        let (id, born) = (id.to_owned(), born.to_owned());
        let done = tokio::task::spawn_blocking(move || own.try_once(&id, &born, &letter)).await;
        if done.ok()?? {
            break;
        }
    }
    Some(())
}

async fn part(hub: Arc<Hub>, id: String, born: String) -> Option<()> {
    let body = json!({"type": "terminated", "error": Refusal::removed().told()}).to_string();
    let letter = Envelope::new(Some("terminated"), body).ok()?;
    let work = move || {
        hub.try_once(&id, &born, &letter);
        hub.gate.log.posts.drop(&id, &born);
    };
    tokio::task::spawn_blocking(work).await.ok()
}

/// Call an address about every event it wants, one after another, until it wants no more.
pub async fn deliver(hub: Arc<Hub>, id: String, born: String) -> Option<()> {
    let log = &hub.gate.log;
    let mut bell = log.bell();
    loop {
        let post = log.posts.get(&id, &born)?;
        if !hub.still_in(&post.who).await {
            return part(Arc::clone(&hub), id, born).await;
        }
        bell.mark_unchanged();
        let passed = |cursor: String| log.posts.change(&id, &born, |p| p.cursor = cursor);
        let Some(batch) = log.read(&post.cursor, &post.wanted, 1) else {
            let (cursor, _) = log.start(Some(&post.cursor), None);
            let gap = json!({"type": "gap", "cursor": cursor});
            bring(&hub, &id, &born, Some("gap"), gap).await?;
            passed(cursor);
            continue;
        };
        for tiding in &batch.all {
            let mut told = tiding.told();
            told.as_object_mut()?.insert("cursor".into(), json!(log.after(tiding)));
            bring(&hub, &id, &born, None, told).await?;
        }
        passed(batch.cursor);
        if !batch.more {
            timeout(LOOK, bell.changed()).await.ok();
        }
    }
}
