use crate::{Git, Thread};

/// The id of one repository of a thread or project; no name: the id itself.
#[must_use]
pub fn within(id: &str, repo: Option<&str>) -> String {
    match repo {
        Some(name) => format!("{id}~{}", name.replace('/', ":")),
        None => id.to_owned(),
    }
}

/// The thread or project of an id, and which of its repositories it names.
#[must_use]
pub fn parted(id: &str) -> (&str, Option<String>) {
    match id.split_once('~') {
        Some((id, repo)) => (id, Some(repo.replace(':', "/"))),
        None => (id, None),
    }
}

/// The page of a thread's pull request.
#[must_use]
pub fn pull_place(thread: &Thread, git: Option<&Git>) -> Option<String> {
    let link = thread.pull_request.as_ref()?;
    let number = link.trim_end_matches('/').rsplit('/').next()?;
    let mut repos = git.map_or_default(|g| g.repos.iter());
    let repo = repos.find(|r| r.pull_request.as_ref() == Some(link));
    let known = repo.map_or(thread.pull_repo.as_deref(), |r| r.name.as_deref());
    let project = within(thread.project.as_ref()?, known);
    Some(format!("pull/{project}/{number}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Repo;

    #[test]
    fn an_id_carries_the_name_of_a_repository_without_a_slash() {
        let id = within("a1", Some("apps/web"));
        assert!(!id.contains('/'));
        assert_eq!(parted(&id), ("a1", Some("apps/web".into())));
        assert_eq!(parted(&within("a1", None)), ("a1", None));
    }

    #[test]
    fn a_pull_request_opens_in_the_repository_it_belongs_to() {
        let link = "https://example.com/shop/web/pull/7".to_owned();
        let mut thread = Thread {
            project: Some("p".into()),
            pull_request: Some(link.clone()),
            ..Thread::default()
        };
        assert_eq!(pull_place(&thread, None).as_deref(), Some("pull/p/7"));
        let git = Git {
            repos: vec![Repo {
                name: Some("web".into()),
                pull_request: Some(link),
                ..Repo::default()
            }],
            ..Git::default()
        };
        assert_eq!(pull_place(&thread, Some(&git)).as_deref(), Some("pull/p~web/7"));
        thread.pull_repo = Some("web".into());
        assert_eq!(pull_place(&thread, None).as_deref(), Some("pull/p~web/7"));
        thread.project = None;
        assert_eq!(pull_place(&thread, Some(&git)), None);
    }
}
