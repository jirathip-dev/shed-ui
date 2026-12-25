use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::time::timeout;

use super::speak::{Ask, Refusal};
use crate::hub::Hub;
use crate::outside::Outsider;

const BEAT_MS: u64 = 30_000;
/// The longest an open line goes on without a look at whether the app may still listen.
pub const LOOK: Duration = Duration::from_secs(5);

struct Line {
    hub: Arc<Hub>,
    who: String,
    id: Value,
    ask: Ask,
    beat: u64,
    out: mpsc::Sender<Value>,
}

/// Open a line on which an app hears of events as they happen.
pub fn open(hub: Arc<Hub>, who: Outsider, id: Value, ask: Ask, beat: Option<u64>) -> Response {
    let (out, heard) = mpsc::channel(16);
    let line = Line {
        hub,
        who: who.id,
        id,
        ask,
        beat: beat.unwrap_or(BEAT_MS).clamp(1_000, 60_000),
        out,
    };
    tokio::spawn(line.follow());
    let all = futures_util::stream::unfold(heard, |mut heard| async {
        let next = heard.recv().await?;
        let event = Event::default().event("message").data(next.to_string());
        Some((Ok::<_, Infallible>(event), heard))
    });
    Sse::new(all).into_response()
}

impl Line {
    fn meta(&self) -> Value {
        json!({"io.modelcontextprotocol/subscriptionId": self.id})
    }

    async fn say(&self, what: &str, mut params: Value) -> Option<()> {
        params.as_object_mut()?.insert("_meta".into(), self.meta());
        let method = format!("notifications/events/{what}");
        let said = json!({"jsonrpc": "2.0", "method": method, "params": params});
        self.out.send(said).await.ok()
    }

    async fn active(&self, from: Option<&str>) -> Option<String> {
        let since = self.ask.since.filter(|_| from == self.ask.cursor.as_deref());
        let (cursor, gap) = self.hub.gate.log.start(from, since);
        let params = json!({"cursor": cursor, "truncated": gap, "heartbeatMs": self.beat});
        self.say("active", params).await?;
        Some(cursor)
    }

    async fn end(&self) -> Option<()> {
        let why = json!({"error": Refusal::removed().told()});
        self.say("terminated", why).await?;
        let result = json!({"resultType": "complete", "_meta": self.meta()});
        let last = json!({"jsonrpc": "2.0", "id": self.id, "result": result});
        self.out.send(last).await.ok()
    }

    async fn follow(self) -> Option<()> {
        let log = &self.hub.gate.log;
        let mut bell = log.bell();
        let mut cursor = self.active(self.ask.cursor.as_deref()).await?;
        let beat = Duration::from_millis(self.beat);
        let mut last = Instant::now();
        loop {
            if !self.hub.still_in(&self.who).await {
                return self.end().await;
            }
            bell.mark_unchanged();
            let Some(batch) = log.read(&cursor, &self.ask.wanted, 50) else {
                cursor = self.active(Some(&cursor)).await?;
                continue;
            };
            for tiding in &batch.all {
                let mut told = tiding.told();
                told.as_object_mut()?.insert("cursor".into(), json!(log.after(tiding)));
                self.say("event", told).await?;
                last = Instant::now();
            }
            cursor = batch.cursor;
            if batch.more {
                continue;
            }
            if last.elapsed() >= beat {
                self.say("heartbeat", json!({"cursor": cursor})).await?;
                last = Instant::now();
            }
            let wait = beat.saturating_sub(last.elapsed()).min(LOOK);
            tokio::select! {
                () = self.out.closed() => return None,
                _ = timeout(wait, bell.changed()) => {}
            }
        }
    }
}
