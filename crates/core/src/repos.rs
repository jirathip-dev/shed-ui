use serde::{Deserialize, Serialize};

use crate::fmt;
use crate::model::{Project, Thread};

/// How many colours there are for the names of repositories.
pub const TINTS: u32 = 12;
const MOST: usize = 20;

/// A repository in which a thread changed files or opened a pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkedIn {
    pub name: String,
    /// Where its main folder is; empty when the thread came from another computer.
    pub path: String,
}

/// A repository as a row shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoTag {
    pub name: String,
    /// Its colour, the same in both apps: a step of [`TINTS`] around the colour wheel.
    pub tint: u32,
}

impl RepoTag {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            tint: fmt::tint(name, TINTS),
        }
    }
}

/// Put a repository before the others, since that is where the latest work was.
pub fn come_first(all: &mut Vec<WorkedIn>, new: WorkedIn) {
    all.retain(|w| w.path != new.path && !(w.path.is_empty() && w.name == new.name));
    all.insert(0, new);
    all.truncate(MOST);
}

impl Thread {
    /// The repositories it works in, the latest first; its project while it changed nothing.
    #[must_use]
    pub fn repositories(&self, projects: &[Project]) -> Vec<RepoTag> {
        let at = |path: &str| projects.iter().find(|p| !path.is_empty() && p.path == path);
        self.tagged(at, |id| projects.iter().find(|p| p.id == id))
    }

    pub(crate) fn tagged<'a>(
        &self,
        at: impl Fn(&str) -> Option<&'a Project>,
        named: impl Fn(&str) -> Option<&'a Project>,
    ) -> Vec<RepoTag> {
        let mut out: Vec<RepoTag> = Vec::new();
        for worked in &self.repos {
            let project = at(&worked.path);
            let tag = RepoTag::new(project.map_or(&worked.name, |p| &p.name));
            if !out.contains(&tag) {
                out.push(tag);
            }
        }
        if out.is_empty() {
            let project = self.project.as_deref().and_then(named);
            out.push(RepoTag::new(
                project.map_or_else(|| fmt::folder_name(&self.cwd), |p| &p.name),
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_shows_where_it_works_and_its_project_until_then() {
        let project = |id: &str, name: &str| Project {
            id: id.into(),
            name: name.into(),
            path: format!("/code/{id}"),
            ..Project::default()
        };
        let projects = [project("shop", "Shop"), project("web", "Website")];
        let mut thread = Thread {
            project: Some("shop".into()),
            ..Thread::default()
        };
        let names = |t: &Thread| {
            t.repositories(&projects)
                .into_iter()
                .map(|r| r.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&thread), ["Shop"]);
        for (name, path) in [("web", "/code/web"), ("tools", "/code/tools"), ("web", "/code/web")] {
            let (name, path) = (name.to_owned(), path.to_owned());
            come_first(&mut thread.repos, WorkedIn { name, path });
        }
        assert_eq!(names(&thread), ["Website", "tools"]);
        let tag = &thread.repositories(&projects)[1];
        assert_eq!(tag.tint, fmt::tint("tools", TINTS));
        let loose = Thread {
            cwd: "/data/scratch/x".into(),
            ..Thread::default()
        };
        assert_eq!(names(&loose), [fmt::NO_PROJECT]);
    }

    #[test]
    fn what_came_from_another_computer_gives_way_to_the_same_name_here() {
        let from = |path: &str| WorkedIn {
            name: "web".into(),
            path: path.into(),
        };
        let mut all = vec![from("")];
        come_first(&mut all, from("/code/web"));
        assert_eq!(all, [from("/code/web")]);
        let there = Project {
            name: "Site".into(),
            ..Project::default()
        };
        let thread = Thread {
            repos: vec![from("")],
            ..Thread::default()
        };
        assert_eq!(thread.repositories(&[there]), [RepoTag::new("web")]);
    }
}
