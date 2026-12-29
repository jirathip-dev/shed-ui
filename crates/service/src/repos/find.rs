use std::path::{Path, PathBuf};

use serde_json::Value;
use shed_ui_core::Project;
use shed_ui_forge::git;

use super::disk;
use crate::{Error, fail};

const LIMIT: usize = 128;

/// How a repository belongs to a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Own,
    Inside,
    Module,
    Beside,
}

/// A repository of a project; the folder itself has no name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub name: Option<String>,
    pub path: PathBuf,
    pub kind: Kind,
}

/// Whether a repository is there.
pub fn holds(dir: &Path) -> bool {
    dir.join(".git").exists() || git::is_repo(dir)
}

pub(super) fn kind_of(dir: &Path) -> Option<Kind> {
    let dot = dir.join(".git");
    if disk::is_folder(&dot) {
        return Some(Kind::Inside);
    }
    let text = disk::read(&dot).ok()?;
    let within = Path::new(text.trim_end()).parent().and_then(Path::file_name);
    if within.is_some_and(|n| n == "worktrees") {
        return None;
    }
    if text.contains("/modules/") {
        Some(Kind::Module)
    } else {
        (!text.contains("/worktrees/")).then_some(Kind::Inside)
    }
}

fn folders(dir: &Path) -> Vec<(String, PathBuf)> {
    let read = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let own = read.filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
    let named = own.map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()));
    let mut out: Vec<_> = named
        .filter(|(name, _)| !name.starts_with('.') && !["node_modules", "target"].contains(&name.as_str()))
        .collect();
    out.sort();
    out
}

/// The repositories in a folder: its own, those right inside, and those one step further in.
pub fn discover(root: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    if holds(root) {
        out.push(Found {
            name: None,
            path: root.to_owned(),
            kind: Kind::Own,
        });
    }
    let mut look = |name: String, path: PathBuf| {
        let kind = kind_of(&path);
        let known = path.join(".git").exists();
        out.extend(kind.map(|kind| Found {
            name: Some(name),
            path,
            kind,
        }));
        known
    };
    for (name, path) in folders(root) {
        if !look(name.clone(), path.clone()) {
            for (inner, path) in folders(&path) {
                look(format!("{name}/{inner}"), path);
            }
        }
    }
    out.truncate(LIMIT);
    out
}

/// Repositories in a worktree that are not among the `known` ones, such as one that the project leaves out by now.
pub fn strangers(cwd: &Path, known: &[PathBuf]) -> Vec<PathBuf> {
    let near = folders(cwd).into_iter().map(|(_, path)| path);
    let near = near.flat_map(|at| std::iter::once(at.clone()).chain(folders(&at).into_iter().map(|(_, path)| path)));
    let odd = |at: &PathBuf| at.join(".git").exists() && !known.contains(at) && kind_of(at) != Some(Kind::Module);
    near.filter(odd).collect()
}

/// Every repository of a project that is not left out.
pub fn of_project(project: &Project) -> Vec<Found> {
    let mut out = discover(Path::new(&project.path));
    out.retain(|f| f.name.as_ref().is_none_or(|n| !project.leaves_out(n)));
    for folder in &project.folders {
        let path = PathBuf::from(folder);
        let base = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let taken = |name: &String| out.iter().any(|f| f.name.as_ref() == Some(name));
        let more = (2..).map(|n| format!("{base}-{n}"));
        let name = std::iter::once(base.clone()).chain(more).find(|n| !taken(n));
        if holds(&path) {
            out.push(Found {
                name,
                path,
                kind: Kind::Beside,
            });
        }
    }
    out
}

/// The folders that an editor's workspace file lists.
pub fn workspace(file: &Path) -> Result<Vec<PathBuf>, Error> {
    let text = std::fs::read_to_string(file)?;
    let Ok(read) = serde_json::from_str::<Value>(&text) else {
        return fail("That workspace file is not plain JSON. Remove its comments, or add the folders one by one");
    };
    let home = file.parent().unwrap_or(file);
    let listed = read.get("folders").and_then(Value::as_array).into_iter().flatten();
    let paths = listed.filter_map(|f| f.get("path")?.as_str());
    Ok(paths.map(|p| home.join(p)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(all: &[Found]) -> Vec<(&str, Kind)> {
        all.iter()
            .map(|f| (f.name.as_deref().unwrap_or_default(), f.kind))
            .collect()
    }

    #[test]
    fn repositories_are_found_two_steps_in_but_not_worktrees_or_hidden_ones() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        for name in [
            "api/.git",
            "apps/web/.git",
            "apps/a/deep/.git",
            ".x/.git",
            "node_modules/y/.git",
            "api/in/.git",
        ] {
            std::fs::create_dir_all(at(name)).unwrap();
        }
        for (name, to) in [("tree", "/r/.git/worktrees/tree"), ("sub", "../.git/modules/sub")] {
            std::fs::create_dir_all(at(name)).unwrap();
            std::fs::write(at(name).join(".git"), format!("gitdir: {to}\n")).unwrap();
        }
        let all = discover(dir.path());
        assert_eq!(
            seen(&all),
            [("api", Kind::Inside), ("apps/web", Kind::Inside), ("sub", Kind::Module)]
        );
        let other = tempfile::tempdir().unwrap();
        let more = other.path().join("api");
        std::fs::create_dir_all(&more).unwrap();
        git::git_with(&more, &["init", "-q"], &[]).unwrap();
        let project = Project {
            path: dir.path().display().to_string(),
            ignored: vec!["sub".into()],
            folders: vec![more.display().to_string(), other.path().display().to_string()],
            ..Project::default()
        };
        assert_eq!(
            seen(&of_project(&project)),
            [
                ("api", Kind::Inside),
                ("apps/web", Kind::Inside),
                ("api-2", Kind::Beside)
            ]
        );
    }

    #[test]
    fn a_workspace_file_lists_folders_from_where_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.code-workspace");
        std::fs::write(&file, r#"{"folders":[{"path":"api"},{"name":"x"}]}"#).unwrap();
        assert_eq!(workspace(&file).unwrap(), [dir.path().join("api")]);
        std::fs::write(&file, "{ // no\n}").unwrap();
        assert!(workspace(&file).is_err());
    }
}
