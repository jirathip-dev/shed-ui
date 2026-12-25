use shed_client::proto::{EventKind, Question, SteerOutcome};
use shed_ui_core::Body;

use super::{Change, Fold};

/// Names a message for the running turn as this service's.
pub const STEER: &str = "shed-ui";

fn asked(q: &Question) -> String {
    let picks = q.fields.iter().filter(|f| !f.options.is_empty());
    let whole: Vec<&str> = picks.filter_map(|f| f.description.as_deref()).collect();
    if whole.len() < 2 {
        q.message.trim().to_owned()
    } else {
        whole.join(" ")
    }
}

impl Fold {
    pub(super) fn exchanged(&mut self, kind: &EventKind, now: u64, out: &mut Vec<Change>) {
        match kind {
            EventKind::Question(q) => {
                self.close(out);
                let text = format!("The agent asked: {}", asked(q));
                out.push(self.add(now, Body::Note { text }));
                out.push(Change::Question(q.clone()));
            }
            EventKind::QuestionClosed { id, outcome, .. } => {
                let said = match outcome.as_str() {
                    "accept" => "You answered",
                    "withdrawn" => "The agent took its question back",
                    _ => "You did not answer",
                };
                out.push(self.add(now, Body::Note { text: said.into() }));
                out.push(Change::Answered(id.clone()));
            }
            EventKind::Steer {
                prompt,
                id,
                outcome,
                reason,
            } => {
                let ours = id.as_deref() == Some(STEER);
                self.steered(prompt, ours, *outcome, reason.as_deref(), now, out);
            }
            _ => {}
        }
    }

    fn steered(
        &mut self,
        prompt: &str,
        ours: bool,
        outcome: SteerOutcome,
        why: Option<&str>,
        now: u64,
        out: &mut Vec<Change>,
    ) {
        if ours {
            self.sent = (outcome == SteerOutcome::NewTurn).then(|| prompt.to_owned());
        }
        let body = match outcome {
            SteerOutcome::Joined if !ours => Body::User {
                text: prompt.to_owned(),
                files: Vec::new(),
            },
            SteerOutcome::Failed => {
                let short: String = prompt.lines().next().unwrap_or_default().chars().take(80).collect();
                let why = why.unwrap_or("it gave no reason");
                let text = format!("The agent did not get your message \u{201c}{short}\u{201d}: {why}");
                Body::Note { text }
            }
            _ => return,
        };
        self.close(out);
        out.push(self.add(now, body));
    }
}
