mod branch;
mod browser;
mod device;
mod files;
mod git;
pub mod mention;
mod page;
mod project;
mod queue;
mod terminal;
mod thread;
mod turn;

pub use project::expand;

use std::path::PathBuf;
use std::sync::Arc;

use shed_client::Calls as _;
use shed_ui_core::{Command, Reply};

use crate::Error;
use crate::db::Record;
use crate::hub::Hub;

impl Hub {
    /// Do what a client asked. `device` is the one that asked.
    pub fn call(self: &Arc<Self>, command: impl Into<Command>, device: &str) -> Result<Reply, Error> {
        match command.into() {
            Command::Browser(call) => self.browser_call(call),
            Command::Device(call) => self.device_call(call, device),
            Command::Files(call) => self.files_call(call),
            Command::Git(call) => self.git_call(call),
            Command::Page(call) => self.page_call(call),
            Command::Project(call) => self.project_call(call),
            Command::Terminal(call) => self.terminal_call(call, device),
            Command::Thread(call) => self.thread_call(call),
        }
    }

    pub fn edit(&self, id: &str, change: impl FnOnce(&mut Record)) -> Result<Reply, Error> {
        let thread = self.world().edit(id, &|e| self.emit(e), change)?;
        Ok(Reply::Thread { thread })
    }

    fn folder(&self, id: &str) -> Result<PathBuf, Error> {
        let world = self.world();
        if let Ok(project) = world.project(id) {
            return Ok(PathBuf::from(&project.path));
        }
        Ok(PathBuf::from(&world.thread(id)?.cwd))
    }

    fn terminal(&self, id: &str) -> Result<String, Error> {
        Ok(self.world().live(id)?.record.terminal.clone())
    }

    fn running(&self, id: &str) -> Result<Option<String>, Error> {
        let name = self.terminal(id)?;
        match self.shed().get(&name) {
            Ok(info) => Ok(info.live().then_some(name)),
            Err(e) if e.is(shed_client::proto::ErrorCode::NoSuchTerminal) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}
