use std::cmp::Reverse;
use std::collections::BTreeSet;

use shed_ui_core::linked::{Pull, item};
use shed_ui_core::needs::{Need, needs};
use shed_ui_core::{Stand, Status, Thread, Why};

use crate::hub::World;
use crate::moment;

struct Entry<'a> {
    thread: &'a Thread,
    since: u64,
    word: &'static str,
    title: String,
    line: String,
}

#[derive(Default)]
struct Open<'a> {
    needs: Vec<Entry<'a>>,
    works: Vec<Entry<'a>>,
    done: Vec<Entry<'a>>,
}

fn asked<'a>(need: &Need<'a>, now: u64) -> Entry<'a> {
    Entry {
        thread: need.at,
        since: need.since,
        word: need.stand.word(),
        title: need.at.title.clone(),
        line: Why::of(need).says(now),
    }
}

fn names(pulls: &[Pull]) -> String {
    let names: Vec<&str> = pulls.iter().map(|p| p.name.as_str()).collect();
    names.join(", ")
}

impl<'a> Open<'a> {
    fn of(threads: &[&'a Thread], now: u64, today: u64) -> Self {
        let mut out = Self::default();
        let all = needs(threads);
        let counts = |n: &&Need<'_>| n.stand == Stand::NeedsYou || n.at.id == n.of.id;
        let taken: BTreeSet<&str> = all.iter().filter(counts).map(|n| n.at.id.as_str()).collect();
        out.needs = all.iter().map(|n| asked(n, now)).collect();
        out.needs
            .sort_by_key(|e| (e.word != Stand::Failed.word(), Reverse(e.since)));
        let mut told = BTreeSet::new();
        let mut merged = |thread: &'a Thread| -> Vec<Pull> {
            let mut pulls = thread.pulls();
            pulls.retain(|p| p.merged.is_some_and(|at| at >= today) && told.insert(item(&p.link)));
            pulls
        };
        let listed = |t: &&&'a Thread| !t.archived && t.moved.is_none() && t.parent.is_none() && !t.control;
        let own = threads.iter().filter(listed);
        let (rests, busy): (Vec<&'a Thread>, Vec<&'a Thread>) =
            own.partition(|t| !taken.contains(t.id.as_str()) && !t.status.busy());
        for thread in rests {
            let pulls = merged(thread);
            let ended = thread.finished.filter(|at| *at >= today);
            let ended = ended.filter(|_| thread.status == Status::Idle && thread.limit.is_none());
            if let Some(since) = ended.max(pulls.iter().filter_map(|p| p.merged).max()) {
                out.done.push(Entry {
                    thread,
                    since,
                    word: if pulls.is_empty() { "Done" } else { "Merged" },
                    title: thread.title.clone(),
                    line: names(&pulls),
                });
            }
        }
        for thread in busy {
            out.done.extend(merged(thread).into_iter().map(|pull| Entry {
                thread,
                since: pull.merged.unwrap_or_default(),
                word: "Merged",
                title: pull.title,
                line: pull.name,
            }));
            if !taken.contains(thread.id.as_str()) {
                let (stand, since) = thread.stand();
                out.works.push(Entry {
                    thread,
                    since: thread.working_since.unwrap_or(since),
                    word: stand.word(),
                    title: thread.title.clone(),
                    line: String::new(),
                });
            }
        }
        out.works.sort_by_key(|e| e.since);
        out.done.sort_by_key(|e| Reverse(e.since));
        out
    }

    fn says(&self, own: &str, part: (usize, usize)) -> String {
        let parts = [
            ("Needs the person", &self.needs),
            ("Works", &self.works),
            ("Done today", &self.done),
        ];
        let told = |(name, all): (&str, &Vec<Entry<'_>>)| {
            let lines = lines(all, own, part);
            (!lines.is_empty()).then(|| format!("{name}:\n{lines}"))
        };
        let parts: Vec<String> = parts.into_iter().filter_map(told).collect();
        if parts.is_empty() {
            let none = part.0 == 0;
            return if none {
                "Nothing is open right now."
            } else {
                "Nothing more is open."
            }
            .into();
        }
        parts.join("\n\n")
    }
}

fn lines(all: &[Entry<'_>], own: &str, (skip, most): (usize, usize)) -> String {
    let others: Vec<&Entry<'_>> = all.iter().filter(|e| e.thread.id != own).collect();
    let line = |e: &&Entry<'_>| {
        let more = if e.line.is_empty() {
            String::new()
        } else {
            format!(": {}", e.line)
        };
        format!("- {}: {} (thread {}){more}", e.word, e.title, e.thread.id)
    };
    let mut lines: Vec<String> = others.iter().skip(skip).take(most).map(line).collect();
    let end = skip.saturating_add(most);
    if let Some(left) = others.len().checked_sub(end).filter(|n| *n > 0) {
        lines.push(format!("- and {left} more, which open_now lists with skip {end}"));
    }
    lines.join("\n")
}

impl World {
    /// What is open now for a thread that keeps an eye on the others, after so many of each kind and at most so many lines of it. No conversation is read for it.
    pub fn open_now(&self, own: &str, now: u64, part: (usize, usize)) -> String {
        let threads: Vec<&Thread> = self.threads.values().map(|l| &l.record.thread).collect();
        Open::of(&threads, now, moment::today(now)).says(own, part)
    }
}

#[cfg(test)]
mod tests {
    use shed_ui_core::{Linked, Tie};

    use super::*;

    const TODAY: u64 = 1_000;

    fn thread(id: &str, status: Status, stood: u64) -> Thread {
        Thread {
            id: id.into(),
            title: format!("T{id}"),
            status,
            stood: Some(stood),
            working_since: status.busy().then_some(stood),
            ..Thread::default()
        }
    }

    fn done(id: &str, at: u64) -> Thread {
        Thread {
            finished: Some(at),
            ..thread(id, Status::Idle, at)
        }
    }

    fn says(threads: &[Thread], most: usize) -> String {
        let all: Vec<&Thread> = threads.iter().collect();
        Open::of(&all, 9_000, TODAY).says("own", (0, most))
    }

    #[test]
    fn what_needs_the_person_works_and_was_done_today_is_told_in_that_order() {
        assert_eq!(says(&[done("own", 5_000)], 9), "Nothing is open right now.");
        let helper = Thread {
            parent: Some("w".into()),
            task: true,
            asks: Some("Run ls".into()),
            ..thread("h", Status::Approval, 90)
        };
        let failed = Thread {
            error: Some("It broke".into()),
            ..thread("f", Status::Failed, 60)
        };
        let control = Thread {
            control: true,
            ..done("c", 5_000)
        };
        let all = [
            thread("w", Status::Working, 50),
            thread("v", Status::Starting, 20),
            thread("u", Status::Working, 10),
            helper,
            failed,
            control,
            done("d", 2_000),
            done("e", 3_000),
            done("old", 900),
        ];
        let want = "Needs the person:\n- Failed: Tf (thread f): It broke\n- Needs you: Tw (thread w): Run ls\n\n\
                    Works:\n- Working: Tu (thread u)\n- Starting: Tv (thread v)\n\n\
                    Done today:\n- Done: Te (thread e)\n- Done: Td (thread d)";
        assert_eq!(says(&all, 9), want);
    }

    #[test]
    fn a_pull_request_merged_today_is_told_once() {
        let pull = |n: u32, at| Linked {
            link: format!("https://example.com/pull/{n}"),
            kind: Tie::Pull,
            title: "Other".into(),
            merged: at,
            ..Linked::default()
        };
        let quiet = Thread {
            linked: vec![pull(7, Some(4_000)), pull(8, Some(10)), pull(9, None)],
            ..done("q", 500)
        };
        let busy = Thread {
            linked: vec![pull(7, Some(4_100)), pull(5, Some(5_000))],
            ..thread("b", Status::Working, 60)
        };
        let want = "Works:\n- Working: Tb (thread b)\n\n\
                    Done today:\n- Merged: Other (thread b): #5\n- Merged: Tq (thread q): #7";
        assert_eq!(says(&[quiet, busy], 9), want);
    }

    #[test]
    fn a_long_list_says_how_many_are_left_and_which_tool_tells_them() {
        let all: Vec<Thread> = (0..60).map(|n| thread(&n.to_string(), Status::Failed, n)).collect();
        let short = says(&all, 40);
        assert!(
            short.ends_with("- and 20 more, which open_now lists with skip 40"),
            "{short}"
        );
        let own: Vec<&Thread> = all.iter().collect();
        let rest = |skip| Open::of(&own, 9_000, TODAY).says("own", (skip, 15));
        assert!(
            rest(40).starts_with("Needs the person:\n- Failed: T19 (thread 19)"),
            "{}",
            rest(40)
        );
        assert!(rest(40).ends_with("- and 5 more, which open_now lists with skip 55"));
        assert!(rest(55).contains("- Failed: T0 (thread 0)"));
        assert_eq!(rest(60), "Nothing more is open.");
        assert_eq!(says(&all, 90).lines().count(), 61);
    }
}
