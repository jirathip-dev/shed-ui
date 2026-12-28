use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};
use shed_ui_core::{Body, Event, Status, Thread};
use tokio::sync::broadcast::error::RecvError;

use crate::hub::Hub;

#[derive(Clone, Default, PartialEq, Eq)]
struct Stand {
    busy: bool,
    asks: Option<String>,
}

type Stands = BTreeMap<String, Stand>;

fn about(thread: &Thread) -> Value {
    json!({
        "thread": thread.id, "title": thread.title, "project": thread.project,
        "parent": thread.parent, "subagent": thread.task,
    })
}

fn with(mut data: Value, more: &[(&str, Value)]) -> Value {
    if let Some(data) = data.as_object_mut() {
        data.extend(more.iter().map(|(k, v)| ((*k).to_owned(), v.clone())));
    }
    data
}

impl Hub {
    /// Tell apps outside something about a thread.
    pub fn tell_of(&self, kind: &'static str, thread: &str, more: &[(&str, Value)]) {
        let known = self.world().thread(thread).map(about);
        if let Ok(data) = known {
            self.gate.log.tell(kind, with(data, more));
        }
    }

    fn outcome(&self, thread: &Thread) -> &'static str {
        if thread.status == Status::Failed {
            return "failed";
        }
        if thread.limit.is_some() {
            return "limited";
        }
        let mut world = self.world();
        let items = world.fold(&thread.id).map_or_default(|f| f.items.as_slice());
        let reason = items.iter().rev().find_map(|i| match &i.body {
            Body::TurnEnd { reason, .. } => Some(reason.as_str()),
            _ => None,
        });
        if reason == Some("cancelled") {
            "stopped"
        } else {
            "completed"
        }
    }

    fn see(&self, id: &str, then: Option<Thread>, stands: &mut Stands) {
        let seen = {
            let mut world = self.world();
            world.live(id).ok().map(|live| {
                let card = live.blocked().then(|| live.waiting()).flatten();
                (live.record.thread.clone(), card)
            })
        };
        let Some((thread, card)) = seen else {
            stands.remove(id);
            return;
        };
        let thread = then.unwrap_or(thread);
        let new = Stand {
            busy: thread.status.busy(),
            asks: card.as_ref().map(|c| c.id.clone()),
        };
        let was = stands.insert(id.to_owned(), new.clone()).unwrap_or_default();
        if was.asks != new.asks {
            if let Some(old) = was.asks {
                self.tell_of("thread.input_resolved", id, &[("request", json!(old))]);
            }
            if let Some(card) = card {
                let more = [("request", json!(card.id)), ("question", json!(card.heading()))];
                self.tell_of("thread.needs_input", id, &more);
            }
        }
        if was.busy && !new.busy {
            let more = [
                ("outcome", json!(self.outcome(&thread))),
                ("error", json!(thread.error)),
            ];
            self.tell_of("thread.run_settled", id, &more);
        }
    }

    /// Notice what becomes of the threads, for as long as the service runs.
    pub fn mind_tidings(self: Arc<Self>) {
        let mut events = self.listen();
        let mut stands: Stands = BTreeMap::new();
        {
            let mut world = self.world();
            for (id, live) in &mut world.threads {
                let asks = live.blocked().then(|| live.waiting()).flatten().map(|c| c.id);
                let busy = live.record.thread.status.busy();
                stands.insert(id.clone(), Stand { busy, asks });
            }
        }
        loop {
            match events.blocking_recv() {
                Ok((_, Event::Thread { thread })) => self.see(&thread.id.clone(), Some(*thread), &mut stands),
                Ok((_, Event::Approval { thread, .. })) => self.see(&thread, None, &mut stands),
                Ok((_, Event::ThreadRemoved { id })) => drop(stands.remove(&id)),
                Ok(_) => {}
                Err(RecvError::Lagged(_)) => {
                    let all: Vec<String> = self.world().threads.keys().cloned().collect();
                    for id in &all {
                        self.see(id, None, &mut stands);
                    }
                }
                Err(RecvError::Closed) => return,
            }
        }
    }
}
