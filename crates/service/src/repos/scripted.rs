use std::path::Path;

use shed_ui_core::shared::FILE;
use shed_ui_core::{Project, Thread};
use shed_ui_forge::git;

use super::checkout::{Checkout, beside};
use super::find::{Kind, of_project};
use super::layout::loose_beside;
use crate::hub::Hub;
use crate::{Error, fail};

fn moved(project: &Project, thread: &Thread) -> Vec<Checkout> {
    let cwd = Path::new(&thread.cwd);
    let all = of_project(project).into_iter().map(|f| Checkout::moved(f, cwd));
    all.filter(|c| c.kind != Kind::Module).collect()
}

fn unmake(project: &Project, thread: &Thread) -> bool {
    let (cwd, _still) = (Path::new(&thread.cwd), crate::files::still());
    let there = moved(project, thread);
    let known: Vec<_> = there.iter().map(|c| c.path.clone()).collect();
    let here: Vec<&Checkout> = there.iter().filter(|c| !c.missing).collect();
    let own = here.iter().any(|c| c.kind == Kind::Own);
    let clean = |c: &&Checkout| git::unkept(&c.path, &known).is_ok_and(|n| n == 0);
    if !here.iter().all(clean) || (!own && loose_beside(cwd, &there) > 0) {
        return false;
    }
    let gone = |c: &&Checkout| git::remove_worktree(&c.source, &c.path).is_ok();
    if !here.iter().all(gone) {
        return false;
    }
    own || !cwd.exists() || std::fs::remove_dir_all(cwd).is_ok()
}

impl Hub {
    fn run_layout(
        &self,
        thread: &Thread,
        project: &Project,
        command: &str,
        (base, repos): (Option<&str>, &str),
    ) -> Result<(), Error> {
        let env = [
            ("SHED_UI_PROJECT", project.path.as_str()),
            ("SHED_UI_WORKTREE", &thread.cwd),
            ("SHED_UI_BRANCH", thread.branch.as_deref().unwrap_or_default()),
            ("SHED_UI_BASE", base.unwrap_or_default()),
            ("SHED_UI_REPOSITORIES", repos),
        ];
        self.run_for(Some(&project.id), Path::new(&project.path), command, &env)
    }

    /// Give a new thread its worktree, by the project's own command when its shared file has one.
    pub fn give_worktree(
        &self,
        thread: &Thread,
        project: &Project,
        base: Option<&str>,
        chosen: Option<&[String]>,
    ) -> Result<(), Error> {
        let cwd = Path::new(&thread.cwd);
        for at in [cwd, &beside(cwd)] {
            if at.symlink_metadata().is_ok() {
                return fail(format!(
                    "There is something at {} already, and it was left alone",
                    at.display()
                ));
            }
        }
        let shared = project.shared.as_ref().and_then(|s| s.layout.as_ref());
        if shared.is_none_or(|l| l.create.trim().is_empty()) {
            return self.lay_out(thread, project, base, chosen);
        }
        let Some(layout) = project.layout() else {
            return fail(format!(
                "{FILE} makes this project's worktrees with a command. Allow it under Settings, Projects"
            ));
        };
        let wanted = |c: &&Checkout| match (chosen, &c.name) {
            (Some(chosen), Some(name)) => chosen.contains(name),
            _ => true,
        };
        let all = moved(project, thread);
        let repos: Vec<String> = all
            .iter()
            .filter(wanted)
            .map(|c| c.source.display().to_string())
            .collect();
        if let Some(parent) = Path::new(&thread.cwd).parent() {
            std::fs::create_dir_all(parent)?;
        }
        let made = self.run_layout(thread, project, &layout.create, (base, &repos.join("\n")));
        let there = moved(project, thread);
        let right = |c: &&Checkout| !c.missing && git::branch(&c.path) == thread.branch;
        let whole = !there.iter().any(|c| c.kind == Kind::Own && c.missing) && there.iter().any(|c| right(&c));
        let why = match made {
            Ok(()) if whole => return Ok(()),
            Ok(()) => format!(
                "It made no worktree on the branch {} at {}",
                thread.branch.as_deref().unwrap_or_default(),
                thread.cwd
            ),
            Err(why) => why.0,
        };
        if unmake(project, thread) {
            return fail(format!("The project's worktree command failed:\n{why}"));
        }
        fail(format!(
            "The project's worktree command failed. What it made has changes, so it stays at {}:\n{why}",
            thread.cwd
        ))
    }

    /// Let the project's own command clean up before a worktree goes.
    pub fn leave_worktree(&self, thread: &Thread) -> Result<(), Error> {
        let project = thread.project.as_deref();
        let project = project.and_then(|p| self.world().project(p).cloned().ok());
        let Some(project) = project else { return Ok(()) };
        let Some(command) = project.layout().map(|l| l.remove.trim()).filter(|c| !c.is_empty()) else {
            return Ok(());
        };
        let done = self.run_layout(thread, &project, command, (None, ""));
        done.map_err(|e| Error(format!("The project's command to remove a worktree failed:\n{}", e.0)))
    }

    /// Where new worktrees go.
    pub fn trees_folder(&self) -> std::path::PathBuf {
        let chosen: Option<String> = self.world().db.get("trees").ok().flatten();
        chosen.map_or_else(|| self.config.data.join("worktrees"), Into::into)
    }

    /// Put new worktrees elsewhere; nothing: beside the service's data again.
    pub fn set_trees_folder(&self, said: &str) -> Result<(), Error> {
        if said.trim().is_empty() {
            return self.world().db.remove("trees");
        }
        let at = crate::calls::expand(said);
        if !at.is_absolute() {
            return fail("Give the whole path, such as ~/worktrees");
        }
        std::fs::create_dir_all(&at)?;
        let at = at.canonicalize()?;
        if git::is_repo(&at) {
            return fail("That folder is inside a git repository. Choose one outside");
        }
        self.world().db.set("trees", &at.display().to_string())
    }
}
