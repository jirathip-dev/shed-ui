use shed_client::proto::{CloudBranch, CloudEnded};

/// What became of the work on a cloud machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub text: String,
    /// Nothing of it is lost or lies beside the branch.
    pub whole: bool,
}

const SHORT: usize = 8;

fn commits(ended: &CloudEnded, branch: &str) -> (String, bool) {
    let commit = ended.commit.as_deref().unwrap_or_default();
    let short = commit.get(..SHORT).unwrap_or(commit);
    match (ended.branch, &ended.kept) {
        (Some(CloudBranch::At), _) => (format!("Its commits are on {branch}"), true),
        (Some(CloudBranch::Past), _) => {
            let text = format!("Its last commit {short} is in {branch}, which stands at another one now");
            (text, true)
        }
        (_, Some(kept)) => (
            format!("Its commits are not on {branch}. The project's repository keeps them as {kept}"),
            false,
        ),
        (Some(CloudBranch::Lacks), None) => {
            let text = format!("{branch} does not have its last commit {short}, and no copy of that came back");
            (text, false)
        }
        (None, None) => (
            format!("shed cannot say whether all its commits came back to {branch}"),
            false,
        ),
    }
}

impl Left {
    /// Put what shed says of a machine that ended into words. What shed does not say counts as unknown, never as fine.
    pub fn of(ended: Option<&CloudEnded>, branch: &str, note: Option<&str>) -> Self {
        let Some(ended) = ended else {
            let text = format!(
                "The cloud machine is gone, and shed does not say what became of its work. Look at {branch} first"
            );
            return Self { text, whole: false };
        };
        let (mut text, landed) = commits(ended, branch);
        text.insert_str(0, "The cloud machine has ended. ");
        let kept = ended.unsaved_lost == Some(false);
        match ended.unsaved_lost {
            Some(false) => {}
            Some(true) => text.push_str(". Changes that were not committed are lost"),
            None => text.push_str(". Nobody knows whether changes were lost that were not committed"),
        }
        if let Some(note) = note.map(str::trim).filter(|n| n.contains("refs/") || !(landed && kept)) {
            text.push_str(". shed says: ");
            text.push_str(note);
        }
        Self {
            text,
            whole: landed && kept,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ended(branch: Option<CloudBranch>, kept: Option<&str>, unsaved_lost: Option<bool>) -> CloudEnded {
        CloudEnded {
            machine: "vm-1".into(),
            deleted: true,
            commit: Some("0123456789abcdef".into()),
            branch,
            kept: kept.map(str::to_owned),
            unsaved_lost,
        }
    }

    fn told(of: &CloudEnded, note: Option<&str>) -> (String, bool) {
        let left = Left::of(Some(of), "fix-login", note);
        (left.text, left.whole)
    }

    #[test]
    fn work_that_is_on_the_branch_is_whole() {
        let (text, whole) = told(&ended(Some(CloudBranch::At), None, Some(false)), Some("end_turn"));
        assert_eq!(text, "The cloud machine has ended. Its commits are on fix-login");
        assert!(whole);
        let (text, whole) = told(&ended(Some(CloudBranch::Past), None, Some(false)), None);
        assert!(whole && text.contains("01234567 is in fix-login"), "{text}");
    }

    #[test]
    fn a_ref_that_keeps_commits_is_named() {
        let kept = ended(Some(CloudBranch::Lacks), Some("refs/shed-cloud/0123"), Some(false));
        let (text, whole) = told(&kept, None);
        assert!(!whole && text.contains("keeps them as refs/shed-cloud/0123"), "{text}");
    }

    #[test]
    fn changes_that_shed_put_aside_are_named_also_when_all_commits_landed() {
        let note = "uncommitted changes are kept at refs/shed-cloud/4567";
        let (text, whole) = told(&ended(Some(CloudBranch::At), None, Some(false)), Some(note));
        assert!(whole && text.ends_with(note), "{text}");
    }

    #[test]
    fn what_did_not_come_back_or_is_unknown_is_never_called_fine() {
        let lost = ended(Some(CloudBranch::Lacks), None, Some(true));
        let (text, whole) = told(&lost, Some("no route"));
        assert!(
            !whole && text.contains("no copy of that came back") && text.contains("are lost"),
            "{text}"
        );
        assert!(text.ends_with("shed says: no route"), "{text}");
        let (text, whole) = told(&ended(Some(CloudBranch::At), None, None), None);
        assert!(!whole && text.contains("Nobody knows"), "{text}");
        let (text, whole) = told(&ended(None, None, Some(false)), None);
        assert!(!whole && text.contains("cannot say"), "{text}");
        assert!(!Left::of(None, "fix-login", None).whole);
    }
}
