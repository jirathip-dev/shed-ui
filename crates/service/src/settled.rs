use std::collections::BTreeMap;
use std::path::Path;

use shed_client::Calls as _;
use shed_client::proto::LsParams;
use shed_ui_core::shared::Script;
use shed_ui_core::{Body, Thread};
use shed_ui_forge::git;

use crate::Error;
use crate::bridge::THREAD;
use crate::hub::Hub;
use crate::terminals::SCRIPT;

/// The last lines of what a command said.
pub fn tail(said: &str) -> String {
    let lines: Vec<&str> = said.trim().lines().collect();
    let from = lines.len().saturating_sub(8);
    lines.get(from..).unwrap_or_default().join("\n")
}

impl Hub {
    /// Do what the scripts of a project do when one of its threads settles.
    pub fn mind_settled(&self) {
        let world = self.world();
        let moved = |r: &&crate::db::Record| r.thread.settled != r.tidied;
        let all: Vec<Thread> = world
            .threads
            .values()
            .map(|l| &l.record)
            .filter(moved)
            .map(|r| r.thread.clone())
            .collect();
        drop(world);
        for thread in all {
            self.edit(&thread.id, |r| r.tidied = thread.settled).ok();
            if thread.settled {
                self.finish_scripts(&thread);
            }
        }
    }

    fn finish_scripts(&self, thread: &Thread) {
        let project = thread.project.as_deref();
        let Some(project) = project.and_then(|p| self.world().project(p).cloned().ok()) else {
            return;
        };
        let scripts = project.all_scripts();
        self.close_scripts(&thread.id, scripts.iter().filter(|s| s.until_settle))
            .ok();
        if !thread.worktree {
            return;
        }
        for script in scripts.iter().filter(|s| s.on_settle) {
            if let Err(why) = self.run_quietly(thread, script) {
                let text = format!(
                    "The script {} failed after this thread settled:\n{}",
                    script.name, why.0
                );
                self.world()
                    .say(&thread.id, &|e| self.emit(e), Body::Note { text })
                    .ok();
            }
        }
    }

    fn close_scripts<'a>(&self, thread: &str, scripts: impl Iterator<Item = &'a Script>) -> Result<(), Error> {
        let names: Vec<&String> = scripts.map(|s| &s.name).collect();
        if names.is_empty() {
            return Ok(());
        }
        let labels = BTreeMap::from([(THREAD.to_owned(), thread.to_owned())]);
        let running = self.shed().ls(&LsParams {
            labels,
            ..LsParams::default()
        })?;
        let is = |t: &&shed_client::proto::TerminalInfo| t.labels.get(SCRIPT).is_some_and(|s| names.contains(&s));
        for terminal in running.iter().filter(is) {
            self.shed().close(&terminal.name)?;
            self.shell_closed(&terminal.name);
        }
        Ok(())
    }

    fn run_quietly(&self, thread: &Thread, script: &Script) -> Result<(), Error> {
        let at = Path::new(&thread.cwd);
        if !at.is_dir() {
            return Ok(());
        }
        self.run_for(thread.project.as_deref(), at, &script.command, &[])
    }

    /// Run a shell command with a project's values. A failure says how the command ended.
    pub fn run_for(&self, project: Option<&str>, at: &Path, command: &str, more: &[(&str, &str)]) -> Result<(), Error> {
        let values = self.values_for(project)?;
        let values = values.iter().map(|(k, v)| (k.as_str(), v.as_str()));
        let values: Vec<(&str, &str)> = values.chain(more.iter().copied()).collect();
        let (ok, out, err) = git::run_with(at, "/bin/sh", &["-c", command], &values)?;
        if ok {
            Ok(())
        } else {
            Err(Error(tail(&[out, err].concat())))
        }
    }
}
