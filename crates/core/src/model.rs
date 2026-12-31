use serde::{Deserialize, Serialize};

use crate::applet::Applet;
use crate::card::Card;
use crate::cloud::Cloud;
use crate::crew::Hand;
use crate::deed::Doing;
use crate::fleet::{Fleet, Moved};
use crate::graph::Graph;
use crate::helpers::Helper;
use crate::job::Job;
use crate::kept::Kept;
use crate::linked::Linked;
use crate::mention;
use crate::repos::WorkedIn;
use crate::runs::Runs;
use crate::screen::Screen;
use crate::shared::{Extent, Script, Shared};
use crate::sketch::Sketch;
use crate::strain::Strain;
use crate::warning::Warning;
use crate::why::Why;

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

pub(crate) fn unset<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// One conversation with an agent, as every list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(clippy::struct_excessive_bools, reason = "each flag is set on its own")]
pub struct Thread {
    pub id: String,
    #[serde(skip_serializing_if = "unset")]
    pub project: Option<String>,
    pub title: String,
    pub agent: String,
    #[serde(skip_serializing_if = "unset")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "unset")]
    pub effort: Option<String>,
    pub access: Access,
    pub cwd: String,
    #[serde(skip_serializing_if = "unset")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "unset")]
    pub worktree: bool,
    pub status: Status,
    pub created: u64,
    pub updated: u64,
    #[serde(skip_serializing_if = "unset")]
    pub working_since: Option<u64>,
    #[serde(skip_serializing_if = "unset")]
    pub settled: bool,
    #[serde(skip_serializing_if = "unset")]
    pub pinned: bool,
    /// It keeps an eye on the others for the person; there is at most one.
    #[serde(skip_serializing_if = "unset")]
    pub control: bool,
    /// Finished since it was last opened.
    #[serde(skip_serializing_if = "unset")]
    pub unread: bool,
    #[serde(skip_serializing_if = "unset")]
    pub error: Option<String>,
    /// What its agent asks the person, while it waits for the answer.
    #[serde(skip_serializing_if = "unset")]
    pub asks: Option<String>,
    /// Why it needs the person. A list of an app fills this in; the service does not send it.
    #[serde(skip)]
    pub why: Option<Why>,
    /// The agent's own session, kept so a stopped thread can resume.
    #[serde(skip_serializing_if = "unset")]
    pub session: Option<String>,
    pub used: u64,
    pub window: u64,
    #[serde(skip_serializing_if = "unset")]
    pub pull_request: Option<String>,
    /// `open`, `merged` or `closed`, once it was looked up.
    #[serde(skip_serializing_if = "unset")]
    pub pull_state: Option<String>,
    /// The repository of the project it is in, by name; none: the project's own.
    #[serde(skip_serializing_if = "unset")]
    pub pull_repo: Option<String>,
    /// Its agent hears what happens to the pull request.
    #[serde(skip_serializing_if = "unset")]
    pub watched: bool,
    /// What else its work has to do with.
    #[serde(skip_serializing_if = "unset")]
    pub linked: Vec<Linked>,
    /// Out of the way until this time, or until it asks for something.
    #[serde(skip_serializing_if = "unset")]
    pub snoozed: Option<u64>,
    /// Kept, but in no list.
    #[serde(skip_serializing_if = "unset")]
    pub archived: bool,
    /// The thread this is a side chat of.
    #[serde(skip_serializing_if = "unset")]
    pub parent: Option<String>,
    /// The agent of the parent handed it this work.
    #[serde(skip_serializing_if = "unset")]
    pub task: bool,
    /// The name it shares with the threads it is listed with.
    #[serde(skip_serializing_if = "unset")]
    pub group: Option<String>,
    /// Its place in the list, in microseconds like [`Thread::height`]: when it last came up, or where a person put it.
    #[serde(skip_serializing_if = "unset")]
    pub rank: Option<u64>,
    /// What the person may say next, written by a small model.
    #[serde(skip_serializing_if = "unset")]
    pub next: Option<String>,
    /// Since when a message lies here that goes out only when the person sends it.
    #[serde(skip_serializing_if = "unset")]
    pub unsent: Option<u64>,
    /// Its agent stopped at a usage limit.
    #[serde(skip_serializing_if = "unset")]
    pub limit: Option<Limit>,
    /// Where it went on; the one here is only for reading then.
    #[serde(skip_serializing_if = "unset")]
    pub moved: Option<Moved>,
    /// The name of the live picture its agent has open.
    #[serde(skip_serializing_if = "unset")]
    pub glass: Option<String>,
    /// What its agent does while it works.
    #[serde(skip_serializing_if = "unset")]
    pub doing: Option<Doing>,
    /// What its agent left running when its turn ended.
    #[serde(skip_serializing_if = "unset")]
    pub runs: Option<Runs>,
    /// The changes that are made when its turn is over, in that order.
    #[serde(skip_serializing_if = "unset")]
    pub kept: Vec<Kept>,
    /// When it came to stand as it does; none: not since the service knows of this.
    #[serde(skip_serializing_if = "unset")]
    pub stood: Option<u64>,
    /// When its agent came to the end of its work, unless its last turn was stopped or failed.
    #[serde(skip_serializing_if = "unset")]
    pub finished: Option<u64>,
    /// When its pull request was merged, as far as that was seen here.
    #[serde(skip_serializing_if = "unset")]
    pub merged: Option<u64>,
    /// The agents it had, in order, the current one last; [`Thread::crew`] reads them.
    #[serde(skip_serializing_if = "unset")]
    pub agents: Vec<Hand>,
    /// The agents that work for it on other computers, in the order they were started.
    #[serde(skip_serializing_if = "unset")]
    pub helpers: Vec<Helper>,
    /// The agents that work for it now, here and elsewhere. A list of an app fills this in; the service does not send it.
    #[serde(skip)]
    pub at_work: Vec<Hand>,
    /// Where it changed files or opened a pull request, the latest first; [`Thread::repositories`] reads them.
    #[serde(skip_serializing_if = "unset")]
    pub repos: Vec<WorkedIn>,
    /// The cloud machine its agent works on; none: this computer.
    #[serde(skip_serializing_if = "unset")]
    pub cloud: Option<Cloud>,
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
    #[serde(rename = "board")]
    Card(Card),
    TurnEnd {
        secs: u64,
        reason: String,
    },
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
    #[serde(default, skip_serializing_if = "unset")]
    pub asking: u64,
    pub tool: String,
    pub detail: String,
    pub options: Vec<Choice>,
    /// The questions of an agent in parts. None for a permission, for a form with other fields, and from an older service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub questions: Option<crate::Questions>,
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
    /// What tells each of them from every other one, in the same order. An older service sends none.
    #[serde(default)]
    pub keys: Vec<u64>,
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
    /// None of its accounts is signed in, as far as the service knows.
    #[serde(default)]
    pub signed_out: bool,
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
    /// What went wrong beside the threads, as long as it lasts.
    #[serde(default)]
    pub warnings: Vec<Warning>,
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
        #[serde(default)]
        keys: Vec<u64>,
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
    Warnings {
        warnings: Vec<Warning>,
    },
}

#[cfg(test)]
mod tests {
    use super::{Approval, Choice, Linked, Status, Thread};

    #[test]
    fn a_thread_says_nothing_of_what_it_does_not_have_and_reads_the_same() {
        let read = |json: &str| serde_json::from_str::<Thread>(json).unwrap();
        let none = serde_json::to_string(&Thread::default()).unwrap();
        assert_eq!(read(&none), Thread::default());
        assert_eq!(read("{}"), Thread::default());
        assert!(
            none.len() < 130 && !none.contains("null") && !none.contains("[]"),
            "{none}"
        );
        let full = Thread {
            id: "t".into(),
            project: Some("p".into()),
            settled: true,
            snoozed: Some(0),
            group: Some(String::new()),
            linked: vec![Linked::default()],
            stood: Some(7),
            ..Thread::default()
        };
        assert_eq!(read(&serde_json::to_string(&full).unwrap()), full);
    }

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
        let control = |unread| Thread {
            control: true,
            unread,
            ..Thread::default()
        };
        assert_eq!(control(true).news(Status::Working), Some("Finished"));
        assert_eq!(control(false).news(Status::Working), None);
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
        let long = choice("Yes, and allow every other command too", "allow_always");
        (approval.tool, approval.options) = ("Run ls".into(), vec![long]);
        assert_eq!((approval.heading(), approval.answers().1), ("Run ls", true));
    }
}
