use std::path::{Path, PathBuf};

use shed_ui_core::{Action, Block, FOREVER, Glyph, Outcome, Page, Row, Thread, Tone, fmt};

use super::{Args, Doors, details, done, empty, line, long, sure, switch, tabs, unknown};
use crate::hub::Hub;
use crate::repos::{Only, Wish};
use crate::rules::{Limits, Rules};
use crate::{Error, fail, now};
use shed_ui_forge::git;
use shed_ui_forge::ignored::ROOM;

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("threads", |hub, rest| Ok(hub.threads_page(rest))),
        ("worktrees", |hub, _| Ok(hub.worktrees_page())),
        ("storage", |hub, _| hub.storage_page()),
    ],
    acts: &[
        ("threads", |hub, verb, args| hub.threads_act(verb, args)),
        ("storage", |hub, verb, args| hub.storage_act(verb, args)),
    ],
};

pub(super) fn weigh(dir: &Path) -> u64 {
    let at = dir.display().to_string();
    let out = git::run(Path::new("/"), "du", &["-sk", &at]);
    let kb = out.map_or(0, |(_, out, _)| {
        out.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0)
    });
    kb * 1_024
}

fn away(thread: &Thread, project: Option<&String>) -> Row {
    let mut row = Row::new(Glyph::Chat, &thread.title)
        .about(project.cloned().unwrap_or_else(|| thread.cwd.clone()))
        .side(fmt::ago(now(), thread.updated));
    row.thread = Some(thread.id.clone());
    row
}

fn every(days: u64) -> String {
    match days {
        0 => "Never".into(),
        1 => "After a day".into(),
        n => format!("After {n} days"),
    }
}

fn ruled(rules: &Rules) -> Vec<Block> {
    let fact = |name: &str, about: &str, value: String| Row::new(Glyph::None, name).about(about).side(value).into();
    let yes = |on: bool| if on { "Yes" } else { "No" }.to_owned();
    vec![
        fact(
            "Settle quiet threads",
            "Move them to Settled once nothing happened",
            every(rules.settle_days),
        ),
        fact(
            "Settle merged work",
            "When its pull request is merged or closed",
            yes(rules.settle_merged),
        ),
        fact(
            "Archive settled threads",
            "Out of the sidebar, still kept",
            every(rules.archive_days),
        ),
        fact(
            "Clean up worktrees",
            "Remove one with nothing uncommitted when its thread is archived",
            yes(rules.clean),
        ),
        fact(
            "Clean up settled worktrees",
            "Remove one with nothing uncommitted; a new message brings it back",
            every(rules.clean_days),
        ),
        fact(
            "Keep the computer awake",
            "While an agent works. A closed lid still lets it sleep",
            yes(rules.awake),
        ),
        fact(
            "Go on after a usage limit",
            "Continue by itself once the limit resets",
            yes(rules.limits.resume),
        ),
        fact(
            "Snooze at a usage limit",
            "Out of the way until the limit resets",
            yes(rules.limits.snooze),
        ),
    ]
}

fn rule_form(rules: &Rules) -> Action {
    Action::new("Change", "threads.rules")
        .input(
            line("settle_days", "Settle after this many quiet days, 0 for never").value(rules.settle_days.to_string()),
        )
        .input(switch(
            "settle_merged",
            "Settle when the pull request is merged or closed",
            rules.settle_merged,
        ))
        .input(
            line("archive_days", "Archive this many days after that, 0 for never")
                .value(rules.archive_days.to_string()),
        )
        .input(switch(
            "clean",
            "Remove the clean worktree of an archived thread",
            rules.clean,
        ))
        .input(
            line(
                "clean_days",
                "Remove clean worktrees of threads settled this many days, 0 for never",
            )
            .value(rules.clean_days.to_string()),
        )
        .input(switch(
            "awake",
            "Keep the computer awake while an agent works",
            rules.awake,
        ))
        .input(switch(
            "resume",
            "Go on by itself when a usage limit resets",
            rules.limits.resume,
        ))
        .input(switch(
            "snooze",
            "Snooze a thread until its usage limit resets",
            rules.limits.snooze,
        ))
}

struct Tree {
    path: PathBuf,
    thread: Option<Thread>,
    repo: Option<String>,
}

fn about(tree: &Tree, only: Option<&Only>) -> String {
    let branch = git::branch(&tree.path).unwrap_or_default();
    match only.filter(|o| !o.ignored.only.is_empty()) {
        Some(only) => format!("{branch}\nIgnored by git and only here: {}", only.named()),
        None => branch,
    }
}

fn question(only: &Only) -> String {
    let changed = match only.changed.len() {
        0 => "Its branch stays.".to_owned(),
        n => format!("Only here, and gone with it: {n} changed files, unpushed submodules or commits on no branch."),
    };
    let ignored = match only.ignored.only.len() {
        0 => String::new(),
        _ => format!(
            " Also gone, as git ignores them and only this folder has them: {}.",
            only.named()
        ),
    };
    format!("Remove this worktree? {changed}{ignored}")
}

fn removal(path: &Path, only: &Only) -> Action {
    sure("Remove", "threads.tree", question(only))
        .arg("path", path.display().to_string())
        .arg("told", only.digest())
}

fn asked_again(path: &Path, only: &Only, why: &str) -> Outcome {
    Outcome {
        text: Some(why.to_owned()),
        ask: Some(removal(path, only)),
        ..Outcome::default()
    }
}

impl Hub {
    pub(super) fn threads_page(&self, tab: &str) -> Page {
        let tab = if tab.is_empty() { "rules" } else { tab };
        let rules = self.rules();
        let mut blocks = if tab == "rules" {
            ruled(&rules)
        } else {
            self.put_away(tab == "archived")
        };
        if blocks.is_empty() {
            blocks.push(empty("Nothing here"));
        }
        Page {
            title: "Threads".into(),
            about: "What happens to threads by itself, and those that are out of the way.".into(),
            tabs: tabs(
                "threads",
                tab,
                &[("rules", "Rules"), ("snoozed", "Snoozed"), ("archived", "Archived")],
            ),
            actions: (tab == "rules").then(|| rule_form(&rules)).into_iter().collect(),
            blocks,
            ..Page::default()
        }
    }

    fn put_away(&self, archived: bool) -> Vec<Block> {
        let world = self.world();
        let mut threads: Vec<&Thread> = world.threads.values().map(|l| &l.record.thread).collect();
        threads.sort_by_key(|t| std::cmp::Reverse(t.updated));
        let row = |t: &&Thread| {
            let project = t.project.as_deref().and_then(|id| world.project(id).ok());
            let act = |name: &str, verb: &str| Action::new(name, format!("threads.{verb}")).arg("id", &t.id);
            let row = away(t, project.map(|p| &p.name));
            if archived {
                let gone = sure("Delete", "threads.delete", "Delete this thread and its messages?").arg("id", &t.id);
                return t
                    .archived
                    .then(|| row.act(act("Bring back", "restore")).act(gone).into());
            }
            let until = match t.snoozed? {
                FOREVER => "until you wake it".to_owned(),
                at => format!("wakes in {}", fmt::duration(at.saturating_sub(now()))),
            };
            Some(row.side(until).act(act("Wake now", "wake")).into())
        };
        threads.iter().filter_map(row).collect()
    }

    pub(super) fn threads_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "home" => self.set_trees_folder(args.get("path")).map(|()| done("Saved")),
            "rules" => {
                let rules = Rules {
                    settle_days: args.number("settle_days")?,
                    settle_merged: args.on("settle_merged"),
                    archive_days: args.number("archive_days")?,
                    clean: args.on("clean"),
                    clean_days: args.number("clean_days")?,
                    awake: args.on("awake"),
                    limits: Limits {
                        resume: args.on("resume"),
                        snooze: args.on("snooze"),
                    },
                };
                self.world().db.set("rules", &rules)?;
                Ok(done("Saved"))
            }
            "restore" => self
                .unarchive(args.need("id")?)
                .map(|_| done("It is back in the sidebar")),
            "wake" => self
                .edit(args.need("id")?, |r| r.thread.snoozed = None)
                .map(|_| done("It is back in the sidebar")),
            "delete" => self.delete_thread(args.need("id")?, false).map(|_| done("Deleted")),
            "tree" => self.delete_tree(args.need("path")?, args.get("told")),
            _ => unknown(),
        }
    }

    fn trees(&self) -> Vec<Tree> {
        let world = self.world();
        let mut out: Vec<Tree> = world
            .threads
            .values()
            .map(|l| &l.record)
            .filter(|r| r.thread.worktree && Path::new(&r.thread.cwd).exists())
            .map(|r| Tree {
                path: PathBuf::from(&r.thread.cwd),
                thread: Some(r.thread.clone()),
                repo: r.repo.clone(),
            })
            .collect();
        drop(world);
        let folders = |at: &Path| {
            let found = std::fs::read_dir(at).into_iter().flatten().flatten();
            found.map(|e| e.path()).filter(|p| p.is_dir()).collect::<Vec<_>>()
        };
        let usual = self.config.data.join("worktrees");
        let chosen = Some(self.trees_folder()).filter(|t| *t != usual);
        let homes = std::iter::once(usual).chain(chosen);
        for path in homes.flat_map(|h| folders(&h)).flat_map(|p| folders(&p)) {
            let beside = path.as_os_str().to_string_lossy().ends_with('+');
            if !beside && !out.iter().any(|t| t.path == path) {
                out.push(Tree {
                    repo: git::main_folder(&path),
                    path,
                    thread: None,
                });
            }
        }
        out
    }

    fn home_form(&self) -> Action {
        let path = line("path", "New worktrees go to, empty for the usual folder").hint("~/worktrees");
        let now = self.trees_folder().display().to_string();
        Action::new("Change the folder", "threads.home").input(path.value(now))
    }

    fn only(&self, tree: &Tree) -> Result<Only, Error> {
        if let Some(thread) = &tree.thread {
            let record = self.world().live(&thread.id)?.record.clone();
            return self.only_in(&record);
        }
        let mut room = ROOM;
        Only::of(&tree.path, tree.repo.as_deref().map(Path::new), &mut room)
    }

    pub(super) fn worktrees_page(&self) -> Page {
        let mut blocks: Vec<Block> = Vec::new();
        let trees = self.trees();
        let weights: Vec<(u64, Option<Only>)> = std::thread::scope(|scope| {
            let work: Vec<_> = trees
                .iter()
                .map(|t| scope.spawn(|| (weigh(&t.path), self.only(t).ok())))
                .collect();
            work.into_iter().map(|w| w.join().unwrap_or_default()).collect()
        });
        for (tree, (bytes, only)) in trees.iter().zip(weights) {
            let name = tree
                .path
                .file_name()
                .map_or_default(|n| n.to_string_lossy().into_owned());
            let title = tree.thread.as_ref().map_or(name, |t| t.title.clone());
            let mut row = Row::new(Glyph::Tree, title)
                .about(about(tree, only.as_ref()))
                .side(fmt::size(bytes));
            row.thread = tree.thread.as_ref().map(|t| t.id.clone());
            row = match (only.as_ref().map(Only::count), &tree.thread) {
                (None, _) => row.tag("Cannot be read", Tone::Bad),
                (Some(0), None) => row.tag("No thread", Tone::Plain),
                (Some(0), Some(_)) => row.tag("Clean", Tone::Good),
                (Some(n), _) => row.tag(format!("{n} only here"), Tone::Info),
            };
            let only = only.unwrap_or_default();
            let remove = removal(&tree.path, &only);
            let busy = tree.thread.as_ref().is_some_and(shed_ui_core::Thread::active);
            blocks.push(if busy { row } else { row.act(remove) }.into());
        }
        if blocks.is_empty() {
            blocks.push(empty("No thread has its own worktree"));
        }
        blocks.extend(details(vec![long(
            "New ones go to",
            self.trees_folder().display().to_string(),
        )]));
        Page {
            title: "Worktrees".into(),
            about: "Copies of a project, one for each thread, so that threads do not get in each other's way.".into(),
            actions: vec![self.home_form()],
            blocks,
            ..Page::default()
        }
    }

    fn delete_tree(&self, path: &str, told: &str) -> Result<Outcome, Error> {
        let trees = self.trees();
        let Some(tree) = trees.iter().find(|t| t.path == Path::new(path)) else {
            return fail("That worktree is gone");
        };
        if tree.thread.as_ref().is_some_and(shed_ui_core::Thread::active) {
            return fail("Its thread is still working");
        }
        let Some(repo) = &tree.repo else {
            return fail("The repository this worktree belongs to is gone. Remove the folder by hand.");
        };
        let only = self.only(tree)?;
        if only.digest() != told {
            return Ok(asked_again(
                &tree.path,
                &only,
                "What only this worktree has is different now",
            ));
        }
        let record = tree
            .thread
            .as_ref()
            .map(|t| self.world().live(&t.id).map(|l| l.record.clone()));
        let record = record.transpose()?;
        if let Some(record) = record.as_ref().filter(|r| !r.unmade) {
            let Err(why) = self.take_down(record, Wish::Person(told)) else {
                return Ok(done("Removed"));
            };
            let now = self.only(tree).ok().filter(|now| now.digest() != told);
            return now.map_or_else(|| Err(why.clone()), |now| Ok(asked_again(&tree.path, &now, &why.0)));
        }
        let _still = crate::files::still();
        match &record {
            Some(record) => self.as_before(record, &only)?,
            None => Only::of(&tree.path, Some(Path::new(repo)), &mut 0)?.still(&only)?,
        }
        if only.count() > 0 {
            git::drop_worktree(Path::new(repo), &tree.path)?;
        } else {
            git::remove_worktree(Path::new(repo), &tree.path)?;
        }
        Ok(done("Removed"))
    }

    pub(super) fn storage_page(&self) -> Result<Page, Error> {
        let data = &self.config.data;
        let file = |name: &str| std::fs::metadata(data.join(name)).map_or(0, |m| m.len());
        let database = ["shed-ui.sqlite", "shed-ui.sqlite-wal"].map(file).iter().sum();
        let row =
            |glyph, name: &str, about: &str, bytes: u64| Row::new(glyph, name).about(about).side(fmt::size(bytes));
        let uploads = weigh(&data.join("uploads"));
        let messages = self.world().db.count()?;
        let mut blocks: Vec<Block> = vec![
            row(Glyph::Chat, "Messages", &format!("{messages} entries"), database)
                .act(Action::new("Make smaller", "storage.compact"))
                .into(),
            row(Glyph::Archive, "Attachments", "Files sent with prompts", uploads)
                .act(sure(
                    "Clear",
                    "storage.uploads",
                    "Delete every file sent with a prompt? Agents keep their own copies.",
                ))
                .into(),
            row(
                Glyph::Tree,
                "Worktrees",
                "Copies of projects for threads",
                weigh(&data.join("worktrees")),
            )
            .to("worktrees")
            .into(),
            row(
                Glyph::Folder,
                "Folders without a project",
                "For threads that belong to none",
                weigh(&self.scratch()),
            )
            .to("scratch")
            .into(),
        ];
        blocks.extend(details(vec![long("Folder", data.display().to_string())]));
        Ok(Page {
            title: "Storage".into(),
            about: "What takes room on this computer, and what can go.".into(),
            blocks,
            ..Page::default()
        })
    }

    pub(super) fn storage_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "scratch" => self.delete_scratch(args.need("path")?)?,
            "compact" => self.world().db.compact()?,
            "uploads" => {
                let at = self.config.data.join("uploads");
                if at.exists() {
                    std::fs::remove_dir_all(at)?;
                }
            }
            _ => return unknown(),
        }
        Ok(done("Done"))
    }
}
