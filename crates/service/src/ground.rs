use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use shed_ui_core::home::plain;
use shed_ui_core::repos::come_first;
use shed_ui_core::shelf::top;
use shed_ui_core::{Body, Deed, Event, Item, Project, Tool, WorkedIn};

use crate::db::Record;
use crate::hub::World;

/// The repository of each folder in which a thread changed a file, so that a disk is asked once.
pub type Known = BTreeMap<PathBuf, Option<WorkedIn>>;

const LEFT: &str = "/.git/worktrees/";

fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(out.pop()),
            Component::CurDir => {}
            part => out.push(part),
        }
    }
    out
}

fn main_folder(repo: &Path) -> PathBuf {
    let dot = std::fs::read_to_string(repo.join(".git")).unwrap_or_default();
    let of = dot.trim().strip_prefix("gitdir:").and_then(|at| at.split_once(LEFT));
    match of {
        Some((main, rest)) if !rest.contains("/modules/") => PathBuf::from(main.trim()),
        _ => repo.to_owned(),
    }
}

fn worked(at: &Path) -> WorkedIn {
    let name = at.file_name().unwrap_or(at.as_os_str());
    WorkedIn {
        name: name.to_string_lossy().into_owned(),
        path: at.display().to_string(),
    }
}

/// The repository that holds a folder, by its main folder when it is a worktree. A project need not be one.
pub fn holder(folder: &Path, projects: &[Project]) -> Option<WorkedIn> {
    if let Some(near) = folder.ancestors().find(|at| at.join(".git").exists()) {
        return Some(worked(&main_folder(near)));
    }
    let around = projects.iter().filter(|p| folder.starts_with(&p.path));
    let project = around.max_by_key(|p| p.path.len())?;
    Some(worked(Path::new(&project.path)))
}

/// The repositories that another computer names, whose folders mean nothing here.
pub fn from_afar(names: &[String]) -> Vec<WorkedIn> {
    let all = names.iter().map(|name| WorkedIn {
        name: plain(name, 60),
        path: String::new(),
    });
    all.filter(|w| !w.name.is_empty()).take(20).collect()
}

fn changed(tool: &Tool) -> Vec<&String> {
    if tool.status != "completed" || Deed::of(tool, &[]) != Some(Deed::Writing) {
        return Vec::new();
    }
    let edited = tool.edit.iter().map(|e| &e.path);
    tool.paths.iter().chain(edited).filter(|p| !p.is_empty()).collect()
}

impl Record {
    fn stand_in(&mut self, new: WorkedIn) {
        if !self.thread.repos.iter().any(|w| w.path == new.path) {
            come_first(&mut self.thread.repos, new.clone());
        }
        come_first(&mut self.ground, new);
    }

    /// Show the repositories in the latest order, unless the thread works.
    pub fn order_repos(&mut self) {
        if !self.thread.status.busy() {
            self.thread.repos.clone_from(&self.ground);
        }
    }
}

impl World {
    /// Note in which repositories the finished steps among these entries changed files.
    pub fn tread(&mut self, id: &str, items: &[Item], emit: &mut dyn FnMut(Event)) {
        let tools = items.iter().filter_map(|i| match &i.body {
            Body::Tool(tool) => Some(tool),
            _ => None,
        });
        let paths: Vec<&String> = tools.flat_map(changed).collect();
        let Some(live) = self.threads.get_mut(id).filter(|_| !paths.is_empty()) else {
            return;
        };
        let mut found = Vec::new();
        for path in paths {
            let file = tidy(&Path::new(&live.record.thread.cwd).join(path));
            let Some(folder) = file.parent().map(Path::to_owned) else {
                continue;
            };
            let projects = &self.projects;
            let known = live.ground.entry(folder);
            found.extend(known.or_insert_with_key(|folder| holder(folder, projects)).clone());
        }
        self.work_in(id, &found, emit);
    }

    /// Note that a thread worked in these repositories. It counts for the thread at the top too, since nobody sees a helper in the list. A new one shows at once, and the latest order once the work rests. The caller tells of the thread itself.
    pub fn work_in(&mut self, own: &str, repos: &[WorkedIn], emit: &mut dyn FnMut(Event)) {
        let of = |id: &str| self.threads.get(id).map(|l| &l.record.thread);
        let Some(thread) = of(own) else { return };
        let (above, rests) = (top(thread, of).id.clone(), !thread.status.busy());
        for id in BTreeSet::from([own, &above]) {
            let Some(live) = self.threads.get_mut(id) else { continue };
            let shown = live.record.thread.repos.clone();
            for repo in repos {
                live.record.stand_in(repo.clone());
            }
            if rests {
                live.record.order_repos();
            }
            let changed = live.record.thread.repos != shown;
            live.dirty |= changed || !repos.is_empty();
            if changed && id != own {
                emit(Event::Thread {
                    thread: Box::new(live.record.thread.clone()),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_belongs_to_the_nearest_repository_and_a_worktree_to_its_main_one() {
        let dir = tempfile::tempdir().unwrap();
        let at = |path: &str| dir.path().join(path);
        for folder in [
            "shop/.git",
            "shop/web/.git",
            "shop/web/src",
            "trees/x/src",
            "trees/x/lib",
            "plain/docs",
        ] {
            std::fs::create_dir_all(at(folder)).unwrap();
        }
        let main = at("shop/.git/worktrees/x").display().to_string();
        std::fs::write(at("trees/x/.git"), format!("gitdir: {main}\n")).unwrap();
        std::fs::write(at("trees/x/lib/.git"), format!("gitdir: {main}/modules/lib\n")).unwrap();
        let plain = Project {
            path: at("plain").display().to_string(),
            ..Project::default()
        };
        let name = |path: &str| holder(&at(path), std::slice::from_ref(&plain)).map(|w| (w.name, w.path));
        let is = |path: &str| {
            let at = at(path);
            let name = at.file_name().unwrap().to_string_lossy().into_owned();
            Some((name, at.display().to_string()))
        };
        assert_eq!(name("shop/web/src"), is("shop/web"));
        assert_eq!(name("shop/gone/deeper"), is("shop"));
        assert_eq!(name("trees/x/src"), is("shop"));
        assert_eq!(name("trees/x/lib"), is("trees/x/lib"));
        assert_eq!(name("plain/docs"), is("plain"));
        assert_eq!(name("elsewhere"), None);
        assert_eq!(tidy(Path::new("/a/b/../c/./d")), Path::new("/a/c/d"));
    }

    #[test]
    fn only_a_finished_change_counts() {
        let tool = |kind: &str, status: &str| Tool {
            kind: kind.into(),
            status: status.into(),
            paths: vec!["a".into()],
            ..Tool::default()
        };
        assert_eq!(changed(&tool("edit", "completed")).len(), 1);
        assert_eq!(changed(&tool("move", "completed")).len(), 1);
        for (kind, status) in [("read", "completed"), ("edit", "failed"), ("delete", "in_progress")] {
            assert_eq!(changed(&tool(kind, status)).len(), 0, "{kind} {status}");
        }
    }
}
