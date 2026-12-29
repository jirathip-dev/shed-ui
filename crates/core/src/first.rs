use crate::fmt::agent_name;
use crate::model::Agent;
use crate::store::Store;

const USUAL: [&str; 2] = ["claude-acp", "codex-acp"];

/// What a step of the first time is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beginning {
    Agent,
    Project,
    Thread,
}

/// How far a step of the first time is: done, open for the person now, or later, after another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Done,
    Open,
    Later,
}

/// One step of the first time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstStep {
    pub what: Beginning,
    pub name: String,
    pub about: String,
    pub progress: Progress,
}

/// The steps before the first thread, and the way to go on with an earlier conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstSteps {
    pub title: String,
    pub about: String,
    pub steps: Vec<FirstStep>,
    /// The question, what to tap after it, and the page that opens.
    pub earlier: String,
    pub go_on: String,
    pub place: String,
}

fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

fn agents(all: &[Agent]) -> (bool, String) {
    let mut known: Vec<&Agent> = all.iter().filter(|a| a.installed).collect();
    known.sort_by_key(|a| USUAL.iter().position(|u| *u == a.id).unwrap_or(USUAL.len()));
    let names = |out: bool| -> Vec<String> {
        let own = known.iter().filter(|a| a.signed_out == out);
        own.map(|a| agent_name(&a.id)).collect()
    };
    let is = |names: &[String]| if names.len() == 1 { "is" } else { "are" };
    let (ready, out) = (names(false), names(true));
    let ready_says = format!("{} {} ready", listed(&ready), is(&ready));
    let out_says = format!("{} {} not signed in", listed(&out), is(&out));
    let about = match (ready.is_empty(), out.is_empty()) {
        (true, true) => "Install Claude or Codex. One is enough to start".to_owned(),
        (false, true) => ready_says,
        (true, false) => out_says,
        (false, false) => format!("{ready_says}. {out_says}"),
    };
    (!ready.is_empty(), about)
}

impl Store {
    /// The first steps, as long as there is no thread and an agent or a project is missing.
    #[must_use]
    pub fn first_steps(&self) -> Option<FirstSteps> {
        let snap = &self.snapshot;
        let (ready, agent) = agents(&snap.agents);
        let project = !snap.projects.is_empty();
        if snap.host.is_empty() || !snap.threads.is_empty() || (ready && project) {
            return None;
        }
        let step = |what, name: &str, about: String, progress| FirstStep {
            what,
            name: name.to_owned(),
            about,
            progress,
        };
        let done = |is| if is { Progress::Done } else { Progress::Open };
        let folder = match &snap.projects[..] {
            [] => "A folder your agents work in".to_owned(),
            [one] => one.name.clone(),
            all => format!("{} projects", all.len()),
        };
        let first = "Say what you want done".to_owned();
        Some(FirstSteps {
            title: "Three steps to start".into(),
            about: format!("On {}", snap.host),
            steps: vec![
                step(Beginning::Agent, "An agent", agent, done(ready)),
                step(Beginning::Project, "A project", folder, done(project)),
                step(Beginning::Thread, "Your first thread", first, Progress::Later),
            ],
            earlier: "You said something to Claude or Codex here before?".into(),
            go_on: "Go on with it".into(),
            place: "projects/earlier".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Progress::{Done, Later, Open};
    use super::*;
    use crate::{Project, Thread};

    fn agent(id: &str, installed: bool, signed_out: bool) -> Agent {
        Agent {
            id: id.into(),
            installed,
            signed_out,
            ..Agent::default()
        }
    }

    fn store(agents: Vec<Agent>) -> Store {
        let mut store = Store::default();
        store.snapshot.host = "Mini".into();
        store.snapshot.agents = agents;
        store
    }

    #[test]
    fn the_first_steps_show_until_an_agent_and_a_project_are_there_or_a_thread() {
        let mut new = store(Vec::new());
        assert_eq!(Store::default().first_steps(), None);
        let far = |store: &Store| -> Vec<Progress> {
            let steps = store.first_steps().unwrap().steps;
            steps.into_iter().map(|s| s.progress).collect()
        };
        assert_eq!(far(&new), [Open, Open, Later]);
        new.snapshot.agents.push(agent("claude-acp", true, false));
        assert_eq!(far(&new), [Done, Open, Later]);
        let mut both = new.clone();
        both.snapshot.projects.push(Project::default());
        assert_eq!(both.first_steps(), None);
        both.snapshot.agents[0].signed_out = true;
        assert_eq!(far(&both), [Open, Done, Later]);
        new.snapshot.threads.push(Thread::default());
        assert_eq!(new.first_steps(), None);
    }

    #[test]
    fn the_first_step_says_which_agents_can_be_used() {
        let about = |all| store(all).first_steps().unwrap().steps[0].about.clone();
        let (claude, codex) = (agent("claude-acp", true, false), agent("codex-acp", true, true));
        let other = agent("other", true, false);
        assert_eq!(
            about(vec![agent("claude-acp", false, false)]),
            "Install Claude or Codex. One is enough to start"
        );
        assert_eq!(about(vec![claude.clone()]), "Claude is ready");
        assert_eq!(about(vec![codex.clone()]), "Codex is not signed in");
        assert_eq!(
            about(vec![other, codex, claude]),
            "Claude and Other are ready. Codex is not signed in"
        );
    }

    #[test]
    fn an_agent_of_an_older_service_counts_as_ready() {
        let old = r#"{"id":"claude-acp","name":"Claude","installed":true,"models":[],"efforts":[]}"#;
        assert!(!serde_json::from_str::<Agent>(old).unwrap().signed_out);
    }
}
