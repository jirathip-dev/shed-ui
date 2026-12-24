use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use shed_ui_core::{Status, Thread};

use crate::hub::Hub;
use crate::{Error, now};
use shed_ui_forge::git;
use shed_ui_forge::text;

const DAY: u64 = 86_400;

/// When threads move out of the way by themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// Days without a message until a thread settles; 0 for never.
    pub settle_days: u64,
    pub settle_merged: bool,
    /// Days until a settled thread is archived; 0 for never.
    pub archive_days: u64,
    /// Remove the clean worktree of a thread that is archived.
    pub clean: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            settle_days: 7,
            settle_merged: true,
            archive_days: 0,
            clean: false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Due {
    Wake,
    Settle,
    Archive,
}

fn due(thread: &Thread, rules: &Rules, now: u64) -> Option<Due> {
    let quiet = |days: u64| days > 0 && now.saturating_sub(thread.updated) > days * DAY;
    if thread.snoozed.is_some_and(|at| at <= now) {
        return Some(Due::Wake);
    }
    if thread.status.busy() || thread.pinned || thread.archived || thread.snoozed.is_some() {
        return None;
    }
    if thread.settled {
        return quiet(rules.archive_days).then_some(Due::Archive);
    }
    let merged = rules.settle_merged && thread.pull_state.as_deref() == Some("merged");
    let old = quiet(rules.settle_days) && !thread.unread && thread.status != Status::Failed;
    (merged || old).then_some(Due::Settle)
}

impl Hub {
    pub fn rules(&self) -> Rules {
        self.world().db.get("rules").ok().flatten().unwrap_or_default()
    }

    /// Do what has come due, for as long as the service runs.
    pub fn keep(self: Arc<Self>) {
        let hub = Arc::clone(&self);
        std::thread::spawn(move || {
            loop {
                self.tidy(now());
                self.run_due(now());
                self.drop_old_secrets();
                std::thread::sleep(Duration::from_secs(5));
            }
        });
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_mins(3));
                hub.look_at_pulls();
            }
        });
    }

    /// Wake, settle and archive the threads whose time has come.
    pub fn tidy(&self, now: u64) {
        let rules = self.rules();
        let world = self.world();
        let threads = world.threads.values().map(|l| &l.record.thread);
        let moves: Vec<(String, Due)> = threads
            .filter_map(|t| Some((t.id.clone(), due(t, &rules, now)?)))
            .collect();
        drop(world);
        for (id, due) in moves {
            match due {
                Due::Wake => drop(self.edit(&id, |r| {
                    (r.thread.snoozed, r.thread.unread, r.thread.updated) = (None, true, now);
                })),
                Due::Settle => drop(self.edit(&id, |r| r.thread.settled = true)),
                Due::Archive => drop(self.archive(&id, true)),
            }
        }
    }

    /// Put a thread away, or bring it back.
    pub fn archive(&self, id: &str, archived: bool) -> Result<shed_ui_core::Reply, Error> {
        let reply = self.edit(id, |r| {
            (r.thread.archived, r.thread.settled, r.thread.snoozed) = (archived, archived, None);
        })?;
        if archived && self.rules().clean {
            let record = self.world().live(id)?.record.clone();
            let at = Path::new(&record.thread.cwd);
            if let Some(repo) = record.repo.filter(|_| at.exists()) {
                git::remove_worktree(Path::new(&repo), at).ok();
            }
        }
        Ok(reply)
    }

    /// Learn which threads have a pull request, and how it stands.
    pub fn look_at_pulls(&self) {
        let recent = |t: &&Thread| {
            let open = t.pull_state.as_deref().is_none_or(|s| s == "open");
            open && !t.settled && !t.archived && now().saturating_sub(t.updated) < 14 * DAY
        };
        let world = self.world();
        let threads: Vec<Thread> = world
            .threads
            .values()
            .map(|l| &l.record.thread)
            .filter(recent)
            .filter(|t| t.pull_request.is_some() || t.worktree)
            .cloned()
            .collect();
        drop(world);
        for thread in threads {
            if let Some((link, state)) = self.pull_of(&thread)
                && (thread.pull_request.as_ref(), thread.pull_state.as_ref()) != (Some(&link), Some(&state))
            {
                self.edit(&thread.id, |r| {
                    (r.thread.pull_request, r.thread.pull_state) = (Some(link), Some(state));
                })
                .ok();
            }
        }
    }

    fn pull_of(&self, thread: &Thread) -> Option<(String, String)> {
        let branch = thread.branch.as_deref().unwrap_or_default();
        if thread.pull_request.is_none() && branch.is_empty() {
            return None;
        }
        let forge = self.forge_of(Path::new(&thread.cwd))?;
        let found = forge.standing(thread.pull_request.as_deref(), branch)?;
        Some((text(&found, "/url"), text(&found, "/state").to_lowercase()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_wakes_settles_and_archives_but_leaves_what_is_pinned_busy_or_unread() {
        let rules = Rules {
            archive_days: 30,
            ..Rules::default()
        };
        let old = Thread {
            updated: 0,
            ..Thread::default()
        };
        let is = |t: Thread, days: u64| due(&t, &rules, days * DAY);
        assert_eq!(is(old.clone(), 6), None);
        assert_eq!(is(old.clone(), 8), Some(Due::Settle));
        for kept in [
            Thread {
                pinned: true,
                ..old.clone()
            },
            Thread {
                unread: true,
                ..old.clone()
            },
            Thread {
                status: Status::Working,
                ..old.clone()
            },
            Thread {
                snoozed: Some(99 * DAY),
                ..old.clone()
            },
        ] {
            assert_eq!(is(kept, 8), None);
        }
        let merged = Thread {
            pull_state: Some("merged".into()),
            ..old.clone()
        };
        assert_eq!(is(merged, 0), Some(Due::Settle));
        let asleep = Thread {
            snoozed: Some(DAY),
            ..old.clone()
        };
        assert_eq!(is(asleep, 1), Some(Due::Wake));
        let settled = Thread { settled: true, ..old };
        assert_eq!((is(settled.clone(), 29), is(settled, 31)), (None, Some(Due::Archive)));
    }
}
