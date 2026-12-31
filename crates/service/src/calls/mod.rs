mod access;
mod applet;
mod branch;
mod browser;
mod device;
mod door;
mod files;
mod git;
mod glass;
mod home;
mod later;
mod launch;
mod limit;
pub mod mention;
mod once;
mod open;
mod page;
mod project;
mod queue;
mod repeat;
mod shelf;
mod stop;
mod terminal;
mod thread;
mod together;
mod turn;
mod write;

pub use branch::{BUSY, spoken};
pub use launch::in_reach;
pub use limit::free;
pub use once::Reader;
pub use project::expand;
pub use queue::{Pressed, Silence, never_went};
pub use repeat::{Doing, owner};
pub use stop::Since;

use shed_ui_core::place::parted;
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
            Command::Applet(call) => self.applet_call(call),
            Command::Browser(call) => self.browser_call(call),
            Command::Device(call) => self.device_call(call, device),
            Command::Files(call) => self.files_call(call),
            Command::Git(call) => self.git_call(call),
            Command::Glass(call) => self.glass_call(&call),
            Command::Limit(call) => self.limit_call(call),
            Command::Page(call) => self.page_call(call, device),
            Command::Project(call) => self.project_call(call),
            Command::Shelf(call) => self.shelf_call(call),
            Command::Terminal(call) => self.terminal_call(call, device),
            Command::Thread(call) => self.thread_call(call),
            Command::Write(call) => self.write_call(call),
        }
    }

    pub fn edit(&self, id: &str, change: impl FnOnce(&mut Record)) -> Result<Reply, Error> {
        let thread = self.world().edit(id, &|e| self.emit(e), change)?;
        Ok(Reply::Thread {
            thread: Box::new(thread),
        })
    }

    pub(crate) fn folder(&self, id: &str) -> Result<PathBuf, Error> {
        let (world, (id, _)) = (self.world(), parted(id));
        if let Ok(project) = world.project(id) {
            return Ok(PathBuf::from(&project.path));
        }
        Ok(PathBuf::from(&world.thread(id)?.cwd))
    }

    pub fn terminal(&self, id: &str) -> Result<String, Error> {
        Ok(self.world().live(id)?.record.terminal.clone())
    }

    pub(crate) fn running(&self, id: &str) -> Result<Option<String>, Error> {
        let name = self.terminal(id)?;
        match self.shed().get(&name) {
            Ok(info) => Ok(info.live().then_some(name)),
            Err(e) if e.is(shed_client::proto::ErrorCode::NoSuchTerminal) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}
