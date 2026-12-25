use std::collections::BTreeSet;

use crate::hub::Hub;
use crate::repos::Kind;
use shed_ui_forge::history;

const KEY: &str = "catch-up";

impl Hub {
    /// Whether the default branch of every project is pulled by itself.
    pub fn catches_up(&self) -> bool {
        self.world().db.get(KEY).ok().flatten().unwrap_or(false)
    }

    pub fn set_catch_up(&self, on: bool) -> Result<(), crate::Error> {
        self.world().db.set(KEY, &on)
    }

    /// Pull the default branch of every project whose checkout is clean and where no agent works.
    pub fn pull_projects(&self) {
        if !self.catches_up() {
            return;
        }
        let world = self.world();
        let threads = world.threads.values().map(|l| &l.record.thread);
        let busy: BTreeSet<String> = threads
            .filter(|t| t.status.busy() && !t.worktree)
            .filter_map(|t| t.project.clone())
            .collect();
        let ids: Vec<String> = world.projects.iter().map(|p| p.id.clone()).collect();
        drop(world);
        for id in ids.iter().filter(|id| !busy.contains(*id)) {
            let all = self.checkouts(id).unwrap_or_default().into_iter();
            for at in all.filter(|c| c.kind != Kind::Module) {
                history::catch_up(&at.path).ok();
            }
        }
    }
}
