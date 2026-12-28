use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::fmt;
use crate::model::{Project, Snapshot, Thread};
use crate::needs::{sort, step};
use crate::store::Sections;

/// The threads of one project, for a list that is grouped by project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folder {
    /// None: threads without a project.
    pub project: Option<String>,
    pub name: String,
    pub pinned: bool,
    pub threads: Vec<Thread>,
}

/// Put projects in the order every list shows them: pinned ones first, then as placed, then as added.
pub fn line_up(projects: &mut [Project]) {
    projects.sort_by_key(|p| (Reverse(p.pinned), p.rank.unwrap_or(u64::MAX), p.created));
}

/// Give a project the place above another one, or below all of its kind.
pub fn place(projects: &mut [Project], id: &str, above: Option<&str>) {
    let Some(from) = projects.iter().position(|p| p.id == id) else {
        return;
    };
    let to = above.and_then(|other| projects.iter().position(|p| p.id == other));
    let to = to.unwrap_or(projects.len());
    if let Some(moving) = projects.get_mut(from..to) {
        moving.rotate_left(usize::from(!moving.is_empty()));
    } else if let Some(moving) = projects.get_mut(to..=from) {
        moving.rotate_right(1);
    }
    for (rank, project) in (1..).zip(projects.iter_mut()) {
        project.rank = Some(rank);
    }
    line_up(projects);
}

impl Snapshot {
    /// The projects to choose from.
    pub fn choices(&self) -> impl Iterator<Item = &Project> {
        self.projects.iter().filter(|p| !p.archived)
    }

    /// The project that was added last.
    #[must_use]
    pub fn newest(&self) -> Option<&Project> {
        self.choices().max_by_key(|p| p.created)
    }
}

pub(crate) fn sorted<'a, T>(
    mut threads: Vec<T>,
    of: impl Fn(&T) -> &'a Thread,
    projects: &'a [Project],
) -> Vec<(Option<&'a Project>, Vec<T>)> {
    threads.sort_by_cached_key(|t| Reverse((sort(of(t)).height(), &of(t).id)));
    let mut out: Vec<(Option<&Project>, Vec<T>)> = projects.iter().map(|p| (Some(p), Vec::new())).collect();
    out.push((None, Vec::new()));
    let places: BTreeMap<&str, usize> = (0..).zip(projects).map(|(n, p)| (p.id.as_str(), n)).collect();
    for thread in threads {
        let project = step(of(&thread)).project.as_deref();
        let place = project.and_then(|p| places.get(p).copied());
        if let Some((_, all)) = out.get_mut(place.unwrap_or(projects.len())) {
            all.push(thread);
        }
    }
    out.retain(|(_, all)| !all.is_empty());
    out
}

/// The open and working threads by project. Pinned ones and those of the other sections stay out.
#[must_use]
pub fn folders(sections: &Sections, projects: &[Project]) -> Vec<Folder> {
    let open = sections.open.iter().filter(|t| !t.pinned);
    let all = sorted(open.chain(&sections.working).collect(), |t| *t, projects);
    let folder = |(project, threads): (Option<&Project>, Vec<&Thread>)| Folder {
        project: project.map(|p| p.id.clone()),
        name: project.map_or(fmt::NO_PROJECT, |p| &p.name).to_owned(),
        pinned: project.is_some_and(|p| p.pinned),
        threads: threads.into_iter().cloned().collect(),
    };
    all.into_iter().map(folder).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Project> {
        let project = |(created, id): (u64, &str)| Project {
            id: id.into(),
            name: id.to_uppercase(),
            created,
            ..Project::default()
        };
        (1..).zip(["a", "b", "c", "d"]).map(project).collect()
    }

    fn order(projects: &[Project]) -> String {
        projects.iter().map(|p| p.id.as_str()).collect()
    }

    #[test]
    fn projects_go_where_they_are_put_and_pinned_ones_stay_on_top() {
        let mut all = all();
        for (id, above, want) in [
            ("d", Some("b"), "adbc"),
            ("a", Some("c"), "dbac"),
            ("b", None, "dacb"),
            ("a", Some("a"), "dacb"),
            ("a", Some("c"), "dacb"),
            ("gone", None, "dacb"),
        ] {
            place(&mut all, id, above);
            assert_eq!(order(&all), want, "{id} above {above:?}");
        }
        for project in &mut all {
            project.pinned = project.id == "c";
        }
        line_up(&mut all);
        assert_eq!(order(&all), "cdab");
        place(&mut all, "b", Some("c"));
        assert_eq!(order(&all), "cbda");
        let mut new = all.clone();
        new.push(Project {
            id: "e".into(),
            created: 9,
            ..Project::default()
        });
        line_up(&mut new);
        assert_eq!(order(&new), "cbdae");
    }

    #[test]
    fn each_open_thread_is_in_the_folder_of_its_project() {
        let thread = |id: &str, project: Option<&str>, updated, pinned| Thread {
            id: id.into(),
            project: project.map(str::to_owned),
            updated,
            pinned,
            ..Thread::default()
        };
        let sections = Sections {
            open: vec![
                thread("1", Some("b"), 1, false),
                thread("2", Some("b"), 9, true),
                thread("3", None, 3, false),
                thread("4", Some("a"), 4, false),
            ],
            working: vec![thread("5", Some("b"), 5, false)],
            settled: vec![thread("6", Some("c"), 6, false)],
            ..Sections::default()
        };
        let ids = |f: Folder| (f.name, f.threads.into_iter().map(|t| t.id).collect::<String>());
        let found: Vec<_> = folders(&sections, &all()).into_iter().map(ids).collect();
        let want = [("A", "4"), ("B", "51"), ("No project", "3")];
        assert_eq!(found, want.map(|(name, ids)| (name.to_owned(), ids.to_owned())));
    }

    #[test]
    fn an_archived_project_is_no_choice() {
        let mut snapshot = Snapshot {
            projects: all(),
            ..Snapshot::default()
        };
        snapshot.projects[3].archived = true;
        assert_eq!(snapshot.newest().map(|p| p.id.as_str()), Some("c"));
        assert_eq!(snapshot.choices().count(), 3);
    }
}
