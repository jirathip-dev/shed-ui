use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::StatusCode;
use shed_ui_core::{Command, TerminalCall};
use tokio::sync::Notify;

use crate::{Link, RETRY, Session, Shared, lock};

const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Sight {
    terminals: BTreeSet<String>,
    turn: u64,
    known: u64,
}

#[derive(Default)]
pub struct Eyes {
    sight: Mutex<Sight>,
    poke: Notify,
}

impl Eyes {
    fn next(&self) -> Option<(Vec<String>, u64)> {
        let sight = lock(&self.sight);
        (sight.known < sight.turn).then(|| (sight.terminals.iter().cloned().collect(), sight.turn))
    }

    pub(crate) fn again(&self) {
        lock(&self.sight).turn += 1;
        self.poke.notify_one();
    }
}

impl Session {
    /// Say which terminals are on screen. The service hears it until it knows, also after a lost connection.
    pub fn look(&self, terminals: BTreeSet<String>) {
        let mut sight = lock(&self.shared.eyes.sight);
        if sight.terminals != terminals {
            sight.terminals = terminals;
            drop(sight);
            self.shared.eyes.again();
        }
    }
}

impl Shared {
    async fn heard(&self, call: TerminalCall) -> Option<bool> {
        let request = self.asking(&Command::Terminal(call)).timeout(PATIENCE);
        match request.send().await.ok()?.status() {
            StatusCode::UNPROCESSABLE_ENTITY => Some(false),
            status => status.is_success().then_some(true),
        }
    }

    async fn show(&self, terminals: Vec<String>, turn: u64) -> Option<()> {
        let look = TerminalCall::Look {
            terminals: terminals.clone(),
            turn,
        };
        let older = !self.heard(look).await?;
        for terminal in terminals.into_iter().filter(|_| older) {
            self.heard(TerminalCall::Watch { terminal }).await?;
        }
        Some(())
    }

    pub(crate) async fn tell(self: Arc<Self>) {
        loop {
            self.eyes.poke.notified().await;
            while *lock(&self.link) == Link::Online
                && let Some((terminals, turn)) = self.eyes.next()
            {
                if self.show(terminals, turn).await.is_some() {
                    lock(&self.eyes.sight).known = turn;
                } else {
                    tokio::time::sleep(RETRY).await;
                }
            }
        }
    }
}
