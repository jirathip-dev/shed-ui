mod browser;
mod device;
mod files;
mod git;
mod page;
mod project;
mod terminal;
mod thread;
mod timeline;

use shed_ui_client::Link;
use shed_ui_core::{
    Agent, BrowserCall, Command, Defaults, DeviceCall, FilesCall, GitCall, Named, PageCall, Project, ProjectCall,
    Snapshot, TerminalCall, Thread, ThreadCall,
};

#[uniffi::remote(Enum)]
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

#[uniffi::remote(Enum)]
pub enum Link {
    Connecting,
    Online,
    Offline,
    Unpaired,
}

#[uniffi::remote(Record)]
pub struct Snapshot {
    pub host: String,
    pub version: String,
    pub shed: Option<String>,
    pub projects: Vec<Project>,
    pub threads: Vec<Thread>,
    pub agents: Vec<Agent>,
    pub defaults: Defaults,
}

#[uniffi::remote(Record)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub models: Vec<Named>,
    pub efforts: Vec<String>,
}

#[uniffi::remote(Record)]
pub struct Named {
    pub id: String,
    pub name: String,
}
