use crate::db::Record;
use crate::repos::{Kind, Wish};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use shed_ui_core::{Status, Thread, Tie};

use crate::awake::Awake;
use crate::ground::holder;
use crate::health::{Level, Reading};
use crate::hub::Hub;
use crate::{Error, moment, now};
use shed_ui_forge::{git, text};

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
    /// Days until the clean worktree of a settled thread is removed; 0 for never.
    pub clean_days: u64,
    /// Keep the computer from sleeping while an agent works.
    pub awake: bool,
    pub limits: Limits,
}

/// What a thread does by itself when its agent reaches a usage limit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    /// Go on once the limit resets.
    pub resume: bool,
    /// Stay out of the way until then.
    pub snooze: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            settle_days: 7,
            settle_merged: true,
            archive_days: 0,
            clean: false,
            clean_days: 0,
            awake: true,
            limits: Limits::default(),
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
    if thread.active()
        || thread.pinned
        || thread.control
        || thread.watched
        || thread.archived
        || thread.snoozed.is_some()
    {
        return None;
    }
    if thread.settled {
        return quiet(rules.archive_days).then_some(Due::Archive);
    }
    let ended = matches!(thread.pull_state.as_deref(), Some("merged" | "closed"));
    let waits = thread.linked.iter().any(|l| l.kind == Tie::Pull && l.open());
    let open = waits || (thread.pull_state.is_some() && !ended);
    let merged = rules.settle_merged && ended && !waits;
    let old = !open && quiet(rules.settle_days) && !thread.unread && thread.status != Status::Failed;
    (merged || old).then_some(Due::Settle)
}

impl Hub {
    pub fn rules(&self) -> Rules {
        self.world().db.get("rules").ok().flatten().unwrap_or_default()
    }

    fn mind_all(self: &Arc<Self>, up: u64) {
        self.tidy(now());
        self.mind_limits(now());
        self.mind_control(now());
        self.mind_deeds(now());
        self.mind_left(now());
        self.mind_kept();
        self.mind_open(now(), up);
        self.run_due(now());
        self.drop_old_secrets();
        self.mind_leaves(now());
    }

    /// Do what has come due, for as long as the service runs.
    pub fn keep(self: Arc<Self>) {
        let started = format!("Started version {}", env!("CARGO_PKG_VERSION"));
        self.health.journal.write(Level::Note, &started);
        self.hold_ways();
        self.follow_held();
        let [hub, watcher, puller, finisher, nurse] = [(); 5].map(|()| Arc::clone(&self));
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(3));
                finisher.mind_settled();
                finisher.mind_moves();
                finisher.mind_helpers();
                finisher.mind_lists();
                finisher.mind_clouds();
            }
        });
        std::thread::spawn(move || {
            let mut fit = crate::health::Fit::default();
            loop {
                fit.round(shed_ui_forge::fit::unfit);
                nurse.mark_online(now()).ok();
                nurse.feel(Reading::now(&nurse.config.data).with_git(&fit.git));
                nurse.mind_computers(now());
                std::thread::sleep(Duration::from_secs(30));
            }
        });
        std::thread::spawn(move || {
            let (mut awake, born) = (Awake::default(), Instant::now());
            loop {
                awake.mind(&self);
                self.mind_all(born.elapsed().as_secs());
                std::thread::sleep(Duration::from_secs(5));
            }
        });
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_mins(3));
                hub.look_at_pulls();
                hub.look_at_linked();
                hub.learn_all_shared();
                hub.clear_trees(now());
                hub.air_held(now());
            }
        });
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_mins(2));
                watcher.mind_pulls();
                watcher.send_kept();
            }
        });
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_mins(10));
                puller.pull_projects();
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
        let mut away = Vec::new();
        for (id, due) in moves {
            match due {
                Due::Wake => drop(self.edit(&id, |r| {
                    (r.thread.snoozed, r.thread.unread, r.thread.updated) = (None, true, now);
                    r.thread.rise(moment());
                })),
                Due::Settle => drop(self.edit(&id, |r| r.thread.settled = true)),
                Due::Archive => {
                    if self.archive(&id, true).is_ok() {
                        away.push(id);
                    }
                }
            }
        }
        self.free_below(&away);
    }

    fn free_below(&self, away: &[String]) {
        let left = |t: &&Thread| !t.archived && t.parent.as_ref().is_some_and(|p| away.contains(p));
        let left: Vec<String> = {
            let world = self.world();
            let threads = world.threads.values().map(|l| &l.record.thread);
            threads.filter(left).map(|t| t.id.clone()).collect()
        };
        for id in left {
            self.edit(&id, |r| r.thread.stand_alone()).ok();
        }
    }

    /// Remove the worktrees of threads that settled long ago, when no work is lost by it.
    pub fn clear_trees(&self, now: u64) {
        let rules = self.rules();
        let due = |t: &Thread| {
            let quiet = now.saturating_sub(t.updated) > rules.clean_days.saturating_mul(DAY);
            t.worktree && t.settled && !t.pinned && !t.active() && quiet
        };
        let world = self.world();
        let all = world.threads.values().map(|l| &l.record);
        let old: Vec<Record> = all
            .filter(|r| rules.clean_days > 0 && due(&r.thread) && Path::new(&r.thread.cwd).exists())
            .cloned()
            .collect();
        drop(world);
        for record in old.iter().filter(|r| can_return(r)) {
            self.take_down(record, Wish::Rule).ok();
        }
    }

    /// Put a thread away, or bring it back.
    pub fn archive(&self, id: &str, archived: bool) -> Result<shed_ui_core::Reply, Error> {
        let reply = self.edit(id, |r| {
            (r.thread.archived, r.thread.settled, r.thread.snoozed) = (archived, archived, None);
        })?;
        if archived && self.rules().clean {
            let record = self.world().live(id)?.record.clone();
            self.take_down(&record, Wish::Rule).ok();
        }
        Ok(reply)
    }

    /// Bring one back that the person chose. When the thread above it is gone or put away, no list would show it, so it stands for itself from now on.
    pub fn unarchive(&self, id: &str) -> Result<shed_ui_core::Reply, Error> {
        let alone = {
            let world = self.world();
            world.is_left(world.thread(id)?)
        };
        self.edit(id, |r| {
            (r.thread.archived, r.thread.settled, r.thread.snoozed) = (false, false, None);
            if alone {
                r.thread.stand_alone();
            }
        })
    }

    /// Learn which threads have a pull request, and how it stands.
    pub fn look_at_pulls(&self) {
        let recent = |t: &&Thread| {
            let open = t.pull_state.as_deref().is_none_or(|s| s == "open");
            let fresh = t.pull_state.is_some() || now().saturating_sub(t.updated) < 14 * DAY;
            open && !t.settled && !t.archived && fresh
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
                    r.thread.linked.retain(|l| l.link != link);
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
        let link = thread.pull_request.as_deref();
        let look = |dir: &Path| self.forge_of(dir)?.standing(link, branch);
        let found = if link.is_some() {
            let record = self.world().live(&thread.id).ok()?.record.clone();
            look(&self.pull_dir(&record))?
        } else {
            let all = self.checkouts(&thread.id).ok()?.into_iter();
            let mut all = all.filter(|c| !c.missing && c.kind != Kind::Module);
            let (at, found) = all.find_map(|c| look(&c.path).map(|found| (c, found)))?;
            let link = text(&found, "/url");
            let mut world = self.world();
            let ground = holder(&at.path, &world.projects);
            world.work_in(&thread.id, ground.as_slice(), &mut |e| self.emit(e));
            let keep = |r: &mut Record| drop(r.pulls.insert(at.name.unwrap_or_default(), link));
            world.edit(&thread.id, &|e| self.emit(e), keep).ok();
            found
        };
        Some((text(&found, "/url"), text(&found, "/state").to_lowercase()))
    }
}

fn can_return(record: &Record) -> bool {
    let branch = record.thread.branch.as_deref().unwrap_or_default();
    let repo = record.repo.as_deref().map(Path::new);
    !branch.is_empty() && repo.is_some_and(|r| git::knows(r, &format!("refs/heads/{branch}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use shed_ui_core::Linked;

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

    #[test]
    fn an_open_pull_request_keeps_a_thread_from_settling() {
        let is = |t: Thread, days: u64| due(&t, &Rules::default(), days * DAY);
        let with = |kind, state: &str| Thread {
            linked: vec![Linked {
                kind,
                state: Some(state.into()),
                ..Linked::default()
            }],
            pull_state: Some("merged".into()),
            updated: 0,
            ..Thread::default()
        };
        let own = Thread {
            pull_state: Some("open".into()),
            updated: 0,
            ..Thread::default()
        };
        for days in [0, 8] {
            assert_eq!(is(with(Tie::Pull, "open"), days), None);
            assert_eq!(is(own.clone(), days), None);
        }
        assert_eq!(is(with(Tie::Pull, "merged"), 0), Some(Due::Settle));
        assert_eq!(is(with(Tie::Issue, "open"), 0), Some(Due::Settle));
    }
}
