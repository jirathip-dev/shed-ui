use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::model::{Defaults, Project};

/// The file in a project's folder that everyone who works on it shares.
pub const FILE: &str = "shed-ui.json";

/// A command a project offers in its threads' terminals.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Script {
    pub name: String,
    pub command: String,
    /// Runs in a thread's worktree when the thread settles.
    pub on_settle: bool,
    /// Its terminal closes when the thread settles.
    pub until_settle: bool,
    /// The page to open beside the thread while it runs.
    pub page: Option<String>,
}

/// Commands that make and remove a thread's worktree instead of git.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub create: String,
    pub remove: String,
}

/// How deep the submodules of a new worktree are checked out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modules {
    #[default]
    All,
    Top,
    Skip,
}

/// Which files a new worktree has.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Extent {
    pub modules: Modules,
    /// Git's patterns for a part of the files; none: all of them.
    pub parts: Vec<String>,
}

/// What the shared file of a project says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shared {
    /// Whether new threads get their own worktree.
    pub worktree: Option<bool>,
    /// Repositories in the folder that are left out, by name.
    pub ignore: Vec<String>,
    /// The shell command that prepares a new worktree.
    pub setup: String,
    pub scripts: Vec<Script>,
    pub layout: Option<Layout>,
    pub files: Option<Extent>,
    /// Commands that test or check the project, by their first words.
    pub tests: Vec<String>,
    /// Why the file could not be read.
    pub wrong: Option<String>,
}

impl Shared {
    /// Every command in the file and when it runs, for a person to allow.
    #[must_use]
    pub fn commands(&self) -> String {
        let mut out = String::new();
        let mut say = |when: &str, command: &str| {
            if !command.trim().is_empty() {
                let command = command.trim().replace('\n', "\n    ");
                writeln!(out, "{}:\n    {command}", when.replace('\n', " ")).ok();
            }
        };
        if let Some(layout) = &self.layout {
            say("To make a worktree", &layout.create);
            say("To remove a worktree", &layout.remove);
        }
        say("In every new worktree", &self.setup);
        for script in &self.scripts {
            let when = if script.on_settle {
                ", also when a thread settles"
            } else {
                ""
            };
            say(&format!("{}{when}", script.name), &script.command);
        }
        out.trim_end().to_owned()
    }
}

impl Project {
    /// Whether the person allowed the commands of the shared file as they are now.
    #[must_use]
    pub fn trusts(&self) -> bool {
        let commands = self.shared.as_ref().map(Shared::commands);
        commands.is_some_and(|c| c.is_empty() || self.trusted.as_ref() == Some(&c))
    }

    fn allowed(&self) -> Option<&Shared> {
        self.shared.as_ref().filter(|_| self.trusts())
    }

    /// Its own scripts, and those of the shared file that have another name.
    #[must_use]
    pub fn all_scripts(&self) -> Vec<Script> {
        let own = |s: &&Script| !self.scripts.iter().any(|o| o.name == s.name);
        let shared = self.allowed().map_or_default(|s| s.scripts.iter());
        self.scripts.iter().chain(shared.filter(own)).cloned().collect()
    }

    /// The command that prepares a new worktree.
    #[must_use]
    pub fn preparation(&self) -> &str {
        if self.setup.trim().is_empty() {
            self.allowed().map_or("", |s| s.setup.trim())
        } else {
            &self.setup
        }
    }

    /// The commands that make and remove its worktrees, once they are allowed.
    #[must_use]
    pub fn layout(&self) -> Option<&Layout> {
        self.allowed()?.layout.as_ref()
    }

    /// What its new threads start with, when they start with `usual` everywhere else.
    #[must_use]
    pub fn starts(&self, usual: &Defaults) -> Defaults {
        if let Some(own) = &self.defaults {
            return own.clone();
        }
        let shared = self.shared.as_ref().and_then(|s| s.worktree);
        Defaults {
            worktree: shared.unwrap_or(usual.worktree),
            ..usual.clone()
        }
    }

    /// Which files its new worktrees have.
    #[must_use]
    pub fn extent(&self) -> Extent {
        let shared = || self.shared.as_ref().and_then(|s| s.files.clone());
        self.files.clone().or_else(shared).unwrap_or_default()
    }

    /// Whether one of the repositories in its folder is left out.
    #[must_use]
    pub fn leaves_out(&self, name: &str) -> bool {
        let shared = self.shared.as_ref().map_or_default(|s| s.ignore.iter());
        self.ignored.iter().chain(shared).any(|n| n == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str, command: &str) -> Script {
        Script {
            name: name.into(),
            command: command.into(),
            ..Script::default()
        }
    }

    #[test]
    fn commands_of_the_shared_file_wait_until_they_are_allowed_and_again_after_a_change() {
        let mut project = Project {
            scripts: vec![named("Test", "mine")],
            shared: Some(Shared {
                worktree: Some(true),
                ignore: vec!["big".into()],
                setup: "make".into(),
                scripts: vec![named("Test", "theirs"), named("Dev", "run")],
                ..Shared::default()
            }),
            ..Project::default()
        };
        let names = |p: &Project| p.all_scripts().into_iter().map(|s| s.command).collect::<Vec<_>>();
        assert_eq!((names(&project), project.preparation()), (vec!["mine".to_owned()], ""));
        assert!(project.starts(&Defaults::default()).worktree && project.leaves_out("big"));
        project.trusted = project.shared.as_ref().map(Shared::commands);
        assert_eq!(names(&project), ["mine", "run"]);
        assert_eq!(project.preparation(), "make");
        project.shared.as_mut().unwrap().scripts[1].command = "run; more".into();
        assert!(!project.trusts());
        assert_eq!(names(&project), ["mine"]);
    }

    #[test]
    fn a_command_cannot_look_like_another_one() {
        let shared = Shared {
            setup: "a\nTest:\n    b".into(),
            ..Shared::default()
        };
        assert_eq!(shared.commands(), "In every new worktree:\n    a\n    Test:\n        b");
    }
}
