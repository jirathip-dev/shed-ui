use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use serde::{Deserialize, Serialize};
use shed_ui_core::Stand;

use super::errand::Entry;
use super::given;
use crate::hub::Hub;

const LONGEST: u64 = 10;
const LOOK: Duration = Duration::from_secs(5);
/// How many threads one look asks after.
pub const AT_ONCE: usize = 100;
const LONG: usize = 200;
const LARGE: usize = 1 << 20;

/// What a computer that started a thread here may know of it all the time.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sight {
    pub thread: String,
    pub title: String,
    pub agent: String,
    pub model: Option<String>,
    pub stand: Stand,
    /// The number of its turn, for stopping only that one.
    pub turn: u64,
}

/// What it knows already.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Known {
    pub sight: Option<Sight>,
    /// The last event of the log that it has saved.
    pub after: u64,
    /// The names of what it sent and does not know to have arrived.
    pub open: Vec<String>,
}

/// What a computer asks about the threads it started here, by the names it gave them.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// How many seconds to wait for a change.
    pub wait: u64,
    pub known: BTreeMap<String, Known>,
}

/// How a thread stands, for how many seconds, since the clocks of two computers differ, and what happened to it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    #[serde(flatten)]
    pub sight: Sight,
    #[serde(default)]
    pub secs: u64,
    #[serde(default)]
    pub log: Vec<Entry>,
    /// The number of the last event there is.
    #[serde(default)]
    pub last: u64,
    /// Which of the names it asked for have arrived.
    #[serde(default)]
    pub took: Vec<String>,
}

/// The threads that are there, by the names they were asked for.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Told {
    pub found: BTreeMap<String, Found>,
}

/// The name under which a start or a message of another computer is known here.
pub fn start_name(from: &str, once: &str) -> String {
    format!("start {from} {}", once.chars().take(LONG).collect::<String>())
}

impl Hub {
    fn sight(&self, from: &str, name: &str, known: &Known) -> Option<Found> {
        let thread = self.started(&start_name(from, name)).ok()??;
        let mut world = self.world();
        let record = &mut world.live(&thread.id).ok()?.record;
        let own = record.by.as_deref() == Some(from);
        let last = record.log.last().map_or(0, |e| e.n);
        if own {
            record.log.retain(|e| e.n > known.after || e.n == last);
        }
        let (thread, stand) = (&record.thread, record.outlook());
        let exact = own || stand.over() || matches!(stand, Stand::NeedsYou | Stand::Starting);
        let took = known.open.iter().filter(|n| record.took.contains(&start_name(from, n)));
        let new = record.log.iter().filter(|e| own && e.n > known.after);
        Some(Found {
            sight: Sight {
                thread: thread.id.clone(),
                title: thread.title.clone(),
                agent: thread.agent.clone(),
                model: thread.model.clone(),
                stand: if exact { stand } else { Stand::Working },
                turn: record.began,
            },
            secs: crate::now().saturating_sub(thread.stand().1),
            log: new.cloned().collect(),
            last: if own { last } else { 0 },
            took: took.cloned().collect(),
        })
    }

    fn seen_from(&self, from: &str, look: &Look) -> (Told, bool) {
        let asked = look.known.iter().take(AT_ONCE);
        let all = asked.filter_map(|(name, k)| Some((name.clone(), self.sight(from, name, k)?)));
        let found: BTreeMap<String, Found> = all.collect();
        let new = look.known.iter().take(AT_ONCE).any(|(name, known)| {
            let now = found.get(name);
            now.is_some_and(|f| !f.log.is_empty() || !f.took.is_empty())
                || now.map(|f| &f.sight) != known.sight.as_ref()
        });
        (Told { found }, new)
    }
}

/// Tell a linked computer that may do more than read how the threads stand that it started here.
pub async fn helpers(State(hub): State<Arc<Hub>>, request: Request) -> Response {
    let (who, bytes) = match given(&hub, request, LARGE).await {
        Ok(given) => given,
        Err(no) => return no,
    };
    let Ok(look) = serde_json::from_slice::<Look>(&bytes) else {
        return (StatusCode::UNPROCESSABLE_ENTITY, "That is no question").into_response();
    };
    let (look, from) = (Arc::new(look), who.computer.unwrap_or_default());
    let mut events = hub.listen();
    let until = Instant::now() + Duration::from_secs(look.wait.min(LONGEST));
    loop {
        let (hub, look, from) = (Arc::clone(&hub), Arc::clone(&look), from.clone());
        let looked = tokio::task::spawn_blocking(move || hub.seen_from(&from, &look)).await;
        let Ok((told, new)) = looked else {
            return (StatusCode::UNPROCESSABLE_ENTITY, "That did not work").into_response();
        };
        let left = until.saturating_duration_since(Instant::now());
        if new || left.is_zero() {
            return Json(told).into_response();
        }
        tokio::time::timeout(left.min(LOOK), events.recv()).await.ok();
    }
}
