use serde::{Deserialize, Serialize};

use crate::applet::Applet;
use crate::board::Board;
use crate::crew::Hand;
use crate::deed::Doing;
use crate::fleet::Fleet;
use crate::graph::Graph;
use crate::home::Home;
use crate::job::Job;
use crate::linked::Linked;
use crate::mention;
use crate::screen::Screen;
use crate::shared::{Extent, Script, Shared};
use crate::sketch::Sketch;
use crate::strain::Strain;

/// A folder threads run in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    pub created: u64,
    /// What its new threads start with; none: the same as everywhere.
    pub defaults: Option<Defaults>,
    /// The shell command that prepares a new worktree.
    pub setup: String,
    pub scripts: Vec<Script>,
    /// Folders elsewhere that belong to it too.
    #[serde(default)]
    pub folders: Vec<String>,
    /// Which files its new worktrees have; none: as its shared file says.
    #[serde(default)]
    pub files: Option<Extent>,
    /// Repositories in its folder that are left out, by name.
    #[serde(default)]
    pub ignored: Vec<String>,
    /// Before all others in every list.
    pub pinned: bool,
    /// Its place in the lists; none: after those with a place.
    pub rank: Option<u64>,
    /// Out of the lists to choose from; its threads stay.
    pub archived: bool,
    /// What the shared file in its folder says.
    pub shared: Option<Shared>,
    /// The commands of the shared file that the person allowed.
    pub trusted: Option<String>,
}

/// Where a thread stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Idle,
    Starting,
    Working,
    Approval,
    Failed,
}

impl Status {
    /// Whether a turn is running or held.
    #[must_use]
    pub const fn busy(self) -> bool {
        matches!(self, Self::Starting | Self::Working | Self::Approval)
    }
}

/// How an agent asks before it acts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    #[default]
    Ask,
    Full,
}

/// Snoozed until this time means until the person wakes it.
pub const FOREVER: u64 = 253_402_300_799;

/// One conversation with an agent, as every list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(clippy::struct_excessive_bools, reason = "each flag is set on its own")]
pub struct Thread {
    pub id: String,
    pub project: Option<String>,
    pub title: String,
    pub agent: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub access: Access,
    pub cwd: String,
    pub branch: Option<String>,
    pub worktree: bool,
    pub status: Status,
    pub created: u64,
    pub updated: u64,
    pub working_since: Option<u64>,
    pub settled: bool,
    pub pinned: bool,
    /// Finished since it was last opened.
    pub unread: bool,
    pub error: Option<String>,
    /// The agent's own session, kept so a stopped thread can resume.
    pub session: Option<String>,
    pub used: u64,
    pub window: u64,
    pub pull_request: Option<String>,
    /// `open`, `merged` or `closed`, once it was looked up.
    pub pull_state: Option<String>,
    /// The repository of the project it is in, by name; none: the project's own.
    pub pull_repo: Option<String>,
    /// Its agent hears what happens to the pull request.
    pub watched: bool,
    /// What else its work has to do with.
    pub linked: Vec<Linked>,
    /// Out of the way until this time, or until it asks for something.
    pub snoozed: Option<u64>,
    /// Kept, but in no list.
    pub archived: bool,
    /// The thread this is a side chat of.
    pub parent: Option<String>,
    /// The agent of the parent handed it this work.
    pub task: bool,
    /// The name it shares with the threads it is listed with.
    pub group: Option<String>,
    /// Its place in the list, in microseconds like [`Thread::height`]: when it last came up, or where a person put it.
    pub rank: Option<u64>,
    /// What the person may say next, written by a small model.
    pub next: Option<String>,
    /// Since when a message lies here that goes out only when the person sends it.
    pub unsent: Option<u64>,
    /// Its agent stopped at a usage limit.
    pub limit: Option<Limit>,
    /// Where it went on; the one here is only for reading then.
    #[serde(default)]
    pub moved: Option<Moved>,
    /// The name of the live picture its agent has open.
    #[serde(default)]
    pub glass: Option<String>,
    /// What its agent does while it works.
    #[serde(default)]
    pub doing: Option<Doing>,
    /// When it came to stand as it does; none: not since the service knows of this.
    pub stood: Option<u64>,
    /// When its agent came to the end of its work, unless its last turn was stopped or failed.
    pub finished: Option<u64>,
    /// When its pull request was merged, as far as that was seen here.
    pub merged: Option<u64>,
    /// The agents it had, in order, the current one last; [`Thread::crew`] reads them.
    pub agents: Vec<Hand>,
}

/// The other computer a thread moved to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub name: String,
    /// The page that shows it there.
    pub place: String,
}

/// A usage limit a thread ran into.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    pub since: u64,
    pub resets: Option<u64>,
    /// When the thread goes on by itself.
    pub resume: Option<u64>,
}

impl Thread {
    /// A link to this thread, for a prompt.
    #[must_use]
    pub fn link(&self) -> String {
        mention::link(&self.title, &format!("{}{}", mention::THREAD_LINK, self.id))
    }

    /// What is worth telling about a thread that stood at `was` before.
    #[must_use]
    pub const fn news(&self, was: Status) -> Option<&'static str> {
        match (was, self.status) {
            (Status::Approval, Status::Approval) | (Status::Failed, Status::Failed) => None,
            (_, Status::Approval) => Some("Needs your answer"),
            (_, Status::Failed) => Some("Stopped with an error"),
            (_, Status::Idle) if was.busy() && self.limit.is_some() => Some("Reached its usage limit"),
            (_, Status::Idle) if was.busy() && !self.settled => Some("Finished"),
            _ => None,
        }
    }
}

/// One entry of a thread's timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    pub at: u64,
    #[serde(flatten)]
    pub body: Body,
}

/// What a timeline entry holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Body {
    User {
        text: String,
        #[serde(default)]
        files: Vec<String>,
    },
    Assistant {
        text: String,
    },
    Tool(Tool),
    Plan {
        steps: Vec<Step>,
    },
    Note {
        text: String,
    },
    Chart(Graph),
    Sketch(Sketch),
    Applet(Applet),
    Board(Board),
    TurnEnd {
        secs: u64,
        reason: String,
    },
}

/// A server that listens on the service's computer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    pub port: u16,
    pub program: String,
    pub folder: String,
    /// Whether it runs in the folder that was asked about.
    pub here: bool,
}

/// A tool call.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    pub call: String,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub paths: Vec<String>,
    pub detail: String,
    pub edit: Option<Edit>,
    pub exit: Option<i32>,
    pub parent: Option<String>,
    /// The end of what a command printed.
    #[serde(default)]
    pub output: String,
    /// The bytes left out before `output`.
    #[serde(default)]
    pub cut: u64,
}

/// The text a tool call replaced.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    pub path: String,
    pub before: String,
    pub after: String,
}

/// One step of an agent's plan.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub text: String,
    pub status: String,
}

/// A permission request that holds a turn.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub id: String,
    pub tool: String,
    pub detail: String,
    pub options: Vec<Choice>,
}

impl Approval {
    /// Agents often repeat the command as the title.
    #[must_use]
    pub fn heading(&self) -> &str {
        if self.tool.trim() == self.detail.trim() || self.tool.is_empty() {
            "The agent asks for your approval"
        } else {
            &self.tool
        }
    }

    /// The answers with the safest first and "allow once" last, and whether they are too long to sit side by side.
    #[must_use]
    pub fn answers(&self) -> (Vec<Choice>, bool) {
        let mut options = self.options.clone();
        options.sort_by_key(|o| match o.kind.as_str() {
            "allow_once" => 2,
            "allow_always" => 1,
            _ => 0,
        });
        let long = options.iter().any(|o| o.name.chars().count() > 32);
        (options, long)
    }
}

/// One answer to an [`Approval`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub name: String,
    /// `allow_once`, `allow_always`, `reject_once` or `reject_always`.
    pub kind: String,
}

/// A thread with everything its screen needs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detail {
    pub thread: Thread,
    pub items: Vec<Item>,
    pub approval: Option<Approval>,
    pub modes: Vec<Named>,
    pub mode: Option<String>,
    pub commands: Vec<Named>,
    pub terminals: Vec<String>,
    /// Prompts held until the running turn ends.
    pub queued: Vec<String>,
    /// The number of the last event it already holds.
    #[serde(default)]
    pub at: u64,
}

/// An id with its label.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// An agent threads can run on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub models: Vec<Named>,
    pub efforts: Vec<String>,
    /// Its own modes, as its last session told them.
    #[serde(default)]
    pub modes: Vec<Named>,
}

/// A paired client.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub created: u64,
    pub seen: u64,
}

/// Defaults for a new thread, kept by the service so every client agrees.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Defaults {
    pub agent: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub access: Access,
    pub worktree: bool,
}

/// What a client loads first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub host: String,
    pub version: String,
    /// The connected shed's version; none while it is unreachable.
    pub shed: Option<String>,
    pub projects: Vec<Project>,
    pub threads: Vec<Thread>,
    pub agents: Vec<Agent>,
    pub defaults: Defaults,
    /// What the computer runs short of.
    #[serde(default)]
    pub strains: Vec<Strain>,
    #[serde(default)]
    pub fleet: Fleet,
    /// The first screen; none from an older service.
    #[serde(default, deserialize_with = "crate::home::lenient")]
    pub home: Option<Home>,
}

/// A checkout's git state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Git {
    pub repo: bool,
    pub branch: String,
    pub base: Option<String>,
    /// Commits the base branch does not have.
    pub commits: u32,
    pub ahead: u32,
    pub behind: u32,
    pub upstream: bool,
    pub remote: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    pub files: Vec<Changed>,
    /// The repository this is about, when it is not the folder itself.
    #[serde(default)]
    pub at: Option<String>,
    /// Every repository there is, when there are several.
    #[serde(default)]
    pub repos: Vec<Repo>,
}

/// One of the repositories of a thread.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repo {
    /// None: the folder itself.
    pub name: Option<String>,
    pub branch: String,
    pub changed: u32,
    /// The thread's worktree does not have it yet.
    pub missing: bool,
    pub pull_request: Option<String>,
}

impl Git {
    /// Whether there is something left to commit, push or open a pull request for.
    #[must_use]
    pub fn unfinished(&self, pull_request: bool) -> bool {
        let unseen = (self.commits > 0 && !pull_request) || (!self.upstream && self.base.is_none());
        !self.files.is_empty() || self.ahead > 0 || (self.remote.is_some() && unseen)
    }
}

/// One changed file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub path: String,
    pub code: String,
    pub additions: u32,
    pub deletions: u32,
}

/// One entry of a folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub folder: bool,
}

/// What the service streams to every client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Resync,
    Agents {
        agents: Vec<Agent>,
    },
    Project {
        project: Box<Project>,
    },
    ProjectRemoved {
        id: String,
    },
    Thread {
        thread: Box<Thread>,
    },
    ThreadRemoved {
        id: String,
    },
    Item {
        thread: String,
        item: Item,
    },
    Delta {
        thread: String,
        item: u64,
        text: String,
    },
    Approval {
        thread: String,
        approval: Option<Approval>,
    },
    Queue {
        thread: String,
        queued: Vec<String>,
    },
    Offers {
        thread: String,
        modes: Vec<Named>,
        mode: Option<String>,
        commands: Vec<Named>,
    },
    Screen {
        terminal: String,
        screen: Screen,
    },
    TerminalOpened {
        thread: String,
        terminal: String,
    },
    TerminalClosed {
        terminal: String,
    },
    Defaults {
        defaults: Defaults,
    },
    Job {
        job: Job,
    },
    Strains {
        strains: Vec<Strain>,
    },
    Home {
        home: Box<Home>,
    },
}

#[cfg(test)]
mod tests {
    use super::{Approval, Choice, Git, Status, Thread};

    #[test]
    fn only_a_change_is_news() {
        let news = |was, status| {
            Thread {
                status,
                ..Thread::default()
            }
            .news(was)
        };
        assert_eq!(news(Status::Working, Status::Idle), Some("Finished"));
        assert_eq!(news(Status::Idle, Status::Idle), None);
        assert_eq!(news(Status::Working, Status::Approval), Some("Needs your answer"));
        assert_eq!(news(Status::Approval, Status::Approval), None);
        assert_eq!(news(Status::Approval, Status::Working), None);
    }

    #[test]
    fn a_pushed_branch_still_needs_its_pull_request() {
        let pushed = Git {
            base: Some("origin/main".into()),
            commits: 1,
            upstream: true,
            remote: Some("origin".into()),
            ..Git::default()
        };
        assert!(pushed.unfinished(false));
        assert!(!pushed.unfinished(true));
    }

    #[test]
    fn answers_go_from_no_to_once_and_stack_when_long() {
        let choice = |name: &str, kind: &str| Choice {
            id: kind.into(),
            name: name.into(),
            kind: kind.into(),
        };
        let mut approval = Approval {
            tool: "ls".into(),
            detail: "ls".into(),
            options: vec![
                choice("Yes", "allow_once"),
                choice("Always", "allow_always"),
                choice("No", "reject_once"),
            ],
            ..Approval::default()
        };
        let (options, long) = approval.answers();
        let names: Vec<&str> = options.iter().map(|o| o.name.as_str()).collect();
        assert_eq!((names, long), (vec!["No", "Always", "Yes"], false));
        assert_eq!(approval.heading(), "The agent asks for your approval");
        approval
            .options
            .push(choice("Yes, and allow every other command too", "allow_always"));
        assert!(approval.answers().1);
        approval.tool = "Run ls".into();
        assert_eq!(approval.heading(), "Run ls");
    }
}
