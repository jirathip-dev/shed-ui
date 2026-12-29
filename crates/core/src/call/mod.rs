mod applet;
mod board;
mod browser;
mod device;
mod files;
mod git;
mod glass;
mod limit;
mod page;
mod project;
mod shelf;
mod terminal;
mod thread;
mod write;

pub use applet::AppletCall;
pub use board::BoardCall;
pub use browser::BrowserCall;
pub use device::{DeviceCall, PairRequest, Paired};
pub use files::FilesCall;
pub use git::{Commit, DiffScope, GitCall};
pub use glass::GlassCall;
pub use limit::LimitCall;
pub use page::PageCall;
pub use project::{Dir, Found, Inside, ProjectCall};
pub use shelf::ShelfCall;
pub use terminal::TerminalCall;
pub use thread::{Picked, StartThread, ThreadCall};
pub use write::WriteCall;

use serde::{Deserialize, Serialize};

use crate::applet::Told;
use crate::board::Board;
use crate::git::Git;
use crate::glass::Glass;
use crate::mention::Offer;
use crate::model::{Detail, Device, Entry, Port, Project, Thread};
use crate::page::{Outcome, Page};
use crate::said::Hit;

/// The header that tells the apps of one device apart.
pub const APP: &str = "x-app";

/// Everything a client can ask the service to do, sent as one JSON body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "area", rename_all = "snake_case")]
pub enum Command {
    Applet(AppletCall),
    Board(BoardCall),
    Browser(BrowserCall),
    Device(DeviceCall),
    Files(FilesCall),
    Git(GitCall),
    Glass(GlassCall),
    Limit(LimitCall),
    Page(PageCall),
    Project(ProjectCall),
    Shelf(ShelfCall),
    Terminal(TerminalCall),
    Thread(ThreadCall),
    Write(WriteCall),
}

macro_rules! areas {
    ($($area:ident: $call:ident,)*) => {$(
        impl From<$call> for Command {
            fn from(call: $call) -> Self {
                Self::$area(call)
            }
        }
    )*};
}

areas! {
    Applet: AppletCall,
    Board: BoardCall,
    Browser: BrowserCall,
    Device: DeviceCall,
    Files: FilesCall,
    Git: GitCall,
    Glass: GlassCall,
    Limit: LimitCall,
    Page: PageCall,
    Project: ProjectCall,
    Shelf: ShelfCall,
    Terminal: TerminalCall,
    Thread: ThreadCall,
    Write: WriteCall,
}

impl Command {
    /// The part of the service that hears it.
    #[must_use]
    pub const fn area(&self) -> &'static str {
        match self {
            Self::Applet(_) => "applet",
            Self::Board(_) => "board",
            Self::Browser(_) => "browser",
            Self::Device(_) => "device",
            Self::Files(_) => "files",
            Self::Git(_) => "git",
            Self::Glass(_) => "glass",
            Self::Limit(_) => "limit",
            Self::Page(_) => "page",
            Self::Project(_) => "project",
            Self::Shelf(_) => "shelf",
            Self::Terminal(_) => "terminal",
            Self::Thread(_) => "thread",
            Self::Write(_) => "write",
        }
    }
}

/// The service's answer to a [`Command`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum Reply {
    Done,
    Project { project: Box<Project> },
    Found { found: Found },
    Inside { inside: Inside },
    Thread { thread: Box<Thread> },
    Detail { detail: Box<Detail> },
    Git { git: Git },
    Text { text: String },
    Prompt { text: String, files: Vec<String> },
    Names { names: Vec<String> },
    Commits { commits: Vec<Commit> },
    Offers { offers: Vec<Offer> },
    Entries { entries: Vec<Entry> },
    Hits { hits: Vec<Hit> },
    Terminal { terminal: String },
    Code { code: String, expires: u64 },
    Devices { devices: Vec<Device> },
    Ports { ports: Vec<Port> },
    Page { page: Box<Page> },
    Outcome { outcome: Outcome },
    Applet { told: Told },
    Boards { boards: Vec<Board> },
    Glasses { glasses: Vec<Glass> },
}

/// The body of every failed request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub error: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_names_its_area_and_what_to_do() {
        for (command, wire) in [
            (
                Command::from(ThreadCall::Stop { thread: "t".into() }),
                r#"{"area":"thread","do":"stop","thread":"t"}"#,
            ),
            (DeviceCall::List.into(), r#"{"area":"device","do":"list"}"#),
            (ProjectCall::Find.into(), r#"{"area":"project","do":"find"}"#),
            (
                ProjectCall::Look { path: None }.into(),
                r#"{"area":"project","do":"look","path":null}"#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&command).unwrap(), wire);
            assert_eq!(serde_json::from_str::<Command>(wire).unwrap(), command);
        }
        let start = Command::from(ThreadCall::Start(StartThread::default()));
        let wire = serde_json::to_string(&start).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&wire).unwrap(), start);
    }

    #[test]
    fn folders_are_told_under_their_own_names() {
        let dir = Dir {
            name: "atlas".into(),
            git: true,
            used: Some(7),
            ..Dir::default()
        };
        let found = Found {
            projects: vec![dir.clone()],
            all: true,
        };
        let inside = Inside {
            folders: vec![dir],
            ..Inside::default()
        };
        for (reply, start) in [
            (Reply::Found { found }, r#"{"reply":"found","found":{"projects":[{"#),
            (Reply::Inside { inside }, r#"{"reply":"inside","inside":{"path":"#),
        ] {
            let wire = serde_json::to_string(&reply).unwrap();
            assert!(wire.starts_with(start), "{wire}");
            assert_eq!(serde_json::from_str::<Reply>(&wire).unwrap(), reply);
        }
    }

    #[test]
    fn what_was_chosen_for_a_new_thread_can_be_chosen_again() {
        let start = StartThread {
            agent: "one".into(),
            model: Some("large".into()),
            effort: Some("high".into()),
            access: crate::Access::Full,
            worktree: true,
            ..StartThread::default()
        };
        let choices = start.choices();
        assert_eq!(choices.agent.as_deref(), Some("one"));
        assert_eq!((choices.model, choices.effort), (start.model, start.effort));
        assert_eq!((choices.access, choices.worktree), (start.access, true));
    }
}
