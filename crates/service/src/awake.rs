use std::io::Read as _;
use std::process::{Child, Command, Stdio};

use crate::health::Level;
use crate::hub::Hub;

/// Keeps this computer from sleeping for as long as it is held.
#[derive(Default)]
pub struct Awake {
    keeper: Option<Child>,
    gave_up: bool,
}

fn caffeinate() -> Command {
    let mut command = Command::new("/usr/bin/caffeinate");
    command.args(["-i", "-w", &std::process::id().to_string()]);
    command.stdin(Stdio::null());
    command
}

fn inhibitor() -> Command {
    let mut command = Command::new("systemd-inhibit");
    command.args(["--what=idle:sleep", "--who=shed-ui", "--why=An agent works"]);
    command.args(["--mode=block", "cat"]);
    command.stdin(Stdio::piped()).stderr(Stdio::piped());
    command
}

fn ending(keeper: &mut Child) -> Option<String> {
    let status = keeper.try_wait().ok()??;
    let mut said = String::new();
    if let (Some(_), Some(mut told)) = (status.code(), keeper.stderr.take()) {
        told.read_to_string(&mut said).ok();
    }
    let said = said.trim();
    Some(if said.is_empty() {
        format!("what keeps it awake ended by itself ({status})")
    } else {
        said.to_owned()
    })
}

impl Awake {
    fn hold(&mut self, wanted: bool, keeper: impl FnOnce() -> Command) -> Result<(), String> {
        let held = self.keeper.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
        if wanted == held {
            return Ok(());
        }
        self.let_go();
        if wanted {
            let quiet = keeper().stdout(Stdio::null()).spawn();
            self.keeper = Some(quiet.map_err(|e| e.to_string())?);
        }
        Ok(())
    }

    fn let_go(&mut self) {
        if let Some(mut child) = self.keeper.take() {
            child.kill().ok();
            child.wait().ok();
        }
    }

    fn try_to_hold(&mut self, wanted: bool, keeper: impl FnOnce() -> Command) -> Option<String> {
        if !wanted {
            self.let_go();
            self.gave_up = false;
            return None;
        }
        if self.gave_up {
            return None;
        }
        let ended = self.keeper.as_mut().and_then(ending);
        let why = ended.or_else(|| self.hold(true, keeper).err())?;
        self.let_go();
        self.gave_up = true;
        Some(format!(
            "This computer cannot be kept awake while an agent works: {why}"
        ))
    }

    /// Follow what the threads do.
    pub fn mind(&mut self, hub: &Hub) {
        if cfg!(target_os = "macos") {
            self.hold(hub.at_work(), caffeinate).ok();
        } else if let Some(why) = self.try_to_hold(hub.at_work(), inhibitor) {
            hub.health.journal.write(Level::Note, &why);
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.let_go();
    }
}

impl Hub {
    /// Whether an agent works and the person wants the computer to stay awake for it.
    pub fn at_work(&self) -> bool {
        let works = |t: &shed_ui_core::Thread| t.status.busy() && t.status != shed_ui_core::Status::Approval;
        self.rules().awake && self.world().threads.values().any(|l| works(&l.record.thread))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_holds_one_keeper_while_wanted_and_starts_another_when_that_ended() {
        let sleeper = |secs: &'static str| {
            move || {
                let mut command = Command::new("sleep");
                command.arg(secs);
                command
            }
        };
        let mut awake = Awake::default();
        awake.hold(false, sleeper("60")).unwrap();
        assert!(awake.keeper.is_none());
        awake.hold(true, sleeper("60")).unwrap();
        let first = awake.keeper.as_ref().unwrap().id();
        awake.hold(true, sleeper("60")).unwrap();
        assert_eq!(awake.keeper.as_ref().unwrap().id(), first);
        awake.keeper.as_mut().unwrap().kill().unwrap();
        awake.keeper.as_mut().unwrap().wait().unwrap();
        awake.hold(true, sleeper("60")).unwrap();
        assert_ne!(awake.keeper.as_ref().unwrap().id(), first);
        awake.hold(false, sleeper("60")).unwrap();
        assert!(awake.keeper.is_none());
    }

    fn starts(script: &str) -> (usize, usize) {
        let count = std::cell::Cell::new(0);
        let keeper = || {
            count.set(count.get() + 1);
            let mut command = Command::new("sh");
            command.args(["-c", script]).stderr(Stdio::piped());
            command
        };
        let (mut awake, mut told) = (Awake::default(), 0);
        for _ in 0..4 {
            told += usize::from(awake.try_to_hold(true, keeper).is_some());
            if let Some(child) = &mut awake.keeper {
                child.wait().unwrap();
            }
        }
        (count.get(), told)
    }

    #[test]
    fn a_keeper_that_ends_by_itself_is_started_once_and_told_of_once() {
        for script in ["echo No permission >&2; exit 1", "exit 0", "kill -9 $$"] {
            assert_eq!(starts(script), (1, 1), "{script}");
        }
    }

    #[test]
    fn each_work_starts_anew_whatever_became_of_the_one_before() {
        let count = std::cell::Cell::new(0);
        let short = || {
            count.set(count.get() + 1);
            let mut command = Command::new("sh");
            command.args(["-c", "exit 1"]).stderr(Stdio::piped());
            command
        };
        let mut awake = Awake::default();
        let mut look = |wanted| {
            let told = awake.try_to_hold(wanted, short).is_some();
            if let Some(child) = &mut awake.keeper {
                child.wait().unwrap();
            }
            told
        };
        let told = [true, false, true, true, true, false, true, true].map(&mut look);
        assert_eq!(told, [false, false, false, true, false, false, false, true]);
        assert_eq!(count.get(), 3);
        look(false);
        assert!(awake.keeper.is_none());
    }

    #[test]
    fn the_reason_is_told() {
        let refuses = || {
            let mut command = Command::new("sh");
            command
                .args(["-c", "echo No permission >&2; exit 1"])
                .stderr(Stdio::piped());
            command
        };
        let mut awake = Awake::default();
        assert_eq!(awake.try_to_hold(true, refuses), None);
        awake.keeper.as_mut().unwrap().wait().unwrap();
        let why = awake.try_to_hold(true, refuses).unwrap();
        assert!(
            why.contains("cannot be kept awake") && why.contains("No permission"),
            "{why}"
        );
        let missing = || Command::new("/nowhere/keeper");
        assert!(Awake::default().try_to_hold(true, missing).is_some());
    }
}
