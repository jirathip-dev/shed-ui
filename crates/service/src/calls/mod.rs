mod applet;
mod board;
mod branch;
mod browser;
mod device;
mod files;
mod git;
mod glass;
mod home;
mod limit;
pub mod mention;
mod once;
mod page;
mod project;
mod queue;
mod shelf;
mod terminal;
mod thread;
mod turn;
mod write;

pub use branch::{spoken, told};
pub use once::Reader;
pub use project::expand;

use shed_ui_core::place::parted;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use shed_client::Calls as _;
use shed_ui_core::{Command, Reply};

use crate::Error;
use crate::db::Record;
use crate::hub::Hub;

const HEARD: &str = "heard once";
const KNOWN: usize = 300;

impl Hub {
    /// Do what a client asked. `device` is the one that asked.
    pub fn call(self: &Arc<Self>, command: impl Into<Command>, device: &str) -> Result<Reply, Error> {
        match command.into() {
            Command::Applet(call) => self.applet_call(call),
            Command::Board(call) => self.board_call(call),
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

    /// Do it one time, however often a client that lost the answer asks again under the same name.
    pub fn call_once(self: &Arc<Self>, command: Command, device: &str, once: &str) -> Result<Reply, Error> {
        let name = format!("{device} {}", once.chars().take(80).collect::<String>());
        {
            let world = self.world();
            let mut heard: VecDeque<String> = world.db.get(HEARD)?.unwrap_or_default();
            if heard.contains(&name) {
                return Ok(Reply::Done);
            }
            heard.push_back(name.clone());
            heard.drain(..heard.len().saturating_sub(KNOWN));
            world.db.set(HEARD, &heard)?;
        }
        let done = self.call(command, device);
        if done.is_err() {
            let world = self.world();
            let mut heard: VecDeque<String> = world.db.get(HEARD)?.unwrap_or_default();
            heard.retain(|h| *h != name);
            world.db.set(HEARD, &heard)?;
        }
        done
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

    fn running(&self, id: &str) -> Result<Option<String>, Error> {
        let name = self.terminal(id)?;
        match self.shed().get(&name) {
            Ok(info) => Ok(info.live().then_some(name)),
            Err(e) if e.is(shed_client::proto::ErrorCode::NoSuchTerminal) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}
