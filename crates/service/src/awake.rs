use std::process::{Child, Command, Stdio};

use crate::hub::Hub;

/// Keeps this computer from sleeping for as long as it is held.
#[derive(Default)]
pub struct Awake(Option<Child>);

fn caffeinate() -> Command {
    let mut command = Command::new("/usr/bin/caffeinate");
    command.args(["-i", "-w", &std::process::id().to_string()]);
    command
}

impl Awake {
    fn hold(&mut self, wanted: bool, keeper: impl FnOnce() -> Command) {
        let held = self.0.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
        if wanted == held {
            return;
        }
        self.let_go();
        if wanted {
            let quiet = keeper().stdin(Stdio::null()).stdout(Stdio::null()).spawn();
            self.0 = quiet.ok();
        }
    }

    fn let_go(&mut self) {
        if let Some(mut child) = self.0.take() {
            child.kill().ok();
            child.wait().ok();
        }
    }

    /// Follow what the threads do.
    pub fn mind(&mut self, hub: &Hub) {
        self.hold(cfg!(target_os = "macos") && hub.at_work(), caffeinate);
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
        awake.hold(false, sleeper("60"));
        assert!(awake.0.is_none());
        awake.hold(true, sleeper("60"));
        let first = awake.0.as_ref().unwrap().id();
        awake.hold(true, sleeper("60"));
        assert_eq!(awake.0.as_ref().unwrap().id(), first);
        awake.0.as_mut().unwrap().kill().unwrap();
        awake.0.as_mut().unwrap().wait().unwrap();
        awake.hold(true, sleeper("60"));
        assert_ne!(awake.0.as_ref().unwrap().id(), first);
        awake.hold(false, sleeper("60"));
        assert!(awake.0.is_none());
    }
}
