use shed_ui_core::{Defaults, Project, ProjectCall, Script};

#[uniffi::remote(Enum)]
pub enum ProjectCall {
    Add { path: String },
    Clone { url: String, parent: String },
    Rename { project: String, name: String },
    Remove { project: String },
}

#[uniffi::remote(Record)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    pub created: u64,
    pub defaults: Option<Defaults>,
    pub setup: String,
    pub scripts: Vec<Script>,
}

#[uniffi::remote(Record)]
pub struct Script {
    pub name: String,
    pub command: String,
}
