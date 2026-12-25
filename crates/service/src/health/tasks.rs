use std::collections::BTreeMap;
use std::path::Path;

use shed_ui_forge::git;

use crate::{Error, fail};

const ROOTS: [&str; 2] = ["shed", "shed-ui-service"];

/// A program that shed or this service started, itself or through another.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub pid: u32,
    pub name: String,
    pub bytes: u64,
    /// Of one processor, in percent.
    pub busy: f64,
    /// How far below shed or the service it is; those themselves are 0.
    pub deep: usize,
}

struct Line {
    parent: u32,
    task: Task,
}

fn line(text: &str) -> Option<Line> {
    let mut words = text.split_whitespace();
    let pid = words.next()?.parse().ok()?;
    let parent = words.next()?.parse().ok()?;
    let blocks: u64 = words.next()?.parse().ok()?;
    let busy = words.next()?.parse().ok()?;
    let command = words.collect::<Vec<_>>().join(" ");
    let name = command.rsplit('/').next().unwrap_or_default().to_owned();
    let task = Task {
        pid,
        name,
        bytes: blocks.saturating_mul(1_024),
        busy,
        deep: 0,
    };
    Some(Line { parent, task })
}

fn below(lines: &BTreeMap<u32, Line>, pid: u32) -> Option<usize> {
    let mut at = pid;
    for deep in 0..64 {
        let one = lines.get(&at)?;
        if ROOTS.contains(&one.task.name.as_str()) {
            return Some(deep);
        }
        at = one.parent;
    }
    None
}

fn family(ps: &str) -> Vec<Task> {
    let lines: BTreeMap<u32, Line> = ps.lines().filter_map(line).map(|l| (l.task.pid, l)).collect();
    let mut all: Vec<Task> = lines
        .values()
        .filter_map(|l| {
            let deep = below(&lines, l.task.pid)?;
            Some(Task { deep, ..l.task.clone() })
        })
        .filter(|t| t.name != "ps")
        .collect();
    all.sort_by_key(|t| std::cmp::Reverse(t.bytes));
    all
}

/// Everything shed and this service run, the largest first.
pub fn tasks() -> Result<Vec<Task>, Error> {
    let (_, out, _) = git::run(Path::new("/"), "ps", &["-axo", "pid=,ppid=,rss=,pcpu=,comm="])?;
    Ok(family(&out))
}

/// Ask one of them to end, or end it at once.
pub fn end(pid: u32, name: &str, force: bool) -> Result<(), Error> {
    let known = tasks()?.into_iter().find(|t| t.pid == pid && t.name == name);
    match known {
        None => fail("That program is gone already"),
        Some(task) if task.deep == 0 => fail("shed and the service cannot be ended here"),
        Some(_) => {
            let signal = if force { "-KILL" } else { "-TERM" };
            let (ok, _, why) = git::run(Path::new("/"), "/bin/kill", &[signal, &pid.to_string()])?;
            if ok { Ok(()) } else { fail(why.trim()) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_shed_started_is_listed() {
        let ps = " 10 1 100 0.0 /opt/bin/shed\n 11 10 900 12.5 /usr/bin/node\n 12 11 50 0.1 /Applications/A b/tool\n\
                  20 1 999 9.0 /Applications/Mail\n 30 1 5 0.0 shed-ui-service\n 31 30 1 0.0 ps\n junk\n";
        let all = family(ps);
        let names: Vec<_> = all.iter().map(|t| (t.name.as_str(), t.deep)).collect();
        assert_eq!(names, [("node", 1), ("shed", 0), ("tool", 2), ("shed-ui-service", 0)]);
        assert_eq!(all[0].bytes, 921_600);
    }

    #[test]
    fn a_program_of_someone_else_is_not_ended() {
        assert!(end(1, "launchd", false).is_err());
    }
}
