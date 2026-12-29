use serde::{Deserialize, Serialize};

use crate::fmt::agent_name;
use crate::model::Thread;

/// How a thread's note begins when another agent takes over.
pub const TOOK_OVER: &str = "Now with ";
const MOST: usize = 50;
const TOLD: usize = 6;

/// An agent that worked in a thread, with its model then.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hand {
    pub agent: String,
    pub model: Option<String>,
}

impl Thread {
    /// Note who works in it now. Another model or account of the same agent is no other agent.
    pub fn sign_on(&mut self) {
        let now = Hand {
            agent: self.agent.clone(),
            model: self.model.clone(),
        };
        match self.agents.last_mut() {
            Some(last) if last.agent == now.agent => *last = now,
            _ => self.agents.push(now),
        }
        self.agents.drain(..self.agents.len().saturating_sub(MOST));
    }

    /// The agents it had, in order, the current one last. An older service tells only of the current one.
    #[must_use]
    pub fn crew(&self) -> Vec<Hand> {
        let mut own = self.clone();
        own.sign_on();
        own.agents
    }

    /// The agents to draw at its row: those it had, those that work for it now, and the current one last.
    #[must_use]
    pub fn marks(&self) -> Vec<Hand> {
        let mut all = self.crew();
        let last = all.len().saturating_sub(1);
        all.splice(last..last, self.at_work.iter().cloned());
        all
    }

    /// How many agents work for it now, in words.
    #[must_use]
    pub fn helped(&self) -> Option<String> {
        match self.at_work.len() {
            0 => None,
            1 => Some("One agent works for it".to_owned()),
            n => Some(format!("{n} agents work for it")),
        }
    }

    /// The agents it had in words, such as `Claude, then Codex`. Of many it names the last ones.
    #[must_use]
    pub fn hands(&self) -> String {
        let crew = self.crew();
        let last = crew.len().saturating_sub(TOLD);
        let names: Vec<String> = crew.iter().skip(last).map(|h| agent_name(&h.agent)).collect();
        let names = names.join(", then ");
        if last > 0 { format!("…, then {names}") } else { names }
    }
}

/// The agents that these notes of a thread name, in order. `known` are the ids they may have.
pub fn told<'a>(notes: impl Iterator<Item = &'a str>, known: &[String]) -> Vec<Hand> {
    let id = |name: &str| known.iter().find(|id| agent_name(id) == name).cloned();
    let names = notes.filter_map(|n| n.strip_prefix(TOOK_OVER));
    let hand = |name: &str| Hand {
        agent: id(name).unwrap_or_else(|| format!("{}-acp", name.to_lowercase())),
        model: None,
    };
    names.map(hand).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(hands: &[Hand]) -> String {
        let one = |h: &Hand| format!("{}/{}", agent_name(&h.agent), h.model.as_deref().unwrap_or("-"));
        hands.iter().map(one).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_thread_keeps_its_agents_in_order_and_another_model_is_no_other_agent() {
        let mut thread = Thread::default();
        for (agent, model) in [
            ("claude-acp", None),
            ("claude-acp", Some("m1")),
            ("codex-acp", Some("m2")),
            ("claude-acp", Some("m3")),
        ] {
            (thread.agent, thread.model) = (agent.into(), model.map(Into::into));
            thread.sign_on();
        }
        assert_eq!(names(&thread.crew()), "Claude/m1 Codex/m2 Claude/m3");
        assert_eq!(thread.hands(), "Claude, then Codex, then Claude");
        for n in 0..200 {
            thread.agent = format!("a{n}");
            thread.sign_on();
        }
        assert_eq!((thread.agents.len(), thread.agents[49].agent.as_str()), (50, "a199"));
        assert!(thread.hands().starts_with("…, then A194, then") && thread.hands().ends_with("then A199"));
    }

    #[test]
    fn a_row_draws_who_works_for_the_thread_right_below_the_current_agent() {
        let hand = |agent: &str| Hand {
            agent: agent.into(),
            model: None,
        };
        let mut thread = Thread {
            agent: "claude-acp".into(),
            agents: vec![hand("gemini"), hand("claude-acp")],
            ..Thread::default()
        };
        assert_eq!(
            (names(&thread.marks()).as_str(), thread.helped()),
            ("Gemini/- Claude/-", None)
        );
        thread.at_work = vec![hand("codex-acp"), hand("codex-acp")];
        assert_eq!(names(&thread.marks()), "Gemini/- Codex/- Codex/- Claude/-");
        assert_eq!(thread.helped().as_deref(), Some("2 agents work for it"));
    }

    #[test]
    fn a_thread_of_an_older_service_has_the_agent_it_has_now() {
        let old = r#"{"agent": "codex-acp", "model": "m"}"#;
        let old: Thread = serde_json::from_str(old).unwrap();
        assert_eq!(names(&old.crew()), "Codex/m");
    }

    #[test]
    fn old_notes_tell_which_agents_took_over() {
        let known = ["claude-acp".to_owned(), "gemini".to_owned()];
        let notes = ["Now with Gemini", "Stopped", "Now with Claude", "Now with Other"];
        let told: Vec<String> = told(notes.into_iter(), &known).into_iter().map(|h| h.agent).collect();
        assert_eq!(told, ["gemini", "claude-acp", "other-acp"]);
    }
}
