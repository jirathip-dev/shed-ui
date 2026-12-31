use serde::{Deserialize, Serialize};

use crate::model::{Access, Thread};

/// A change of a thread that may have to wait for the end of its turn. A kind that a newer service knows reads as another one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Effort {
        effort: String,
    },
    Access {
        access: Access,
    },
    Control {
        from: String,
    },
    Session,
    Agent {
        agent: String,
        model: Option<String>,
    },
    Restart,
    Project {
        project: Option<String>,
    },
    Archive,
    #[default]
    #[serde(other)]
    Other,
}

/// A change that is made when the turn is over.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub change: Change,
    /// The new value in words.
    pub name: String,
    pub at: u64,
    /// The person picked a mode after this access, so that mode stays.
    pub keeps_mode: bool,
    /// The agent did not take it when it could have been made, so messages wait for it.
    pub refused: bool,
}

impl Change {
    /// What tells it from the others; a thread keeps one of each.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Effort { .. } => "effort",
            Self::Access { .. } => "access",
            Self::Control { .. } => "control",
            Self::Session => "session",
            Self::Agent { .. } => "agent",
            Self::Restart => "restart",
            Self::Project { .. } => "project",
            Self::Archive => "archive",
            Self::Other => "other",
        }
    }

    /// Its place among those that are made together.
    #[must_use]
    pub const fn place(&self) -> u8 {
        match self {
            Self::Project { .. } => 0,
            Self::Agent { .. } => 1,
            Self::Session => 2,
            Self::Restart => 3,
            Self::Effort { .. } => 4,
            Self::Access { .. } => 5,
            Self::Control { .. } => 6,
            Self::Archive => 7,
            Self::Other => 8,
        }
    }

    /// Whether a thread is this way already.
    #[must_use]
    pub fn is_so(&self, thread: &Thread) -> bool {
        match self {
            Self::Effort { effort } => thread.effort.as_ref() == Some(effort),
            Self::Access { access } => thread.access == *access,
            Self::Control { .. } => thread.control,
            Self::Project { project } => project.is_some() && thread.project == *project,
            Self::Archive => thread.archived,
            Self::Agent { agent, .. } => thread.agent == *agent,
            Self::Session | Self::Restart | Self::Other => false,
        }
    }
}

impl Kept {
    /// What the thread says of it.
    #[must_use]
    pub fn line(&self) -> String {
        let name = &self.name;
        match &self.change {
            Change::Effort { .. } => format!("Effort {name} after this turn"),
            Change::Access { access: Access::Ask } if self.refused => {
                format!("Still full access: {name} could not be set yet, so messages wait")
            }
            Change::Access { access: Access::Ask } => format!("Full access until this turn ends, then {name}"),
            Change::Access { .. } => format!("{name} after this turn"),
            Change::Control { .. } => "Control thread after this turn".to_owned(),
            Change::Session => "New session after this turn".to_owned(),
            Change::Agent { .. } => format!("{name} goes on after this turn"),
            Change::Restart => "The agent restarts after this turn".to_owned(),
            Change::Project { .. } => format!("Moves to {name} after this turn"),
            Change::Archive => "Archived after this turn".to_owned(),
            Change::Other => "Changes after this turn".to_owned(),
        }
    }
}

impl Thread {
    /// Keep a change instead of the one of its kind. An effort that was kept for another agent goes with that agent.
    pub fn keep(&mut self, kept: Kept) {
        let was = self.next_agent().to_owned();
        self.kept.retain(|k| k.change.kind() != kept.change.kind());
        self.kept.push(kept);
        self.kept.sort_by_key(|k| k.change.place());
        self.had_agent(&was);
    }

    /// Let go of the kept change of a kind.
    pub fn take_back(&mut self, kind: &str) {
        let was = self.next_agent().to_owned();
        self.kept.retain(|k| k.change.kind() != kind);
        self.had_agent(&was);
    }

    /// The agent that works in it from the next turn on.
    #[must_use]
    pub fn next_agent(&self) -> &str {
        let kept = self.kept.iter().find_map(|k| match &k.change {
            Change::Agent { agent, .. } => Some(agent),
            _ => None,
        });
        kept.unwrap_or(&self.agent)
    }

    /// The access of whatever begins from it now: less already when the person chose that for after the turn.
    #[must_use]
    pub fn next_access(&self) -> Access {
        let ask = Change::Access { access: Access::Ask };
        if self.kept.iter().any(|k| k.change == ask) {
            Access::Ask
        } else {
            self.access
        }
    }

    /// The most access that a message can meet that is sent now, since the person may have chosen more for after the turn.
    #[must_use]
    pub fn most_access(&self) -> Access {
        let full = Change::Access { access: Access::Full };
        if self.kept.iter().any(|k| k.change == full) {
            Access::Full
        } else {
            self.access
        }
    }

    /// Let go of an effort that was kept while another agent was to work in it.
    pub fn had_agent(&mut self, was: &str) {
        if self.next_agent() != was {
            self.kept.retain(|k| !matches!(k.change, Change::Effort { .. }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(change: Change, name: &str) -> Kept {
        Kept {
            change,
            name: name.into(),
            at: 5,
            keeps_mode: false,
            refused: false,
        }
    }

    fn effort(id: &str) -> Kept {
        let effort = id.into();
        kept(Change::Effort { effort }, id)
    }

    #[test]
    fn a_thread_keeps_one_change_of_each_kind_in_the_order_they_are_made() {
        let mut thread = Thread {
            effort: Some("low".into()),
            ..Thread::default()
        };
        for change in [Change::Archive, Change::Restart, Change::Project { project: None }] {
            thread.keep(kept(change, ""));
        }
        thread.keep(effort("medium"));
        thread.keep(effort("high"));
        let kinds = |t: &Thread| t.kept.iter().map(|k| k.change.kind()).collect::<Vec<_>>();
        assert_eq!(kinds(&thread), ["project", "restart", "effort", "archive"]);
        assert_eq!(thread.kept[2].line(), "Effort high after this turn");
        thread.take_back("archive");
        assert_eq!(kinds(&thread), ["project", "restart", "effort"]);
    }

    #[test]
    fn an_effort_belongs_to_the_agent_that_was_chosen_when_it_was_kept() {
        let mut thread = Thread {
            agent: "claude".into(),
            ..Thread::default()
        };
        let agent = |id: &str| {
            let (agent, model) = (id.into(), None);
            kept(Change::Agent { agent, model }, id)
        };
        let count = |t: &Thread| t.kept.len();
        thread.keep(effort("high"));
        thread.keep(agent("codex"));
        assert_eq!((thread.next_agent(), count(&thread)), ("codex", 1));
        thread.keep(effort("medium"));
        thread.keep(agent("codex"));
        assert_eq!(count(&thread), 2);
        thread.take_back("agent");
        assert_eq!((thread.next_agent(), count(&thread)), ("claude", 0));
    }

    #[test]
    fn what_begins_meanwhile_gets_the_smaller_access() {
        let mut thread = Thread {
            access: Access::Full,
            ..Thread::default()
        };
        assert_eq!(thread.next_access(), Access::Full);
        thread.keep(kept(Change::Access { access: Access::Ask }, "Ask first"));
        assert_eq!(thread.next_access(), Access::Ask);
        thread.access = Access::Ask;
        thread.keep(kept(Change::Access { access: Access::Full }, "Full access"));
        assert_eq!(thread.next_access(), Access::Ask);
    }

    #[test]
    fn less_access_says_what_the_agent_still_may() {
        let ask = kept(Change::Access { access: Access::Ask }, "Ask first");
        assert_eq!(ask.line(), "Full access until this turn ends, then Ask first");
        let late = Kept { refused: true, ..ask };
        assert_eq!(
            late.line(),
            "Still full access: Ask first could not be set yet, so messages wait"
        );
        let full = kept(Change::Access { access: Access::Full }, "Full access");
        assert_eq!(full.line(), "Full access after this turn");
    }

    #[test]
    fn a_kind_of_a_newer_service_is_read_and_an_older_one_keeps_nothing() {
        let text = r#"{"change":{"kind":"colour","colour":"red"},"name":"Red","at":3}"#;
        let new: Kept = serde_json::from_str(text).unwrap();
        assert_eq!(
            (new.change.kind(), new.line().as_str()),
            ("other", "Changes after this turn")
        );
        let thread: Thread = serde_json::from_str(r#"{"id":"a"}"#).unwrap();
        assert!(thread.kept.is_empty() && !serde_json::to_string(&thread).unwrap().contains("kept"));
        let text = serde_json::to_string(&effort("high").change).unwrap();
        assert_eq!(text, r#"{"kind":"effort","effort":"high"}"#);
    }
}
