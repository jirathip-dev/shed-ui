use std::path::Path;
use std::time::{Duration, Instant};

use shed_client::proto::{AcpSession, EventKind, EventsParams, LsParams, Policy, RunParams};
use shed_client::{Calls as _, Streamed};
use shed_ui_core::Access;

use super::turn::asking;
use crate::db::Held;
use crate::hub::{Hub, SOURCE};
use crate::{Error, fail};

const ONCE: &str = "shed-ui-once";
const LIMIT: Duration = Duration::from_mins(20);
const TICK: Duration = Duration::from_secs(5);

/// The agent for one question outside every thread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reader {
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Hub {
    /// Put one question to an agent that can only read. It works in `dir`, and its session ends with the answer.
    pub fn once(&self, dir: &Path, by: &Reader, question: &str) -> Result<String, Error> {
        let name = format!("once-{}", crate::auth::new_id()?);
        let labels = [("source", SOURCE), (ONCE, name.as_str())];
        let run = RunParams {
            name: Some(name.clone()),
            labels: labels.map(|(k, v)| (k.to_owned(), v.to_owned())).into_iter().collect(),
            cwd: dir.to_owned(),
            acp: Some(by.agent.clone()),
            no_default_mcp: true,
            model: by.model.clone(),
            effort: by.effort.clone().filter(|e| e != "default"),
            policy: Some(Policy::Deny),
            ..RunParams::default()
        };
        self.shed().run(&run)?;
        let said = self
            .settled(&name, true)
            .and_then(|session| self.only_reading(&name, session))
            .and_then(|()| self.replied(&name, question));
        self.shed().close(&name).ok();
        said
    }

    fn only_reading(&self, name: &str, session: AcpSession) -> Result<(), Error> {
        let Some(mode) = asking(Access::Ask, None, &session.modes).map(str::to_owned) else {
            return fail("This agent cannot be kept to reading. Pick Claude or Codex");
        };
        if session.mode.as_deref() != Some(&mode) {
            self.shed().mode(name, &mode)?;
            self.confirmed(name, session, |s| s.mode.as_deref() == Some(&mode))?;
        }
        Ok(())
    }

    fn replied(&self, name: &str, question: &str) -> Result<String, Error> {
        let live = self.shed().timeout(None);
        let only = EventsParams {
            labels: [(ONCE.to_owned(), name.to_owned())].into(),
            ..EventsParams::default()
        };
        let events = live.events(&only)?.tick(TICK);
        let question = Held {
            text: question.to_owned(),
            ..Held::default()
        };
        self.hand_over(name, &question, || Ok(()))?;
        let until = Instant::now() + LIMIT;
        for item in events {
            if let Streamed::Item(event) = item {
                match event.kind {
                    EventKind::Reply { text, stop_reason } if stop_reason == "end_turn" => return Ok(text),
                    EventKind::Reply { stop_reason, .. } => return fail(format!("The agent stopped: {stop_reason}")),
                    EventKind::State(r) if r.state == "error" => {
                        return fail(r.note.unwrap_or_else(|| "The agent failed".into()));
                    }
                    EventKind::Exited { .. } | EventKind::Killed => break,
                    _ => {}
                }
            }
            if Instant::now() > until {
                return fail("The agent took too long");
            }
        }
        fail("The agent stopped before it answered")
    }

    /// End the questions that an earlier run of the service left behind.
    pub fn end_questions(&self) -> Result<(), Error> {
        for left in self.shed().ls(&LsParams::default())? {
            if left.labels.contains_key(ONCE) {
                self.shed().close(&left.name).ok();
            }
        }
        Ok(())
    }
}
