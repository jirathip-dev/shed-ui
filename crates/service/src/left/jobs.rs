use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use shed_client::proto::ChildProc;
use shed_ui_core::fmt;
use shed_ui_forge::git;

/// How long a command listens on a port before it counts as one that stays.
pub const LISTENS: u64 = 30;
/// How long a thread waits for a command at most.
pub const LONGEST: u64 = 4 * 60 * 60;
const APART: u64 = 5;
const STALE: u64 = 75;
const KEPT: usize = 1000;
const SHELLS: [&str; 4] = ["bash", "sh", "zsh", "fish"];

/// A command that an agent left running when its turn ended, with everything below it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub pid: i32,
    /// Its number and those of everything below it.
    pub all: Vec<i32>,
    pub began: u64,
    pub what: String,
    /// Since when it was seen to listen on a port, without a break.
    pub listens: Option<u64>,
    /// It ran already as a later turn began.
    pub older: bool,
    /// It was seen to run after the last turn.
    pub seen: bool,
    /// The person heard that it runs for long.
    pub told: bool,
}

impl Job {
    fn same(&self, other: &Self) -> bool {
        let most = if self.what == other.what { STALE } else { APART };
        self.pid == other.pid && self.began.abs_diff(other.began) <= most
    }

    /// Take in what began below it since. Shed lists that alone.
    pub fn grows(&mut self, children: &[ChildProc]) {
        for child in children {
            if self.all.contains(&child.ppid) && !self.all.contains(&child.pid) {
                self.all.push(child.pid);
            }
        }
    }

    /// Whether it still runs, as far as [`alive`] was asked for it, by when it began. What shed told of it can be a minute old, so it can have begun before that.
    #[must_use]
    pub fn lives(&self, alive: &BTreeMap<i32, Option<u64>>) -> bool {
        let same = |began: u64| (self.began.saturating_sub(STALE)..=self.began + APART).contains(&began);
        alive.get(&self.pid).is_none_or(|began| began.is_some_and(same))
    }

    /// Note whether it listens on a port now, by the programs that do.
    pub fn look(&mut self, open: &BTreeSet<i32>, now: u64) {
        let listens = self.all.iter().any(|pid| open.contains(pid));
        self.listens = listens.then(|| self.listens.unwrap_or(now));
    }

    /// Whether nobody waits for it: it serves something, the person said so, or it took too long.
    #[must_use]
    pub fn stays(&self, spared: &BTreeSet<String>, now: u64) -> bool {
        let past = |since: u64, most: u64| now.saturating_sub(since) >= most;
        self.listens.is_some_and(|since| past(since, LISTENS))
            || past(self.began, LONGEST)
            || spared.contains(&self.what)
    }
}

fn seconds(elapsed: &str) -> Option<u64> {
    let (days, clock) = elapsed.split_once('-').unwrap_or(("0", elapsed));
    let part = |whole: Option<u64>, p: &str| Some(whole? * 60 + p.parse::<u64>().ok()?);
    Some(days.parse::<u64>().ok()? * 86_400 + clock.split(':').fold(Some(0), part)?)
}

/// When each of these processes began, with nothing for one that is over. None: nobody can say.
#[must_use]
pub fn alive(pids: &[i32]) -> Option<BTreeMap<i32, Option<u64>>> {
    if pids.is_empty() {
        return Some(BTreeMap::new());
    }
    let own = i32::try_from(std::process::id()).ok()?;
    let list: Vec<String> = pids.iter().chain([&own]).map(ToString::to_string).collect();
    let args = ["-o", "pid=,etime=", "-p", &list.join(",")];
    let (whole, said, why) = git::run(Path::new("/"), "ps", &args).ok()?;
    let runs = read(&said, own).filter(|_| whole && why.trim().is_empty())?;
    Some(pids.iter().map(|pid| (*pid, runs.get(pid).copied())).collect())
}

fn read(said: &str, own: i32) -> Option<BTreeMap<i32, u64>> {
    let row = |line: &str| {
        let (pid, elapsed) = line.trim().split_once(char::is_whitespace)?;
        Some((pid.parse().ok()?, crate::now().saturating_sub(seconds(elapsed.trim())?)))
    };
    let all: Option<BTreeMap<i32, u64>> = said.lines().map(row).collect();
    all.filter(|all| all.contains_key(&own))
}

fn is_shell(command: &str) -> bool {
    let mut words = command.split_whitespace();
    let program = words.next().unwrap_or_default().trim_start_matches('-');
    let name = program.rsplit('/').next().unwrap_or(program);
    let runs = words.next().is_some_and(|w| w.starts_with('-') && w.ends_with('c'));
    SHELLS.contains(&name) && runs
}

fn evaluated(command: &str) -> Option<String> {
    let (_, rest) = command.rsplit_once("&& eval '")?;
    let (said, _) = rest.rsplit_once("' < /dev/null")?;
    Some(said.replace(r#"'"'"'"#, "'"))
}

fn below<'a>(children: &'a [ChildProc], top: &'a ChildProc) -> Vec<&'a ChildProc> {
    let mut all = vec![top];
    let mut at = 0;
    while let Some(of) = all.get(at).map(|c| c.pid) {
        let more = children.iter().filter(|c| c.ppid == of);
        let more: Vec<_> = more.filter(|c| all.iter().all(|had| had.pid != c.pid)).collect();
        all.extend(more);
        at += 1;
    }
    all
}

fn named(all: &[&ChildProc]) -> String {
    let Some(top) = all.first() else { return String::new() };
    let program = all.iter().find(|c| !is_shell(&c.command)).unwrap_or(top);
    let said = evaluated(&top.command).unwrap_or_else(|| program.command.clone());
    fmt::plain(&said, KEPT)
}

/// What an agent left running, as shed lists it. `was` is what was known before.
#[must_use]
pub fn jobs(children: &[ChildProc], was: &[Job], now: u64) -> Vec<Job> {
    let ids: BTreeSet<i32> = children.iter().map(|c| c.pid).collect();
    let known = |c: &ChildProc| was.iter().any(|w| w.older && w.pid != c.pid && w.all.contains(&c.pid));
    let tops = children.iter().filter(|c| c.ppid == c.pid || !ids.contains(&c.ppid));
    let tops = tops.filter(|c| !known(c));
    let job = |top: &ChildProc| {
        let all = below(children, top);
        let new = Job {
            pid: top.pid,
            all: all.iter().map(|c| c.pid).collect(),
            began: now.saturating_sub(top.elapsed_s),
            what: named(&all),
            ..Job::default()
        };
        match was.iter().find(|w| w.same(&new)) {
            Some(before) => Job {
                all: new.all,
                began: before.began.min(new.began),
                older: false,
                ..before.clone()
            },
            None => new,
        }
    };
    tops.map(job).collect()
}

/// The one to name for a thread that has these, how many more there are, and whether the thread waits for it. The one it waits for longest comes first.
#[must_use]
pub fn foremost<'a>(jobs: &'a [Job], spared: &BTreeSet<String>, now: u64) -> Option<(&'a Job, usize, bool)> {
    let mut kinds: BTreeMap<bool, Vec<&Job>> = BTreeMap::new();
    for job in jobs {
        kinds.entry(job.stays(spared, now)).or_default().push(job);
    }
    let (stays, of) = kinds.into_iter().next()?;
    let first = of.iter().min_by_key(|j| j.began)?;
    Some((first, of.len() - 1, !stays))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 100_000;

    fn child(pid: i32, above: i32, elapsed_s: u64, command: &str) -> ChildProc {
        ChildProc {
            pid,
            ppid: above,
            elapsed_s,
            command: command.into(),
        }
    }

    fn none() -> BTreeSet<String> {
        BTreeSet::new()
    }

    fn listed(children: &[ChildProc]) -> Vec<Job> {
        jobs(children, &[], NOW)
    }

    fn first(jobs: &[Job], now: u64) -> Option<(String, usize, bool)> {
        foremost(jobs, &none(), now).map(|(j, more, waits)| (j.what.clone(), more, waits))
    }

    #[test]
    fn a_command_is_named_as_the_agent_gave_it() {
        let wrapped = r#"/bin/zsh -c source /a/snap.sh 2>/dev/null || true && eval 'echo '"'"'a b'"'"' && ./check' < /dev/null && pwd -P >| /tmp/x"#;
        let seen = listed(&[child(7, 1, 9, wrapped)]);
        assert_eq!(seen[0].what, "echo 'a b' && ./check");
        let under = [child(7, 1, 9, "/bin/bash -lc cargo test"), child(8, 7, 9, "cargo test")];
        assert_eq!(listed(&under)[0].what, "cargo test");
        let alone = [child(7, 1, 9, "/bin/sh -c true")];
        assert_eq!(listed(&alone)[0].what, "/bin/sh -c true");
        let long = "x".repeat(3000);
        assert_eq!(listed(&[child(7, 1, 9, &long)])[0].what.chars().count(), KEPT);
    }

    #[test]
    fn a_command_counts_once_with_all_below_it() {
        let tree = [
            child(9, 8, 5, "rustc"),
            child(8, 7, 8, "cargo build"),
            child(7, 1, 9, "sh -c cargo build"),
            child(20, 1, 3, "./watch"),
        ];
        let seen = listed(&tree);
        assert_eq!(seen.iter().map(|j| j.pid).collect::<Vec<_>>(), [7, 20]);
        assert_eq!(first(&seen, NOW), Some(("cargo build".into(), 1, true)));
        assert_eq!(first(&[], NOW), None);
    }

    #[test]
    fn what_listens_on_a_port_for_a_while_stays() {
        let server = [child(7, 1, 2, "sh -c npm run dev"), child(8, 7, 2, "npm run dev")];
        let open = BTreeSet::from([8]);
        let mut seen = listed(&server);
        seen[0].look(&open, NOW);
        assert!(first(&seen, NOW).unwrap().2);
        assert!(first(&seen, NOW + LISTENS - 1).unwrap().2);
        let mut later = jobs(&server, &seen, NOW + 1);
        later[0].look(&open, NOW + 1);
        assert_eq!(later[0].listens, Some(NOW));
        assert!(!first(&later, NOW + LISTENS).unwrap().2);
        later[0].look(&BTreeSet::from([9]), NOW + 2);
        assert_eq!(later[0].listens, None);
    }

    #[test]
    fn another_program_with_the_same_number_starts_anew() {
        let mut old = listed(&[child(7, 1, 500, "npm run dev")]);
        old[0].look(&BTreeSet::from([7]), NOW);
        let new = jobs(&[child(7, 1, 2, "./check")], &old, NOW + 60);
        assert_eq!((new[0].what.as_str(), new[0].listens), ("./check", None));
    }

    #[test]
    fn a_process_is_known_again_by_when_it_began() {
        let times = ["07", "01:07", "2:00:07", "3-02:00:07"].map(seconds);
        assert_eq!(times, [Some(7), Some(67), Some(7_207), Some(266_407)]);
        assert_eq!(seconds("?"), None);
        let own = i32::try_from(std::os::unix::process::parent_id()).unwrap();
        let mut child = std::process::Command::new("true").spawn().unwrap();
        child.wait().unwrap();
        let ended = i32::try_from(child.id()).unwrap();
        let found = alive(&[own, ended]).unwrap();
        assert!(found[&own].is_some() && found[&ended].is_none());
        assert_eq!(alive(&[ended]), Some(BTreeMap::from([(ended, None)])));
        assert_eq!(alive(&[-1]), None, "ps cannot say");
        let began = found[&own].unwrap();
        let job = |began| Job {
            pid: own,
            began,
            ..Job::default()
        };
        assert!(job(began + 60).lives(&found) && !job(began + 90).lives(&found));
        assert!(
            !job(began - 30).lives(&found),
            "another one with its number began later"
        );
    }

    #[test]
    fn an_old_report_does_not_make_a_command_younger() {
        let was = listed(&[child(7, 1, 100, "./check")]);
        let again = jobs(&[child(7, 1, 60, "./check")], &was, NOW);
        assert_eq!(again[0].began, NOW - 100);
    }

    #[test]
    fn what_begins_below_an_older_command_belongs_to_it() {
        let mut was = listed(&[child(7, 1, 500, "npm run dev")]);
        was[0].older = true;
        let new = [child(9, 7, 1, "node server.js"), child(12, 1, 1, "./check")];
        was[0].grows(&new);
        assert_eq!(was[0].all, [7, 9]);
        let seen = jobs(&new, &was, NOW);
        assert_eq!(seen.iter().map(|j| j.pid).collect::<Vec<_>>(), [12]);
    }

    #[test]
    fn a_thread_waits_for_what_ends_and_not_for_ever() {
        let both = [child(7, 1, 400, "npm run dev"), child(9, 1, 60, "./check")];
        let mut seen = listed(&both);
        seen[0].look(&BTreeSet::from([7]), NOW - LISTENS);
        assert_eq!(first(&seen, NOW), Some(("./check".into(), 0, true)));
        seen.retain(|j| j.pid == 7);
        assert_eq!(first(&seen, NOW), Some(("npm run dev".into(), 0, false)));
        let slow = listed(&[child(9, 1, LONGEST - 1, "./check")]);
        assert!(first(&slow, NOW).unwrap().2);
        assert!(!first(&slow, NOW + 1).unwrap().2);
        let spared = BTreeSet::from(["./check".to_owned()]);
        let quick = listed(&[child(9, 1, 1, "./check")]);
        assert!(!foremost(&quick, &spared, NOW).unwrap().2);
    }
    #[test]
    fn half_an_answer_of_ps_is_none_and_one_that_was_not_asked_for_is_not_over() {
        assert_eq!(read("  7 01:00\n  9 00:05\n", 9).map(|all| all.len()), Some(2));
        for half in ["", "  7 01:00\n", "  7 01:00\n  9", "  7\n  9 00:05\n"] {
            assert_eq!(read(half, 9), None, "{half:?}");
        }
        let job = Job {
            pid: 8,
            ..Job::default()
        };
        assert!(job.lives(&BTreeMap::from([(7, None)])) && !job.lives(&BTreeMap::from([(8, None)])));
    }
}
