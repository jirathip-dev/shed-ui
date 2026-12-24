mod browser;
mod device;
mod files;
mod git;
mod page;
mod project;
mod terminal;
mod thread;

pub use browser::BrowserCall;
pub use device::{DeviceCall, PairRequest, Paired};
pub use files::FilesCall;
pub use git::{DiffScope, GitCall};
pub use page::PageCall;
pub use project::ProjectCall;
pub use terminal::TerminalCall;
pub use thread::{StartThread, ThreadCall};

use serde::{Deserialize, Serialize};

use crate::mention::Offer;
use crate::model::{Detail, Device, Entry, Git, Port, Project, Thread};
use crate::page::{Outcome, Page};

/// Everything a client can ask the service to do, sent as one JSON body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "area", rename_all = "snake_case")]
pub enum Command {
    Browser(BrowserCall),
    Device(DeviceCall),
    Files(FilesCall),
    Git(GitCall),
    Page(PageCall),
    Project(ProjectCall),
    Terminal(TerminalCall),
    Thread(ThreadCall),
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
    Browser: BrowserCall,
    Device: DeviceCall,
    Files: FilesCall,
    Git: GitCall,
    Page: PageCall,
    Project: ProjectCall,
    Terminal: TerminalCall,
    Thread: ThreadCall,
}

/// The service's answer to a [`Command`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum Reply {
    Done,
    Project { project: Project },
    Thread { thread: Thread },
    Detail { detail: Box<Detail> },
    Git { git: Git },
    Text { text: String },
    Prompt { text: String, files: Vec<String> },
    Names { names: Vec<String> },
    Offers { offers: Vec<Offer> },
    Entries { entries: Vec<Entry> },
    Terminal { terminal: String },
    Code { code: String, expires: u64 },
    Devices { devices: Vec<Device> },
    Ports { ports: Vec<Port> },
    Page { page: Box<Page> },
    Outcome { outcome: Outcome },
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
        ] {
            assert_eq!(serde_json::to_string(&command).unwrap(), wire);
            assert_eq!(serde_json::from_str::<Command>(wire).unwrap(), command);
        }
        let start = Command::from(ThreadCall::Start(StartThread::default()));
        let wire = serde_json::to_string(&start).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&wire).unwrap(), start);
    }
}
