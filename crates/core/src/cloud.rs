use serde::{Deserialize, Serialize};

/// Where a new thread starts to get a cloud machine of its own, as the goal of its start.
pub const CLOUD: &str = "cloud";
/// What the apps call that place.
pub const CALLED: &str = "New cloud machine";
/// What to know before a thread starts there.
pub const LACKS: &str = "The agent works on its commits only. shed-ui's own tools, MCP servers, secrets, terminals and \
                         ports of this computer are not there. A command that the agent leaves running is not seen: the \
                         thread is done when its reply ends. The machine is deleted when the thread settles";

const AGENTS: [&str; 2] = ["claude-acp", "codex-acp"];

/// How far the cloud machine of a thread is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[default]
    Planned,
    Starting,
    Runs,
    Ending,
    Ended,
}

/// The cloud machine that was made for a thread.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cloud {
    /// What the machine is called; empty until there is one.
    pub name: String,
    pub stage: Stage,
    /// Since when it is that far.
    pub since: u64,
    /// Where its work is, once it ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
}

impl Cloud {
    /// Whether a machine is there, or may be.
    #[must_use]
    pub const fn is_up(&self) -> bool {
        matches!(self.stage, Stage::Starting | Stage::Runs | Stage::Ending)
    }

    /// Where the thread runs, in a few words.
    #[must_use]
    pub const fn says(&self) -> &'static str {
        match self.stage {
            Stage::Planned => CALLED,
            Stage::Starting => "Starting a cloud machine",
            Stage::Runs => "On a cloud machine",
            Stage::Ending => "Ending the cloud machine",
            Stage::Ended => "The cloud machine has ended",
        }
    }
}

/// Whether this agent can work on a cloud machine.
#[must_use]
pub fn takes(agent: &str) -> bool {
    AGENTS.contains(&agent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_is_up_from_its_start_until_it_is_deleted() {
        let up = |stage| {
            let cloud = Cloud {
                stage,
                ..Cloud::default()
            };
            cloud.is_up()
        };
        let all = [
            Stage::Planned,
            Stage::Starting,
            Stage::Runs,
            Stage::Ending,
            Stage::Ended,
        ];
        assert_eq!(all.map(up), [false, true, true, true, false]);
        assert!(takes("codex-acp") && !takes("gemini"));
    }

    #[test]
    fn a_thread_of_an_older_service_has_none() {
        let thread: crate::Thread = serde_json::from_str("{}").unwrap();
        assert_eq!(thread.cloud, None);
    }
}
