mod applet;
mod browser;
mod device;
mod files;
mod first;
mod git;
mod glass;
mod limit;
mod page;
mod project;
mod shelf;
mod terminal;
mod there;
mod thread;
mod timeline;
mod write;

use shed_ui_client::Link;
use shed_ui_core::aim::Aimed;
use shed_ui_core::{
    Agent, AppletCall, BrowserCall, Command, Defaults, DeviceCall, Emblem, FilesCall, Fleet, GitCall, GlassCall,
    LimitCall, Named, PageCall, Project, ProjectCall, ShelfCall, Snapshot, Strain, TerminalCall, There, Thread,
    ThreadCall, Warning, WriteCall,
};

#[uniffi::remote(Enum)]
pub enum Command {
    Applet(AppletCall),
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
    pub strains: Vec<Strain>,
    pub fleet: Fleet,
    pub warnings: Vec<Warning>,
    pub there: Vec<There>,
}

#[uniffi::remote(Record)]
pub struct Fleet {
    pub computers: Vec<Named>,
    pub spread: bool,
}

#[uniffi::remote(Record)]
pub struct Strain {
    pub id: String,
    pub text: String,
    pub about: String,
}

#[uniffi::remote(Record)]
pub struct Warning {
    pub id: String,
    pub text: String,
    pub about: String,
    pub place: String,
}

#[uniffi::remote(Record)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub models: Vec<Named>,
    pub efforts: Vec<String>,
    pub modes: Vec<Named>,
    pub signed_out: bool,
    pub icon: Option<Emblem>,
}

#[uniffi::remote(Record)]
pub struct Emblem {
    pub day: String,
    pub night: Option<String>,
}

#[uniffi::remote(Record)]
pub struct Aimed {
    pub path: String,
    pub line: Option<u32>,
}

#[uniffi::remote(Record)]
pub struct Named {
    pub id: String,
    pub name: String,
}
